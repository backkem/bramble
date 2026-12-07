//! The glue: exports `wasi:cli/run@0.3.0` (world `wasmnet:app/app`), listens where
//! `app.bramble-http-edge.listen` says, and serves each connection of the node's out side in a
//! task of its own: one request, made through `wasi:http/client`, or one WebSocket, through
//! `bramble:http/websocket`. Journals only what fails, never a URL. Compiled for wasm only.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::future::{Future, poll_fn};
use std::net::SocketAddr;
use std::rc::Rc;
use std::task::Poll;

use bramble_http_wire::{self as wire, Message as WireMessage, Received, Receiver, Target};
use wasip3::http::types::{
    ErrorCode, Fields, Method, Request as HttpRequest, Response as HttpResponse, Scheme,
};
use wasip3::sockets::types::{IpAddressFamily, TcpSocket};
use wasmnet_app_kit::to_wit;
use wit_bindgen::{StreamReader, StreamResult, StreamWriter};

use crate::{Asked, LISTEN_KEY, asked, own_answer, passed_answer};

wasmnet_app_kit::app_bindings!();

mod ws {
    wit_bindgen::generate!({
        inline: "package bramble:http-edge-imports; world ws { import bramble:http/websocket@0.1.0; }",
        path: "../bramble-http-out/wit",
        with: {
            "wasi:http/types@0.3.0": wasip3::http::types,
        },
        generate_all,
    });
}

use ws::bramble::http::websocket::{self, Message, OpenError};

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

/// Serves one connection: a request head, its body, and what it asks for.
async fn serve(mut conn: Conn) {
    let mut buf = Vec::new();
    let (request, used) = loop {
        match wire::request(&buf) {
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
        }) => {
            let answer = match exchange(&method, &url, &fields, body).await {
                Ok((status, fields, body)) => passed_answer(status, &fields, &body),
                Err(why) => {
                    event("edge-failed", &[("reason", why)]);
                    own_answer(502, None)
                }
            };
            write(&mut conn.tx, answer).await;
        }
        Ok(Asked::WebSocket {
            url,
            fields,
            protocols,
            key,
        }) => socket(conn, url, fields, protocols, key, after).await,
    }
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

/// One request through `wasi:http/client`, its answer read whole.
async fn exchange(
    method: &str,
    url: &Target,
    fields: &[(String, Vec<u8>)],
    body: Vec<u8>,
) -> Result<Whole, String> {
    let headers = Fields::from_list(fields).map_err(|e| format!("fields: {e:?}"))?;
    let (mut body_writer, body_reader) = wasip3::wit_stream::new::<u8>();
    let (trailers_writer, trailers) =
        wasip3::wit_future::new::<Result<Option<Fields>, ErrorCode>>(|| Ok(None));
    drop(trailers_writer);
    let (request, _sent) = HttpRequest::new(headers, Some(body_reader), trailers, None);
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
        if body.len() > ANSWER_BODY {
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
        wit_bindgen::spawn_local(serve(Conn::new(socket)));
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
