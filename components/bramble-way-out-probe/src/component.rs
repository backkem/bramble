//! The glue: exports `wasi:cli/run@0.3.0` (world `wasmnet:app/app`) and tries, in turn, what its
//! settings name, journalling each outcome. Compiled for wasm only.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::future::{Future, poll_fn};
use std::net::SocketAddr;
use std::pin::pin;
use std::task::Poll;

use wasip3::clocks::monotonic_clock;
use wasip3::http::types::{ErrorCode, Fields, Method, Request, RequestOptions, Response, Scheme};
use wasip3::sockets::types::{IpAddressFamily, TcpSocket, UdpSocket};
use wasmnet_app_kit::{to_std, to_wit};
use wit_bindgen::StreamResult;

use crate::{PREFIX, Step, binding_request, mapped};

wasmnet_app_kit::app_bindings!();

mod ws {
    wit_bindgen::generate!({
        inline: "package bramble:way-out-probe-imports; world ws { import bramble:http/websocket@0.1.0; }",
        path: "../bramble-http-out/wit",
        with: {
            "wasi:http/types@0.3.0": wasip3::http::types,
        },
        generate_all,
    });
}

use ws::bramble::http::websocket::{self, Message};

/// How long each try may take, in ns.
const TRY_NS: u64 = 20_000_000_000;
/// The timeouts its requests set, in ns: the longest wait an out rule may name (decision 0075).
const WAIT_NS: u64 = 600_000_000_000;

async fn within<T>(ns: u64, f: impl Future<Output = T>) -> Option<T> {
    let mut f = pin!(f);
    let mut timer = pin!(monotonic_clock::wait_until(
        monotonic_clock::now().saturating_add(ns)
    ));
    poll_fn(|cx| {
        if let Poll::Ready(v) = f.as_mut().poll(cx) {
            return Poll::Ready(Some(v));
        }
        if timer.as_mut().poll(cx).is_ready() {
            return Poll::Ready(None);
        }
        Poll::Pending
    })
    .await
}

/// Both futures, to their ends.
async fn both<A, B>(a: impl Future<Output = A>, b: impl Future<Output = B>) -> (A, B) {
    let mut a = pin!(a);
    let mut b = pin!(b);
    let (mut ra, mut rb) = (None, None);
    poll_fn(|cx| {
        if ra.is_none()
            && let Poll::Ready(v) = a.as_mut().poll(cx)
        {
            ra = Some(v);
        }
        if rb.is_none()
            && let Poll::Ready(v) = b.as_mut().poll(cx)
        {
            rb = Some(v);
        }
        match (ra.take(), rb.take()) {
            (Some(x), Some(y)) => Poll::Ready((x, y)),
            (x, y) => {
                ra = x;
                rb = y;
                Poll::Pending
            }
        }
    })
    .await
}

fn setting(key: &str) -> Option<String> {
    wasi::config::store::get(&format!("{PREFIX}{key}"))
        .ok()
        .flatten()
        .filter(|v| !v.trim().is_empty())
}

/// One GET, or with `post` a POST of `{}` with `field` (`name:value`) if given: its status, its
/// body's length, and its `bramble-refused` if any.
async fn get(url: &str, post: Option<Option<String>>) -> Result<(u16, usize, String), String> {
    let mut fields: Vec<(String, Vec<u8>)> = Vec::new();
    if let Some(Some((name, value))) = post
        .as_ref()
        .map(|f| f.as_deref().and_then(|f| f.split_once(':')))
    {
        fields.push((name.to_owned(), value.as_bytes().to_vec()));
    }
    let body = post.is_some().then(|| b"{}".to_vec());
    request(url, body, &fields).await
}

/// One request to `url`: a `GET`, or a `POST` of `body`, with `fields`: its status, its body's
/// length, and its `bramble-refused` if any.
async fn request(
    url: &str,
    post: Option<Vec<u8>>,
    fields: &[(String, Vec<u8>)],
) -> Result<(u16, usize, String), String> {
    let target = bramble_http_wire::Target::parse(url).map_err(|e| format!("{e:?}"))?;
    let headers = Fields::from_list(fields).map_err(|e| format!("fields: {e:?}"))?;
    let (trailers_writer, trailers) =
        wasip3::wit_future::new::<Result<Option<Fields>, ErrorCode>>(|| Ok(None));
    drop(trailers_writer);
    let (mut body_writer, body_reader) = wasip3::wit_stream::new::<u8>();
    let body = post.is_some().then_some(body_reader);
    // The longest wait a rule may name, so that the node's answer, `504` included, comes first.
    let options = RequestOptions::new();
    let waits = options.set_first_byte_timeout(Some(WAIT_NS)).is_ok()
        && options.set_between_bytes_timeout(Some(WAIT_NS)).is_ok();
    let (request, _sent) = Request::new(headers, body, trailers, waits.then_some(options));
    let method = if post.is_some() {
        Method::Post
    } else {
        Method::Get
    };
    let scheme = match target.scheme {
        bramble_http_wire::Scheme::Http => Scheme::Http,
        _ => Scheme::Https,
    };
    let set = request.set_method(&method).is_ok()
        && request.set_scheme(Some(&scheme)).is_ok()
        && request.set_authority(Some(&target.authority)).is_ok()
        && request
            .set_path_with_query(Some(&target.path_and_query))
            .is_ok();
    if !set {
        return Err("a request its parts refuse".into());
    }
    let write_body = async move {
        if let Some(bytes) = post {
            let _ = body_writer.write_all(bytes).await;
        }
        drop(body_writer);
    };
    let ((), response) = both(write_body, wasip3::http::client::send(request)).await;
    let response = response.map_err(|e| format!("{e:?}"))?;
    let status = response.get_status_code();
    let refused = response
        .get_headers()
        .get("bramble-refused")
        .first()
        .map(|v| String::from_utf8_lossy(v).replace(' ', "_"))
        .unwrap_or_default();
    let (done_writer, done) = wasip3::wit_future::new::<Result<(), ErrorCode>>(|| Ok(()));
    let (mut contents, _trailers) = Response::consume_body(response, done);
    let mut bytes = 0usize;
    loop {
        let (result, data) = contents.read(Vec::with_capacity(16 * 1024)).await;
        if !matches!(result, StreamResult::Complete(_)) {
            break;
        }
        bytes = bytes.saturating_add(data.len());
    }
    drop(done_writer);
    Ok((status, bytes, refused))
}

/// A WebSocket: opened, `one` and `two` said, two messages read, closed.
async fn websocket(url: &str) -> Result<(), String> {
    let c = websocket::open(url.to_owned(), Vec::new(), Vec::new())
        .await
        .map_err(|e| format!("{e:?}"))?;
    event("probe-ws-opened", &[]);
    for text in ["one", "two"] {
        c.send(Message::Text(text.to_owned()))
            .await
            .map_err(|e| format!("{e:?}"))?;
    }
    for _ in 0..2 {
        match c.receive().await {
            Some(Message::Text(t)) => event("probe-ws-message", &[("text", t)]),
            Some(Message::Binary(b)) => {
                event("probe-ws-message", &[("bytes", b.len().to_string())])
            }
            None => return Err("closed early".into()),
        }
    }
    c.close(1000, String::new()).await;
    let code = c.closed().map(|(code, _)| code).unwrap_or(0);
    event("probe-ws-closed", &[("code", code.to_string())]);
    Ok(())
}

/// From one socket: a STUN Binding request to `stun`, then a datagram to the echo at `echo`.
async fn udp(
    stun: Option<SocketAddr>,
    refused: Option<SocketAddr>,
    echo: Option<SocketAddr>,
) -> Result<(), String> {
    let socket = UdpSocket::create(IpAddressFamily::Ipv4).map_err(|e| format!("{e:?}"))?;
    if let Some(stun) = stun {
        let tid = [0x5a; 12];
        socket
            .send(binding_request(tid).to_vec(), Some(to_wit(stun)))
            .await
            .map_err(|e| format!("{e:?}"))?;
        let (answer, _) = socket.receive().await.map_err(|e| format!("{e:?}"))?;
        let at = mapped(&answer, tid).ok_or("not a Binding answer")?;
        event("probe-stun", &[("mapped", at.to_string())]);
    }
    // A datagram the host refuses (not granted, as Android refuses one to the local network
    // without its permission): its error said, the socket used on.
    if let Some(refused) = refused {
        let said = match socket.send(b"lost".to_vec(), Some(to_wit(refused))).await {
            Ok(()) => "sent".to_owned(),
            Err(e) => format!("{e:?}"),
        };
        event(
            "probe-udp-refused",
            &[("to", refused.to_string()), ("said", said)],
        );
    }
    if let Some(echo) = echo {
        socket
            .send(b"ping".to_vec(), Some(to_wit(echo)))
            .await
            .map_err(|e| format!("{e:?}"))?;
        let (back, from) = socket.receive().await.map_err(|e| format!("{e:?}"))?;
        event(
            "probe-udp",
            &[
                ("bytes", back.len().to_string()),
                ("from", to_std(from).to_string()),
            ],
        );
    }
    Ok(())
}

async fn probe() {
    let urls = setting("get").unwrap_or_default();
    for (i, url) in urls.split(',').filter(|u| !u.trim().is_empty()).enumerate() {
        match within(TRY_NS, get(url.trim(), None)).await {
            Some(Ok((status, bytes, refused))) => event(
                "probe-get",
                &[
                    ("index", i.to_string()),
                    ("status", status.to_string()),
                    ("bytes", bytes.to_string()),
                    ("refused", refused),
                ],
            ),
            Some(Err(reason)) => event(
                "probe-get-failed",
                &[("index", i.to_string()), ("reason", reason)],
            ),
            None => event(
                "probe-get-failed",
                &[("index", i.to_string()), ("reason", "timeout".into())],
            ),
        }
    }
    let posts = setting("post").unwrap_or_default();
    let every: u64 = setting("every")
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0);
    for (i, url) in posts
        .split(',')
        .filter(|u| !u.trim().is_empty())
        .enumerate()
    {
        if i > 0 && every > 0 {
            monotonic_clock::wait_until(
                monotonic_clock::now().saturating_add(every.saturating_mul(1_000_000)),
            )
            .await;
        }
        match within(TRY_NS, get(url.trim(), Some(setting("field")))).await {
            Some(Ok((status, bytes, refused))) => event(
                "probe-post",
                &[
                    ("index", i.to_string()),
                    ("status", status.to_string()),
                    ("bytes", bytes.to_string()),
                    ("refused", refused),
                ],
            ),
            Some(Err(reason)) => event(
                "probe-post-failed",
                &[("index", i.to_string()), ("reason", reason)],
            ),
            None => event(
                "probe-post-failed",
                &[("index", i.to_string()), ("reason", "timeout".into())],
            ),
        }
    }
    if let Some(url) = setting("ws") {
        match within(TRY_NS, websocket(url.trim())).await {
            Some(Ok(())) => {}
            Some(Err(reason)) => event("probe-ws-failed", &[("reason", reason)]),
            None => event("probe-ws-failed", &[("reason", "timeout".into())]),
        }
    }
    let addr = |key: &str| setting(key).and_then(|v| v.trim().parse::<SocketAddr>().ok());
    let (stun, refused, echo) = (addr("stun"), addr("udp-refused"), addr("udp"));
    if stun.is_some() || echo.is_some() {
        match within(TRY_NS, udp(stun, refused, echo)).await {
            Some(Ok(())) => {}
            Some(Err(reason)) => event("probe-udp-failed", &[("reason", reason)]),
            None => event("probe-udp-failed", &[("reason", "timeout".into())]),
        }
    }
    event("probe-done", &[]);
}

// ---- As an app's replica (decision 0075). ----

/// How long one step of a plan may take, in ns: past the longest wait an out rule may name.
const STEP_NS: u64 = 700_000_000_000;

/// A fact the replica's app host told it (`app.bramble.<key>`).
fn fact(key: &str) -> Option<String> {
    wasi::config::store::get(&format!("app.bramble.{key}"))
        .ok()
        .flatten()
}

fn wall_ms() -> u64 {
    let t = wasip3::clocks::system_clock::now();
    u64::try_from(t.seconds)
        .unwrap_or(0)
        .saturating_mul(1_000)
        .saturating_add(u64::from(t.nanoseconds / 1_000_000))
}

/// Takes connections on `at` and closes them: what its app host's readiness probe asks of it.
async fn ready_on(at: SocketAddr) {
    let family = if at.is_ipv4() {
        IpAddressFamily::Ipv4
    } else {
        IpAddressFamily::Ipv6
    };
    let Ok(listener) = TcpSocket::create(family) else {
        return event("probe-failed", &[("reason", "listen".into())]);
    };
    if listener.bind(to_wit(at)).is_err() {
        return event("probe-failed", &[("reason", "bind".into())]);
    }
    let Ok(mut incoming) = listener.listen() else {
        return event("probe-failed", &[("reason", "listen".into())]);
    };
    while let Some(socket) = incoming.next().await {
        drop(socket);
    }
    drop(listener);
}

/// The fields of a signature by `key` (`(id, secret)`) over a `POST` of `body` to `url`.
fn signature(url: &str, body: &[u8], key: (&str, &str)) -> Result<Vec<(String, Vec<u8>)>, String> {
    let target = bramble_http_wire::Target::parse(url).map_err(|e| format!("{e:?}"))?;
    let own = match target.scheme {
        bramble_http_wire::Scheme::Http => 80,
        _ => 443,
    };
    let origin = if target.port() == own {
        format!("{}://{}", target.scheme.as_str(), target.host())
    } else {
        format!(
            "{}://{}:{}",
            target.scheme.as_str(),
            target.host(),
            target.port()
        )
    };
    let s = bramble_sigv4::sign_with_key(
        key.0,
        key.1,
        "POST",
        &target.path_and_query,
        &origin,
        body,
        wall_ms(),
    )
    .map_err(|e| e.to_string())?;
    Ok(s.fields()
        .iter()
        .map(|(n, v)| ((*n).to_owned(), v.as_bytes().to_vec()))
        .collect())
}

/// Journals one outcome of step `i`.
fn outcome(i: usize, kind: &str, result: Option<Result<(u16, usize, String), String>>) {
    match result {
        Some(Ok((status, bytes, refused))) => event(
            "probe-step",
            &[
                ("index", i.to_string()),
                ("kind", kind.to_owned()),
                ("status", status.to_string()),
                ("refused", refused),
                ("bytes", bytes.to_string()),
            ],
        ),
        Some(Err(reason)) => event(
            "probe-step-failed",
            &[
                ("index", i.to_string()),
                ("kind", kind.to_owned()),
                ("reason", reason),
            ],
        ),
        None => event(
            "probe-step-failed",
            &[
                ("index", i.to_string()),
                ("kind", kind.to_owned()),
                ("reason", "timeout".into()),
            ],
        ),
    }
}

/// Runs as an app's replica: ready on `listen`, then the plan's steps in turn.
async fn as_a_replica(plan: &str) {
    if let Some(at) = setting("listen").and_then(|v| v.trim().parse::<SocketAddr>().ok()) {
        wit_bindgen::spawn_local(ready_on(at));
    }
    event(
        "probe-facts",
        &[
            ("app", fact("app").unwrap_or_else(|| "none".into())),
            ("out", fact("out").unwrap_or_else(|| "none".into())),
        ],
    );
    let steps = match crate::plan(plan) {
        Ok(s) => s,
        Err(reason) => {
            event("probe-failed", &[("reason", reason)]);
            return;
        }
    };
    let base = setting("base").unwrap_or_default();
    let id = fact("access-key-id").unwrap_or_default();
    let secret = fact("secret-access-key").unwrap_or_default();
    for (i, step) in steps.iter().enumerate() {
        let kind = step.kind();
        match step {
            Step::Connect(to) => {
                let family = if to.is_ipv4() {
                    IpAddressFamily::Ipv4
                } else {
                    IpAddressFamily::Ipv6
                };
                let outcome = match TcpSocket::create(family) {
                    Ok(s) => match within(TRY_NS, s.connect(to_wit(*to))).await {
                        Some(Ok(())) => "connected".to_owned(),
                        Some(Err(e)) => format!("{e:?}"),
                        None => "timeout".to_owned(),
                    },
                    Err(e) => format!("{e:?}"),
                };
                event(
                    "probe-connect",
                    &[("to", to.to_string()), ("outcome", outcome)],
                );
            }
            Step::Unsigned(path) => {
                let url = format!("{base}{path}");
                let r = within(STEP_NS, request(&url, Some(crate::body(None)), &[])).await;
                outcome(i, kind, r);
            }
            Step::Signed { path, kib } => {
                let url = format!("{base}{path}");
                let body = crate::body(*kib);
                let r = match signature(&url, &body, (&id, &secret)) {
                    Ok(fields) => within(STEP_NS, request(&url, Some(body), &fields)).await,
                    Err(e) => Some(Err(e)),
                };
                outcome(i, kind, r);
            }
            Step::MadeUp(path) => {
                let url = format!("{base}{path}");
                let body = crate::body(None);
                let made_up = (id.as_str(), "00112233445566778899aabbccddeeff");
                let r = match signature(&url, &body, made_up) {
                    Ok(fields) => within(STEP_NS, request(&url, Some(body), &fields)).await,
                    Err(e) => Some(Err(e)),
                };
                outcome(i, kind, r);
            }
            Step::Twice(path) => {
                let url = format!("{base}{path}");
                let body = crate::body(None);
                match signature(&url, &body, (&id, &secret)) {
                    Ok(fields) => {
                        for _ in 0..2 {
                            let r =
                                within(STEP_NS, request(&url, Some(body.clone()), &fields)).await;
                            outcome(i, kind, r);
                        }
                    }
                    Err(e) => outcome(i, kind, Some(Err(e))),
                }
            }
        }
    }
    event("probe-done", &[]);
    // A replica runs on: its app host would count it failed if it ended.
    loop {
        monotonic_clock::wait_until(monotonic_clock::now().saturating_add(3_600_000_000_000)).await;
    }
}

struct Probe;

impl exports::wasi::cli::run::Guest for Probe {
    async fn run() -> Result<(), ()> {
        match setting("plan") {
            Some(plan) => as_a_replica(&plan).await,
            None => probe().await,
        }
        Ok(())
    }
}

export!(Probe);
