//! The glue: exports `wasi:cli/run@0.3.0` (world `wasmnet:app/app`), listens on TCP [`PORT`]
//! and serves each connection in a task of its own, one request or one WebSocket, through one
//! [`Hall`]. Journals `relay-request` and `relay-socket` events, never a body.
//! Compiled for wasm only.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::future::{Future, poll_fn};
use std::net::{Ipv4Addr, SocketAddr};
use std::rc::Rc;
use std::task::{Poll, Waker};

use bramble_http_wire::{
    self as wire, Message as WireMessage, Received, Receiver, RequestTarget, server,
};
use wasip3::clocks::{monotonic_clock, system_clock};
use wasip3::sockets::types::{IpAddressFamily, IpSocketAddress, TcpSocket};
use wasmnet_app_kit::to_wit;
use wit_bindgen::{StreamReader, StreamResult, StreamWriter};

use crate::{Hall, Out, Outs, PORT};

wasmnet_app_kit::app_bindings!();

/// The largest request body read: the node's bound.
const BODY: usize = wire::bounds::REQUEST_BODY;

/// What every connection task shares.
struct Shared {
    hall: Hall,
    outboxes: BTreeMap<u64, Outbox>,
    next: u64,
}

#[derive(Default)]
struct Outbox {
    queue: VecDeque<Out>,
    waker: Option<Waker>,
}

thread_local! {
    static SHARED: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Shared) -> R) -> Option<R> {
    SHARED.with_borrow_mut(|s| s.as_mut().map(f))
}

/// Puts each message in its connection's outbox and wakes it.
fn deliver(outs: Outs) {
    with(|s| {
        for (conn, out) in outs {
            if let Some(o) = s.outboxes.get_mut(&conn) {
                o.queue.push_back(out);
                if let Some(w) = o.waker.take() {
                    w.wake();
                }
            }
        }
    });
}

fn now() -> u64 {
    u64::try_from(system_clock::now().seconds).unwrap_or(0)
}

struct Conn {
    _socket: TcpSocket,
    rx: StreamReader<u8>,
    tx: StreamWriter<u8>,
    _sending: wit_bindgen::FutureReader<Result<(), wasip3::sockets::types::ErrorCode>>,
    source: Vec<u8>,
}

impl Conn {
    fn new(socket: TcpSocket) -> Conn {
        let source = match socket.get_remote_address() {
            Ok(IpSocketAddress::Ipv4(a)) => {
                let (a, b, c, d) = a.address;
                vec![a, b, c, d]
            }
            Ok(IpSocketAddress::Ipv6(a)) => format!("{:?}", a.address).into_bytes(),
            Err(_) => Vec::new(),
        };
        let (rx, _done) = socket.receive();
        let (tx, tx_reader) = wasip3::wit_stream::new::<u8>();
        let sending = socket.send(tx_reader);
        Conn {
            _socket: socket,
            rx,
            tx,
            _sending: sending,
            source,
        }
    }
}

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

fn text_field(request: &wire::Request, name: &str) -> Option<String> {
    request
        .values(name)
        .next()
        .and_then(|v| std::str::from_utf8(v).ok())
        .map(str::to_owned)
}

/// One connection: a request head, its body, and the answer or the WebSocket it asks for.
async fn serve(mut conn: Conn) {
    let mut buf = Vec::new();
    let (request, used) = loop {
        match wire::request(&buf) {
            Ok(Some(parsed)) => break parsed,
            Ok(None) => match read(&mut conn.rx).await {
                Some(more) => buf.extend_from_slice(&more),
                None => return,
            },
            Err(refusal) => {
                event("relay-request", &[("refused", refusal.why.to_owned())]);
                return write(&mut conn.tx, wire::answer_head(refusal.status, &[], 0)).await;
            }
        }
    };
    let mut rest = buf.split_off(used.min(buf.len()));
    let path = match &request.target {
        RequestTarget::Absolute(t) => t.path_and_query.clone(),
        RequestTarget::Origin(p) => p.clone(),
        _ => String::new(),
    };
    let auth = text_field(&request, siggy_binding::wspost::AUTH_HEADER);
    if let Some(key) = request.websocket_key().map(str::to_owned) {
        // Every offered subprotocol, whether in one field or several.
        let offered = request.protocols();
        let protocols = (!offered.is_empty()).then(|| offered.join(", "));
        return socket(conn, &path, auth, protocols, key, rest).await;
    }
    let length = request.length.min(BODY);
    while rest.len() < length {
        match read(&mut conn.rx).await {
            Some(more) => rest.extend_from_slice(&more),
            None => return,
        }
    }
    rest.truncate(length);
    let Some((reply, outs)) = with(|s| {
        s.hall
            .request(now(), &conn.source, &path, auth.as_deref(), rest)
    }) else {
        return;
    };
    deliver(outs);
    event(
        "relay-request",
        &[
            ("method", request.method.clone()),
            ("path", path_kind(&path)),
            ("status", reply.status.to_string()),
        ],
    );
    let mut fields = Vec::new();
    if let Some(c) = reply.content_type {
        fields.push(("content-type".to_owned(), c.as_bytes().to_vec()));
    }
    let mut bytes = wire::answer_head(reply.status, &fields, reply.body.len());
    bytes.extend_from_slice(&reply.body);
    write(&mut conn.tx, bytes).await;
}

/// A path as journalled: its route, without a query.
fn path_kind(path: &str) -> String {
    path.split('?').next().unwrap_or_default().to_owned()
}

/// One WebSocket: opened by the hall, then its client's messages to the hall and its outbox to
/// its client, until either ends.
async fn socket(
    conn: Conn,
    path: &str,
    auth: Option<String>,
    protocols: Option<String>,
    key: String,
    early: Vec<u8>,
) {
    let Conn {
        _socket,
        mut rx,
        mut tx,
        _sending,
        source,
    } = conn;
    let Some(id) = with(|s| {
        s.next += 1;
        s.next
    }) else {
        return;
    };
    with(|s| s.outboxes.insert(id, Outbox::default()));
    let opened = with(|s| {
        s.hall.open(
            now(),
            &source,
            id,
            path,
            auth.as_deref(),
            protocols.as_deref(),
        )
    });
    let outs = match opened {
        Some(Ok(outs)) => outs,
        Some(Err(status)) => {
            with(|s| s.outboxes.remove(&id));
            event(
                "relay-socket",
                &[("path", path_kind(path)), ("status", status.to_string())],
            );
            return write(&mut tx, wire::answer_head(status, &[], 0)).await;
        }
        None => return,
    };
    event(
        "relay-socket",
        &[("path", path_kind(path)), ("status", "101".to_owned())],
    );
    // The siggy subprotocol, when the client offered it.
    let chosen = protocols
        .as_deref()
        .filter(|p| {
            p.split(',')
                .any(|w| w.trim() == siggy_binding::wspost::SUBPROTOCOL)
        })
        .map(|_| siggy_binding::wspost::SUBPROTOCOL);
    write(&mut tx, wire::switch_head(&key, chosen)).await;
    deliver(outs);
    let done = Rc::new(RefCell::new(false));
    let done_in = done.clone();
    // From the client: whole messages to the hall; its end ends the socket.
    let from_client = async move {
        let mut frames = Receiver::from_client(&early);
        loop {
            match frames.read() {
                Ok(Some(Received::Message(m))) => {
                    let (text, data) = match m {
                        WireMessage::Text(t) => (true, t.into_bytes()),
                        WireMessage::Binary(b) => (false, b),
                    };
                    let outs = with(|s| s.hall.message(id, text, data)).unwrap_or_default();
                    deliver(outs);
                }
                Ok(Some(Received::Close(..))) | Err(_) => break,
                Ok(Some(_)) => {}
                Ok(None) => match read(&mut rx).await {
                    Some(more) => frames.push(&more),
                    None => break,
                },
            }
        }
        *done_in.borrow_mut() = true;
        let outs = with(|s| s.hall.closed(id)).unwrap_or_default();
        deliver(outs);
        // Wake the writer, so that it sees the end.
        with(|s| {
            if let Some(w) = s.outboxes.get_mut(&id).and_then(|o| o.waker.take()) {
                w.wake();
            }
        });
    };
    // To the client: its outbox, until a close or the client's end.
    let to_client = async move {
        loop {
            let next = poll_fn(|cx| {
                let got = with(|s| {
                    let o = s.outboxes.get_mut(&id)?;
                    match o.queue.pop_front() {
                        Some(out) => Some(Some(out)),
                        None if *done.borrow() => Some(None),
                        None => {
                            o.waker = Some(cx.waker().clone());
                            None
                        }
                    }
                })
                .flatten();
                match got {
                    Some(v) => Poll::Ready(v),
                    None if *done.borrow() => Poll::Ready(None),
                    None => Poll::Pending,
                }
            })
            .await;
            match next {
                Some(Out::Text(t)) => {
                    if let Ok(f) = server::message_frame(&WireMessage::Text(t)) {
                        write(&mut tx, f).await;
                    }
                }
                Some(Out::Binary(b)) => {
                    if let Ok(f) = server::message_frame(&WireMessage::Binary(b)) {
                        write(&mut tx, f).await;
                    }
                }
                Some(Out::Close(code)) => {
                    write(&mut tx, server::close_frame(code, "")).await;
                    break;
                }
                None => break,
            }
        }
    };
    let ((), ()) = both(from_client, to_client).await;
    if let Some(outs) = with(|s| {
        s.outboxes.remove(&id);
        s.hall.closed(id)
    }) {
        deliver(outs);
    }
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

/// Ends each session at its expiry: the hall is asked once a second.
async fn expiries() {
    loop {
        monotonic_clock::wait_until(monotonic_clock::now().saturating_add(1_000_000_000)).await;
        let outs = with(|s| s.hall.expire(now())).unwrap_or_default();
        deliver(outs);
    }
}

async fn listen_and_serve() -> Result<(), String> {
    let hall = Hall::new().ok_or("the relay core refused its defaults")?;
    SHARED.with_borrow_mut(|s| {
        *s = Some(Shared {
            hall,
            outboxes: BTreeMap::new(),
            next: 0,
        });
    });
    let listener =
        TcpSocket::create(IpAddressFamily::Ipv4).map_err(|e| format!("create: {e:?}"))?;
    listener
        .bind(to_wit(SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT))))
        .map_err(|e| format!("bind: {e:?}"))?;
    let _ = listener.set_listen_backlog_size(32);
    let mut incoming = listener.listen().map_err(|e| format!("listen: {e:?}"))?;
    event("relay-listening", &[("port", PORT.to_string())]);
    wit_bindgen::spawn_local(expiries());
    while let Some(socket) = incoming.next().await {
        wit_bindgen::spawn_local(serve(Conn::new(socket)));
    }
    Ok(())
}

struct StandIn;

impl exports::wasi::cli::run::Guest for StandIn {
    async fn run() -> Result<(), ()> {
        listen_and_serve().await.map_err(|reason| {
            event("relay-error", &[("reason", reason)]);
        })
    }
}

export!(StandIn);
