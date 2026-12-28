//! The box as an app's replica reaches it, from within the app's component.
//!
//! A box tells each replica a few settings (`app.bramble.*`, `wasi:config`): the address of its store interface, the
//! app's name, which is also its bucket's, and a key. From these are [`get`], [`put`], [`remove`] and [`list`], an exchange over
//! `wasi:sockets` each; [`out`], a request out through the box; [`setting`]; and [`log`].
//!
//! It decides nothing about who may read, write or ask out: every request is signed with the replica's key, and
//! the box asks the access core (decisions 0052 and 0075).
//!
//! The functions work in a component on a box and nowhere else; the text they are made of is tested everywhere.

mod wire;

use std::future::poll_fn;
use std::net::SocketAddr;
use std::pin::pin;
use std::sync::OnceLock;
use std::task::Poll;

use bramble_http_wire::{Asked, Form, Scheme, Target, answer, bounds, request_head_within};
use wasip3::clocks::{monotonic_clock, system_clock};
use wasip3::sockets::types::{
    IpAddressFamily, IpSocketAddress, Ipv4SocketAddress, Ipv6SocketAddress, TcpSocket,
};
use wit_bindgen::StreamResult;

#[allow(unsafe_code)]
mod bindings {
    wit_bindgen::generate!({
        inline: "package bramble:replica; world replica { import wasi:config/store@0.2.0-rc.1; }",
        path: "../../wit/deps/config",
        generate_all,
    });
}
use bindings::wasi::config::store as config;

/// How long a write waits for its second copy, and any exchange takes at most, in ms.
const COPY: u64 = 3_000;
const EXCHANGE: u64 = 8_000;
/// The longest line kept of an answer read: the largest body and a head.
const ANSWER: usize = bounds::ANSWER_BODY + bounds::HEAD;

/// What the box tells every replica.
struct Facts {
    store: SocketAddr,
    app: String,
    key: Option<(String, String)>,
}

fn facts() -> Option<&'static Facts> {
    static FACTS: OnceLock<Option<Facts>> = OnceLock::new();
    FACTS
        .get_or_init(|| {
            let get = |k: &str| config::get(&format!("app.bramble.{k}")).ok().flatten();
            Some(Facts {
                store: get("store")?.parse().ok()?,
                app: get("app")?,
                key: get("access-key-id").zip(get("secret-access-key")),
            })
        })
        .as_ref()
}

/// Why the bucket did not do what was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Nothing is kept under that key.
    Absent,
    /// The store did not answer, or not in time.
    Away,
    /// The store says no, or the key is no name.
    Refused,
}

/// The bytes under a key of the app's own bucket.
pub async fn get(key: &[u8]) -> Result<Vec<u8>, Trouble> {
    ask("GET", |app| wire::object_path(app, key), &[]).await
}

/// Puts bytes under a key; kept by two boxes when it returns, or by one: at once where the mesh has no
/// other, after 3 s where another cannot be reached.
pub async fn put(key: &[u8], value: &[u8]) -> Result<(), Trouble> {
    ask("PUT", |app| wire::object_path(app, key), value)
        .await
        .map(drop)
}

/// Removes a key, if it is there.
pub async fn remove(key: &[u8]) -> Result<(), Trouble> {
    ask("DELETE", |app| wire::object_path(app, key), &[])
        .await
        .map(drop)
}

/// The keys that begin with `prefix`, a line each, in order: 10,000 at most.
pub async fn list(prefix: &[u8]) -> Result<Vec<u8>, Trouble> {
    let (mut keys, mut from) = (Vec::new(), None);
    for _ in 0..wire::PAGES {
        let path = |app: &str| wire::list_path(app, prefix, from.as_deref());
        let body = ask("GET", path, &[]).await?;
        keys.extend(wire::listed(&body).ok_or(Trouble::Away)?);
        from = wire::next_page(&body).map(str::to_owned);
        if from.is_none() {
            break;
        }
    }
    Ok(keys)
}

/// A name nobody else gives: the time, so that names sort by it, and 64 random bits.
pub fn fresh() -> String {
    format!(
        "{:013}-{:016x}",
        wall_ms(),
        wasip3::random::random::get_random_u64()
    )
}

/// One line in the box's journal.
pub async fn log(line: &[u8]) {
    let (mut out, reader) = wasip3::wit_stream::new::<u8>();
    let written = wasip3::cli::stdout::write_via_stream(reader);
    out.write_all(wire::log_line(line).into_bytes()).await;
    drop(out);
    let _ = written.await;
}

/// A setting of the app's own, from its Deployment.
pub fn setting(key: &str) -> Option<String> {
    config::get(key).ok().flatten()
}

/// One request out through this box's way out (decision 0075), signed with the replica's key, and its
/// answer within `ms`: the owner's rules for this app say what is let out.
///
/// # Errors
/// In words, if there is no way out, or no whole answer.
pub async fn out(
    method: &str,
    url: &str,
    body: &[u8],
    ms: u64,
) -> Result<bramble_http_wire::Answer, String> {
    let at = setting("app.bramble.out").and_then(|a| a.parse::<SocketAddr>().ok());
    let at = at.ok_or("this box lets this app ask nothing outside it")?;
    let key = facts().and_then(|f| f.key.as_ref());
    let (id, secret) = key.ok_or("this box gave this app no key")?;
    let target = Target::parse(url).map_err(|e| format!("{url}: {e:?}"))?;
    let origin = target
        .absolute()
        .strip_suffix(target.path_and_query.as_str())
        .map(str::to_owned)
        .ok_or_else(|| format!("{url} has no origin"))?;
    let path = &target.path_and_query;
    let signed = bramble_sigv4::sign_with_key(id, secret, method, path, &origin, body, wall_ms())
        .map_err(|e| e.to_string())?;
    let fields: Vec<(String, Vec<u8>)> = signed
        .fields()
        .iter()
        .map(|(n, v)| ((*n).to_owned(), v.as_bytes().to_vec()))
        .collect();
    let form = Form::Absolute;
    let mut request = request_head_within(
        form,
        method,
        &target,
        &fields,
        body.len(),
        bounds::LARGE_BODY,
    )
    .map_err(|e| format!("{e:?}"))?;
    request.extend_from_slice(body);
    within(ms, exchange(at, request))
        .await
        .flatten()
        .ok_or_else(|| format!("no whole answer from {origin}"))
}

/// One request to the store interface on a connection of its own, and what its answer comes to.
async fn ask(
    method: &str,
    path: impl Fn(&str) -> Option<String>,
    body: &[u8],
) -> Result<Vec<u8>, Trouble> {
    let facts = facts().ok_or(Trouble::Away)?;
    let mut path = path(&facts.app).ok_or(Trouble::Refused)?;
    let write = method != "GET";
    if write {
        // A signature is taken once and a date is to the second, so a write names a nonce it signs.
        path = format!("{path}?x-id={:x}", wasip3::random::random::get_random_u64());
    }
    let host = facts.store.to_string();
    let mut fields = Vec::new();
    if method == "PUT" {
        fields.push((
            "Content-Type".to_owned(),
            b"application/octet-stream".to_vec(),
        ));
        fields.push(("x-bramble-wait".to_owned(), b"safe".to_vec()));
        fields.push((
            "x-bramble-wait-ms".to_owned(),
            COPY.to_string().into_bytes(),
        ));
    }
    if let Some((id, secret)) = &facts.key {
        let signed =
            bramble_sigv4::sign_with_key(id, secret, method, &path, &host, body, wall_ms())
                .map_err(|_| Trouble::Refused)?;
        for (name, value) in signed.fields() {
            fields.push((name.to_owned(), value.as_bytes().to_vec()));
        }
    }
    let target = Target::new(Scheme::Http, &host, &path).map_err(|_| Trouble::Refused)?;
    let mut request = request_head_within(
        Form::Origin,
        method,
        &target,
        &fields,
        body.len(),
        bounds::LARGE_BODY,
    )
    .map_err(|_| Trouble::Refused)?;
    request.extend_from_slice(body);
    let got = within(EXCHANGE, exchange(facts.store, request))
        .await
        .flatten()
        .ok_or(Trouble::Away)?;
    match got.status {
        200..=299 => Ok(got.body),
        404 => Err(Trouble::Absent),
        400..=499 => Err(Trouble::Refused),
        _ => Err(Trouble::Away),
    }
}

async fn exchange(at: SocketAddr, request: Vec<u8>) -> Option<bramble_http_wire::Answer> {
    let family = if at.is_ipv4() {
        IpAddressFamily::Ipv4
    } else {
        IpAddressFamily::Ipv6
    };
    let socket = TcpSocket::create(family).ok()?;
    socket.connect(to_wit(at)).await.ok()?;
    let (mut rx, _received) = socket.receive();
    let (mut tx, reader) = wasip3::wit_stream::new::<u8>();
    let _sent = socket.send(reader);
    if !tx.write_all(request).await.is_empty() {
        return None;
    }
    let mut buf = Vec::new();
    loop {
        let (status, chunk) = rx.read(Vec::with_capacity(64 * 1024)).await;
        buf.extend_from_slice(&chunk);
        let ended = matches!(status, StreamResult::Dropped);
        match answer(&buf, ended, Asked::Request) {
            Ok(Some((a, _))) => return Some(a),
            Ok(None) if !ended && buf.len() <= ANSWER => {}
            _ => return None,
        }
    }
}

/// `future`'s output, or `None` if `ms` pass first.
async fn within<T>(ms: u64, future: impl Future<Output = T>) -> Option<T> {
    let (mut future, mut timer) = (
        pin!(future),
        pin!(monotonic_clock::wait_for(ms * 1_000_000)),
    );
    poll_fn(|cx| match future.as_mut().poll(cx) {
        Poll::Ready(v) => Poll::Ready(Some(v)),
        Poll::Pending => timer.as_mut().poll(cx).map(|()| None),
    })
    .await
}

/// The time, in ms since 1970.
pub fn wall_ms() -> u64 {
    let now = system_clock::now();
    u64::try_from(now.seconds).unwrap_or(0) * 1_000 + u64::from(now.nanoseconds / 1_000_000)
}

fn to_wit(a: SocketAddr) -> IpSocketAddress {
    match a {
        SocketAddr::V4(v4) => {
            let [a, b, c, d] = v4.ip().octets();
            IpSocketAddress::Ipv4(Ipv4SocketAddress {
                port: v4.port(),
                address: (a, b, c, d),
            })
        }
        SocketAddr::V6(v6) => {
            let [a, b, c, d, e, f, g, h] = v6.ip().segments();
            IpSocketAddress::Ipv6(Ipv6SocketAddress {
                port: v6.port(),
                flow_info: v6.flowinfo(),
                address: (a, b, c, d, e, f, g, h),
                scope_id: v6.scope_id(),
            })
        }
    }
}
