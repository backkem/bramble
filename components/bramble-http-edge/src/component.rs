//! The glue: exports `wasi:cli/run@0.3.0` (world `wasmnet:app/app`), listens where
//! `app.bramble-http-edge.listen` says, and serves each connection of the node's out side in a
//! task of its own: one request, made through `wasi:http/client`, or one WebSocket, through
//! `bramble:http/websocket`. A secret the node asks for is read from the disk `secrets` through
//! `wasi:keyvalue/store` at that request. Journals only what fails or is refused, never a URL, a
//! field or a value. Compiled for wasm only.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::future::{Future, poll_fn};
use std::net::{IpAddr, SocketAddr};
use std::rc::Rc;
use std::task::Poll;

use std::cell::RefCell;

use bramble_http_wire::{self as wire, Message as WireMessage, Received, Receiver, Target};
use bramble_out_rules::{
    ASK_ANSWER, Answered, Ask, AskTo, EdgeRefusal, LeaseUse, Leased, MAX_ASK_WAIT, Refusal,
    SecretUse,
};
use wasip3::clocks::{monotonic_clock, system_clock};
use wasip3::http::types::{
    ErrorCode, Fields, Method, Request as HttpRequest, RequestOptions, Response as HttpResponse,
    Scheme,
};
use wasip3::sockets::types::{IpAddressFamily, TcpSocket};
use wasmnet_app_kit::{to_std, to_wit};
use wit_bindgen::{StreamReader, StreamResult, StreamWriter};

use crate::{
    Asked, DiskSource, LEASES_DISK, LISTEN_KEY, Leases, NODE_KEY, Next, SECRETS_DISK, Ticket,
    ask_target, asked, checked_answer, from_node, lease_echo, own_answer, passed_answer, refusal,
    with_secret,
};

wasmnet_app_kit::app_bindings!();

mod ws {
    wit_bindgen::generate!({
        inline: "package bramble:http-edge-imports; world ws { import bramble:http/websocket@0.1.0; import bramble:http/tunnel@0.1.0; }",
        path: "../bramble-http-out/wit",
        with: {
            "wasi:http/types@0.3.0": wasip3::http::types,
        },
        generate_all,
    });
}

use ws::bramble::http::tunnel::{self, OpenError as TunnelError};
use ws::bramble::http::websocket::{self, Message, OpenError};

mod kv {
    wit_bindgen::generate!({
        inline: "package bramble:http-edge-disk; world disk { import wasi:keyvalue/store@0.2.0-draft2; }",
        path: "../bramble-meeting/wit/deps/keyvalue",
        generate_all,
    });
}

use kv::wasi::keyvalue::store;

/// A secret's text from the disk `secrets`, by its name; a host that serves the edge no such disk
/// keeps no secrets.
fn read_secret(name: &str) -> Result<Option<Vec<u8>>, Refusal> {
    let bucket = store::open(SECRETS_DISK).map_err(|_| Refusal::NoSecretsHere)?;
    bucket.get(name).map_err(|_| Refusal::Unreadable)
}

/// A lease's text from the disk `leases`, by its name; a host that serves the edge no such disk
/// keeps no leases.
fn read_lease(name: &str) -> Result<Option<Vec<u8>>, Refusal> {
    let bucket = store::open(LEASES_DISK).map_err(|_| Refusal::NoSecretsHere)?;
    bucket.get(name).map_err(|_| Refusal::Unreadable)
}

thread_local! {
    /// The edge's leases, one machine each, in memory alone.
    static LEASES: RefCell<Leases> = RefCell::new(Leases::new(crate::kinds));
}

/// `f` on the edge's leases; never held across an `await`.
fn leases<T>(f: impl FnOnce(&mut Leases) -> T) -> T {
    LEASES.with(|l| f(&mut l.borrow_mut()))
}

/// 16 fresh random bytes.
fn random16() -> [u8; 16] {
    let mut out = [0u8; 16];
    let mut filled = 0;
    for _ in 0..16 {
        if filled == out.len() {
            break;
        }
        let rest = out.get_mut(filled..).unwrap_or_default();
        let got = wasip3::random::random::get_random_bytes(rest.len() as u64);
        let n = got.len().min(rest.len());
        rest.get_mut(..n)
            .unwrap_or_default()
            .copy_from_slice(got.get(..n).unwrap_or_default());
        filled += n;
    }
    out
}

/// The wall clock, in milliseconds.
fn now_ms() -> u64 {
    let t = system_clock::now();
    u64::try_from(t.seconds)
        .unwrap_or(0)
        .saturating_mul(1000)
        .saturating_add(u64::from(t.nanoseconds / 1_000_000))
}

/// The largest answer body read whole: the node's bound (decision 0067, section 13.4).
const ANSWER_BODY: usize = wire::bounds::ANSWER_BODY;

/// One connection of the node's.
struct Conn {
    _socket: TcpSocket,
    rx: StreamReader<u8>,
    tx: StreamWriter<u8>,
    _sending: wit_bindgen::FutureReader<Result<(), wasip3::sockets::types::ErrorCode>>,
}

impl Conn {
    fn new(socket: TcpSocket) -> Conn {
        let (rx, _done) = socket.receive();
        let (tx, tx_reader) = wasip3::wit_stream::new::<u8>();
        let sending = socket.send(tx_reader);
        Conn {
            _socket: socket,
            rx,
            tx,
            _sending: sending,
        }
    }
}

/// Reads once: `None` at the end.
async fn read(rx: &mut StreamReader<u8>) -> Option<Vec<u8>> {
    let (result, data) = rx.read(Vec::with_capacity(16 * 1024)).await;
    match result {
        StreamResult::Complete(_) if !data.is_empty() => Some(data),
        _ => None,
    }
}

async fn write(tx: &mut StreamWriter<u8>, bytes: Vec<u8>) {
    let _ = tx.write_all(bytes).await;
}

/// Serves one connection: a request head, its body, and what it asks for. `allowed`: it is the
/// node's, or the edge was told no node's address.
async fn serve(mut conn: Conn, allowed: bool) {
    if !allowed {
        refused(EdgeRefusal::NotFromNode);
        return write(&mut conn.tx, refusal(EdgeRefusal::NotFromNode)).await;
    }
    let mut buf = Vec::new();
    let (request, used) = loop {
        // Only the node reaches the edge, and it holds a request to its rule's body bound first.
        match wire::request_or_tunnel(&buf, wire::bounds::LARGE_BODY) {
            Ok(Some(r)) => break r,
            Ok(None) => match read(&mut conn.rx).await {
                Some(more) => buf.extend_from_slice(&more),
                None => return,
            },
            Err(refusal) => {
                event("edge-refused", &[("status", refusal.status.to_string())]);
                return write(&mut conn.tx, own_answer(refusal.status, None)).await;
            }
        }
    };
    let mut rest = buf.split_off(used);
    while rest.len() < request.length {
        match read(&mut conn.rx).await {
            Some(more) => rest.extend_from_slice(&more),
            None => return,
        }
    }
    let body = rest.get(..request.length).unwrap_or_default().to_vec();
    let after = rest.get(request.length..).unwrap_or_default().to_vec();
    match asked(&request) {
        Err(status) => write(&mut conn.tx, own_answer(status, None)).await,
        Ok(Asked::Request {
            method,
            url,
            fields,
            secret: None,
            lease: None,
            wait,
        }) => {
            let answer = match exchange(&method, &url, &fields, body, wait, ANSWER_BODY).await {
                Ok((status, fields, body)) => passed_answer(status, &fields, &body),
                Err(why) => {
                    event("edge-failed", &[("reason", why)]);
                    own_answer(502, None)
                }
            };
            write(&mut conn.tx, answer).await;
        }
        Ok(Asked::Request {
            method,
            url,
            fields,
            secret: Some(secret),
            wait,
            ..
        }) => {
            let answer = with_the_secret(&method, &url, fields, &secret, body, wait).await;
            write(&mut conn.tx, answer).await;
        }
        Ok(Asked::Request {
            method,
            url,
            fields,
            lease: Some(lease),
            wait,
            ..
        }) => {
            let answer = with_the_lease(&method, &url, &fields, &lease, body, wait).await;
            write(&mut conn.tx, answer).await;
        }
        Ok(Asked::WebSocket {
            url,
            fields,
            protocols,
            key,
        }) => socket(conn, url, fields, protocols, key, after).await,
        Ok(Asked::Tunnel { host, port }) => tunnel_to(conn, host, port, after).await,
        Ok(Asked::Refused(why)) => {
            refused(why);
            write(&mut conn.tx, refusal(why)).await;
        }
    }
}

/// One tunnel (decision 0091): opened through `bramble:http/tunnel` to the host and port the
/// node's rule named, then bytes relayed both ways until either end ends. Journals only what
/// fails or is refused.
async fn tunnel_to(conn: Conn, host: String, port: u16, early: Vec<u8>) {
    let Conn {
        _socket,
        mut rx,
        mut tx,
        _sending,
    } = conn;
    let far = match tunnel::open(host, port).await {
        Ok(c) => c,
        Err(TunnelError::NotHere) => {
            refused(EdgeRefusal::NoTunnelsHere);
            return write(&mut tx, refusal(EdgeRefusal::NoTunnelsHere)).await;
        }
        Err(TunnelError::Failed(e)) => {
            event("edge-failed", &[("reason", format!("{e:?}"))]);
            return write(&mut tx, own_answer(502, None)).await;
        }
    };
    write(
        &mut tx,
        b"HTTP/1.1 200 Connection established\r\n\r\n".to_vec(),
    )
    .await;
    let outward = async {
        if !early.is_empty() && far.send(early).await.is_err() {
            return;
        }
        while let Some(bytes) = read(&mut rx).await {
            if far.send(bytes).await.is_err() {
                return;
            }
        }
    };
    let inward = async {
        while let Some(bytes) = far.receive().await {
            write(&mut tx, bytes).await;
        }
    };
    first(outward, inward).await;
}

/// Runs `a` and `b` until either ends.
async fn first(a: impl Future<Output = ()>, b: impl Future<Output = ()>) {
    let mut a = std::pin::pin!(a);
    let mut b = std::pin::pin!(b);
    poll_fn(|cx| {
        if a.as_mut().poll(cx).is_ready() || b.as_mut().poll(cx).is_ready() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await
}

/// A request with the secret the node asked for put on: refused in a word, failed, withheld for
/// an echo, or its answer passed back. The value lives in this call alone.
async fn with_the_secret(
    method: &str,
    url: &Target,
    fields: Vec<(String, Vec<u8>)>,
    secret: &SecretUse,
    body: Vec<u8>,
    wait: Option<u64>,
) -> Vec<u8> {
    let mut source = DiskSource::new(read_secret);
    let (mut fields, credential) = match with_secret(url, fields, secret, &mut source, now_ms()) {
        Ok(put) => put,
        Err(why) => {
            refused(why);
            return refusal(why);
        }
    };
    let made = exchange(method, url, &fields, body, wait, ANSWER_BODY).await;
    wipe(&mut fields);
    let answer = match made {
        Ok((status, fields, body)) => checked_answer(status, &fields, &body, &credential.value),
        Err(why) => {
            event("edge-failed", &[("reason", why)]);
            return own_answer(502, None);
        }
    };
    if answer == refusal(EdgeRefusal::Echoed) {
        refused(EdgeRefusal::Echoed);
    }
    answer
}

/// A request with the lease the node asked for put on (decision 0078): refused in a word, failed,
/// withheld for an echo, or its answer passed back. A `401` drops the value (unless a renewal
/// replaced it meanwhile) and sends the request once more with the machine's value then. The value
/// lives in the lease's machine and in this call alone.
async fn with_the_lease(
    method: &str,
    url: &Target,
    fields: &[(String, Vec<u8>)],
    lease: &LeaseUse,
    body: Vec<u8>,
    wait: Option<u64>,
) -> Vec<u8> {
    let mut resent = false;
    loop {
        let (mut sent, leased, ticket) = match leased(url, fields, lease).await {
            Ok(put) => put,
            Err(answer) => return answer,
        };
        let made = exchange(method, url, &sent, body.clone(), wait, ANSWER_BODY).await;
        // The fields that carried the value, cleared once the request is made.
        wipe(&mut sent);
        let (status, answer_fields, answer_body) = match made {
            Ok(whole) => whole,
            Err(why) => {
                event("edge-failed", &[("reason", why)]);
                return own_answer(502, None);
            }
        };
        if status == 401 && !resent {
            leases(|l| l.refused_at_use(&ticket, now_ms(), &leased.value));
            lease_event(lease, &[("refused-at-use", "401".to_owned())]);
            resent = true;
            continue;
        }
        let answer = checked_answer(
            status,
            &answer_fields,
            &answer_body,
            lease_echo(&leased.value),
        );
        if answer == refusal(EdgeRefusal::Echoed) {
            lease_event(lease, &[("refused", EdgeRefusal::Echoed.word().to_owned())]);
        }
        return answer;
    }
}

/// The request's fields with the lease's value on, the value, and its machine; or the answer
/// that refuses. Makes the asks its machine needs first, and waits out another request's, for at
/// most twice the longest ask.
async fn leased(
    url: &Target,
    fields: &[(String, Vec<u8>)],
    lease: &LeaseUse,
) -> Result<(Vec<(String, Vec<u8>)>, Leased, Ticket), Vec<u8>> {
    let deadline = now_ms().saturating_add(MAX_ASK_WAIT.saturating_mul(2));
    let mut asks = 0;
    loop {
        let text = read_lease(lease.name());
        let next = leases(|l| l.next(url, fields, lease, text, now_ms(), random16()));
        match next {
            Next::Use {
                fields,
                leased,
                renew,
                ticket,
            } => {
                if let Some((ticket, ask)) = renew {
                    let lease = lease.clone();
                    wit_bindgen::spawn_local(async move {
                        let answer = make_ask(&lease, &ask).await;
                        give(&ticket, answer);
                    });
                }
                return Ok((fields, leased, ticket));
            }
            Next::Ask(ticket, ask) if asks < 3 => {
                asks += 1;
                let answer = make_ask(lease, &ask).await;
                give(&ticket, answer);
            }
            Next::Pending { until_ms } if now_ms() < deadline => {
                let ms = until_ms.saturating_sub(now_ms()).clamp(1, 250);
                monotonic_clock::wait_for(ms.saturating_mul(1_000_000)).await;
            }
            Next::Refuse(answer) => {
                let word = wire::answer(&answer, true, wire::Asked::Request)
                    .ok()
                    .flatten()
                    .and_then(|(a, _)| a.text(bramble_out_rules::EDGE_FIELD).map(str::to_owned))
                    .unwrap_or_default();
                lease_event(lease, &[("refused", word)]);
                return Err(answer);
            }
            _ => {
                lease_event(lease, &[("refused", "lease-unanswered".to_owned())]);
                return Err(refusal(EdgeRefusal::LeaseUnanswered));
            }
        }
    }
}

/// Fields' values overwritten (best effort): those that carried a secret or a lease's value.
fn wipe(fields: &mut [(String, Vec<u8>)]) {
    for (_, v) in fields.iter_mut() {
        v.fill(0);
    }
    std::hint::black_box(&fields);
}

/// The answer to an ask, to the machine that asked; its bytes cleared after.
fn give(ticket: &Ticket, answer: Option<Whole>) {
    let now = now_ms();
    match answer {
        Some((status, mut fields, mut body)) => {
            let answered = Answered {
                status,
                fields: &fields,
                body: &body,
            };
            leases(|l| l.answered(ticket, now, Some(&answered)));
            body.fill(0);
            for (_, v) in &mut fields {
                v.fill(0);
            }
        }
        None => leases(|l| l.answered(ticket, now, None)),
    }
}

/// One ask of a lease's machine, made as the kind gave it: to the world through
/// `wasi:http/client`, or to a device on the system segment over the edge's own TCP
/// ([`ask_device`]), its answer read up to [`ASK_ANSWER`] bytes. Journals the ask's status
/// alone, never its URL's path, a field or a byte of a body.
async fn make_ask(lease: &LeaseUse, ask: &Ask) -> Option<Whole> {
    let target = ask_target(ask)?;
    let answer = match ask.to {
        AskTo::World => {
            exchange(
                &ask.method,
                &target,
                &ask.fields,
                ask.body.clone(),
                Some(ask.wait_ms),
                ASK_ANSWER,
            )
            .await
        }
        AskTo::Device(_) => ask_device(&target, ask).await,
        _ => Err("an ask this edge does not make".to_owned()),
    };
    match answer {
        Ok(whole) => {
            lease_event(lease, &[("ask-status", whole.0.to_string())]);
            Some(whole)
        }
        Err(why) => {
            lease_event(lease, &[("ask-failed", why)]);
            None
        }
    }
}

/// One ask of a device on the box's system segment (decision 0091's sign-in device), at the
/// address [`ask_target`] held it to: over the edge's own TCP, in origin form, the answer read
/// whole (at most [`ASK_ANSWER`] bytes of body) within the ask's wait. What was read is cleared
/// once it is handed on.
async fn ask_device(target: &Target, ask: &Ask) -> Result<Whole, String> {
    let address: IpAddr = target
        .host()
        .parse()
        .map_err(|_| "a device's ask to no address".to_owned())?;
    let to = SocketAddr::new(address, target.port());
    let mut head = wire::request_head_as(
        wire::Form::Origin,
        &ask.method,
        target,
        &ask.fields,
        ask.body.len(),
    )
    .map_err(|e| format!("{e:?}"))?;
    head.extend_from_slice(&ask.body);
    let exchange = async move {
        let socket =
            TcpSocket::create(IpAddressFamily::Ipv4).map_err(|e| format!("create: {e:?}"))?;
        socket
            .connect(to_wit(to))
            .await
            .map_err(|e| format!("connect: {e:?}"))?;
        let mut conn = Conn::new(socket);
        write(&mut conn.tx, std::mem::take(&mut head)).await;
        let mut buf = Vec::new();
        let read_whole = loop {
            let more = read(&mut conn.rx).await;
            let ended = more.is_none();
            if let Some(more) = more {
                buf.extend_from_slice(&more);
            }
            match wire::answer(&buf, ended, wire::Asked::Request) {
                Ok(Some((a, _))) if a.body.len() <= ASK_ANSWER => {
                    break Ok((a.status, a.fields, a.body));
                }
                Ok(Some(_)) => break Err("an answer too large".to_owned()),
                Ok(None) if !ended && buf.len() <= ASK_ANSWER.saturating_mul(2) => {}
                Ok(None) => break Err("no whole answer".to_owned()),
                Err(e) => break Err(format!("{e:?}")),
            }
        };
        buf.fill(0);
        read_whole
    };
    within(ask.wait_ms, exchange)
        .await
        .unwrap_or_else(|| Err("no answer in time".to_owned()))
}

/// `f`, or `None` once `ms` have passed.
async fn within<T>(ms: u64, f: impl Future<Output = T>) -> Option<T> {
    let mut f = std::pin::pin!(f);
    let mut timer = std::pin::pin!(monotonic_clock::wait_for(ms.saturating_mul(1_000_000)));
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

/// Journals a lease's event: its name, then `more`; never a value.
fn lease_event(lease: &LeaseUse, more: &[(&str, String)]) {
    let mut fields = vec![("name", lease.name().to_owned())];
    fields.extend(more.iter().cloned());
    event("edge-lease", &fields);
}

/// Journals a refusal of the edge's: its word alone.
fn refused(why: EdgeRefusal) {
    event("edge-refused", &[("reason", why.word().to_owned())]);
}

fn method_of(m: &str) -> Method {
    match m {
        "GET" => Method::Get,
        "HEAD" => Method::Head,
        "POST" => Method::Post,
        "PUT" => Method::Put,
        "DELETE" => Method::Delete,
        "OPTIONS" => Method::Options,
        "TRACE" => Method::Trace,
        "PATCH" => Method::Patch,
        other => Method::Other(other.to_owned()),
    }
}

type Whole = (u16, Vec<(String, Vec<u8>)>, Vec<u8>);

/// Request options with both timeouts at `wait_ms`; none if the client refuses either.
fn options(wait_ms: u64) -> Option<RequestOptions> {
    let ns = Some(wait_ms.saturating_mul(1_000_000));
    let options = RequestOptions::new();
    let set =
        options.set_first_byte_timeout(ns).is_ok() && options.set_between_bytes_timeout(ns).is_ok();
    set.then_some(options)
}

/// One request through `wasi:http/client`, its answer read whole; with the node's `wait` (ms),
/// its client told it as both timeouts, or used without them if it refuses them (the page's).
async fn exchange(
    method: &str,
    url: &Target,
    fields: &[(String, Vec<u8>)],
    body: Vec<u8>,
    wait: Option<u64>,
    most: usize,
) -> Result<Whole, String> {
    let headers = Fields::from_list(fields).map_err(|e| format!("fields: {e:?}"))?;
    let (mut body_writer, body_reader) = wasip3::wit_stream::new::<u8>();
    let (trailers_writer, trailers) =
        wasip3::wit_future::new::<Result<Option<Fields>, ErrorCode>>(|| Ok(None));
    drop(trailers_writer);
    let (request, _sent) =
        HttpRequest::new(headers, Some(body_reader), trailers, wait.and_then(options));
    let scheme = match url.scheme {
        bramble_http_wire::Scheme::Http => Scheme::Http,
        _ => Scheme::Https,
    };
    let set = request.set_method(&method_of(method)).is_ok()
        && request.set_scheme(Some(&scheme)).is_ok()
        && request.set_authority(Some(&url.authority)).is_ok()
        && request
            .set_path_with_query(Some(&url.path_and_query))
            .is_ok();
    if !set {
        return Err("a request its parts refuse".into());
    }
    let write_body = async move {
        let _ = body_writer.write_all(body).await;
    };
    let ((), response) = both(write_body, wasip3::http::client::send(request)).await;
    let response = response.map_err(|e| format!("{e:?}"))?;
    let status = response.get_status_code();
    let fields = response.get_headers().copy_all();
    let (done_writer, done) = wasip3::wit_future::new::<Result<(), ErrorCode>>(|| Ok(()));
    let (mut contents, _trailers) = HttpResponse::consume_body(response, done);
    let mut body = Vec::new();
    loop {
        let (result, data) = contents.read(Vec::with_capacity(16 * 1024)).await;
        if !matches!(result, StreamResult::Complete(_)) {
            break;
        }
        body.extend_from_slice(&data);
        if body.len() > most {
            return Err("an answer too large".into());
        }
    }
    drop(done_writer);
    Ok((status, fields, body))
}

/// One WebSocket: opened through `bramble:http/websocket`, then relayed both ways.
async fn socket(
    conn: Conn,
    url: String,
    fields: Vec<(String, Vec<u8>)>,
    protocols: Vec<String>,
    key: String,
    early: Vec<u8>,
) {
    let Conn {
        _socket,
        mut rx,
        mut tx,
        _sending,
    } = conn;
    let opened = match websocket::open(url, fields, protocols).await {
        Ok(c) => Rc::new(c),
        Err(e) => {
            let answer = match e {
                OpenError::Refused(status) => own_answer(status, None),
                OpenError::Forbidden(why) => own_answer(403, Some(&why)),
                OpenError::Failed(e) => {
                    event("edge-failed", &[("reason", format!("{e:?}"))]);
                    own_answer(502, None)
                }
            };
            return write(&mut tx, answer).await;
        }
    };
    let protocol = opened.protocol();
    write(&mut tx, wire::switch_head(&key, protocol.as_deref())).await;
    let outward = opened.clone();
    // From the node to the server: whole messages, one at a time; a close ends it.
    let from_node = async move {
        let mut frames = Receiver::from_client(&early);
        loop {
            match frames.read() {
                Ok(Some(Received::Message(m))) => {
                    let m = match m {
                        WireMessage::Text(t) => Message::Text(t),
                        WireMessage::Binary(b) => Message::Binary(b),
                    };
                    if outward.send(m).await.is_err() {
                        return;
                    }
                }
                Ok(Some(Received::Close(code, reason))) => {
                    return outward.close(code.unwrap_or(1000), reason).await;
                }
                Ok(Some(_)) => {}
                Ok(None) => match read(&mut rx).await {
                    Some(more) => frames.push(&more),
                    None => return outward.close(1001, String::new()).await,
                },
                Err(fault) => return outward.close(fault.code, fault.why.to_owned()).await,
            }
        }
    };
    // From the server to the node, until the server's side has closed.
    let to_node = async move {
        while let Some(m) = opened.receive().await {
            let m = match m {
                Message::Text(t) => WireMessage::Text(t),
                Message::Binary(b) => WireMessage::Binary(b),
            };
            if let Ok(frame) = wire::server::message_frame(&m) {
                write(&mut tx, frame).await;
            }
        }
        let (code, reason) = opened.closed().unwrap_or((1000, String::new()));
        let code = if matches!(code, 1005 | 1006) {
            1000
        } else {
            code
        };
        write(&mut tx, wire::server::close_frame(code, &reason)).await;
    };
    let ((), ()) = both(from_node, to_node).await;
}

async fn both<A, B>(a: impl Future<Output = A>, b: impl Future<Output = B>) -> (A, B) {
    let mut a = std::pin::pin!(a);
    let mut b = std::pin::pin!(b);
    let mut ra = None;
    let mut rb = None;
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

async fn listen_and_serve() -> Result<(), String> {
    let at = match wasi::config::store::get(LISTEN_KEY) {
        Ok(Some(v)) => v,
        Ok(None) => return Err(format!("{LISTEN_KEY}: required")),
        Err(e) => return Err(format!("config: {e:?}")),
    };
    let at: SocketAddr = at
        .trim()
        .parse()
        .map_err(|_| format!("{LISTEN_KEY}={at:?}: expected address:port"))?;
    let node: Option<IpAddr> = match wasi::config::store::get(NODE_KEY) {
        Ok(None) => None,
        Ok(Some(v)) => Some(
            v.trim()
                .parse()
                .map_err(|_| format!("{NODE_KEY}={v:?}: expected an address"))?,
        ),
        Err(e) => return Err(format!("config: {e:?}")),
    };
    let family = if at.is_ipv4() {
        IpAddressFamily::Ipv4
    } else {
        IpAddressFamily::Ipv6
    };
    let listener = TcpSocket::create(family).map_err(|e| format!("create: {e:?}"))?;
    listener
        .bind(to_wit(at))
        .map_err(|e| format!("bind: {e:?}"))?;
    // Room for every exchange the node's out side holds at once.
    let _ = listener.set_listen_backlog_size(32);
    let mut incoming = listener.listen().map_err(|e| format!("listen: {e:?}"))?;
    event("edge-listening", &[("address", at.to_string())]);
    while let Some(socket) = incoming.next().await {
        let allowed = match socket.get_remote_address() {
            Ok(peer) => from_node(node, to_std(peer).ip()),
            Err(_) => node.is_none(),
        };
        wit_bindgen::spawn_local(serve(Conn::new(socket), allowed));
    }
    Ok(())
}

struct Edge;

impl exports::wasi::cli::run::Guest for Edge {
    async fn run() -> Result<(), ()> {
        listen_and_serve().await.map_err(|reason| {
            event("edge-error", &[("reason", reason)]);
        })
    }
}

export!(Edge);
