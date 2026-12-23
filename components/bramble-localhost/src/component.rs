//! The glue: exports `wasi:cli/run@0.3.0` (world `wasmnet:app/app`), listens on one TCP address,
//! reads each connection's one request head, and answers it or carries the connection to the page
//! its name is for. Compiled for wasm only.
//!
//! One component-model task: `run` polls the accept stream and every connection; nothing is
//! spawned. The page's bytes go back by handing its receive stream to the visitor's send, so the
//! netstack moves them; the visitor's bytes after the head are copied, since a head goes first.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::future::{IntoFuture as _, poll_fn};
use std::net::SocketAddr;
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::task::Poll;

use wasip3::clocks::monotonic_clock;
use wasip3::sockets::types::{IpAddressFamily, TcpSocket};
use wasmnet_app_kit::{to_std, to_wit};
use wit_bindgen::{StreamReader, StreamResult, StreamWriter};

use crate::{APP, CONNECT_NS, HEAD_NS, MAX_AT_ONCE, Next, Own, Settings};

wasmnet_app_kit::app_bindings!();

use wasi::config::store;

/// The listen backlog asked of the netstack (it honours up to 64).
const BACKLOG: u64 = 64;
/// The most bytes read of a visitor at once.
const READ: usize = 16 * 1024;

/// `work`, unless it takes longer than `ns`.
async fn within<T>(ns: u64, work: impl Future<Output = T>) -> Option<T> {
    let mut work = pin!(work);
    let mut timer = pin!(monotonic_clock::wait_for(ns));
    poll_fn(|cx| {
        if let Poll::Ready(done) = work.as_mut().poll(cx) {
            return Poll::Ready(Some(done));
        }
        timer.as_mut().poll(cx).map(|()| None)
    })
    .await
}

fn socket(at: SocketAddr) -> Result<TcpSocket, String> {
    let family = if at.is_ipv4() {
        IpAddressFamily::Ipv4
    } else {
        IpAddressFamily::Ipv6
    };
    TcpSocket::create(family).map_err(|e| format!("create: {e:?}"))
}

fn listen(at: SocketAddr) -> Result<(TcpSocket, StreamReader<TcpSocket>), String> {
    let listener = socket(at)?;
    listener
        .set_listen_backlog_size(BACKLOG)
        .map_err(|e| format!("backlog: {e:?}"))?;
    listener
        .bind(to_wit(at))
        .map_err(|e| format!("bind {at}: {e:?}"))?;
    let incoming = listener.listen().map_err(|e| format!("listen: {e:?}"))?;
    Ok((listener, incoming))
}

/// Connects to a page within [`CONNECT_NS`].
async fn connect(to: SocketAddr) -> Result<TcpSocket, String> {
    let page = socket(to)?;
    match within(CONNECT_NS, page.connect(to_wit(to))).await {
        Some(Ok(())) => Ok(page),
        Some(Err(e)) => Err(format!("{e:?}")),
        None => Err("timeout".to_owned()),
    }
}

/// The next bytes of `from`; `None` once it has ended.
async fn read(from: &mut StreamReader<u8>) -> Option<Vec<u8>> {
    let (result, bytes) = from.read(Vec::with_capacity(READ)).await;
    match result {
        StreamResult::Complete(_) if !bytes.is_empty() => Some(bytes),
        _ => None,
    }
}

/// What one connection asks: what becomes of it, and the bytes read so far. `None` if it ended
/// before its head did.
async fn asked(settings: &Settings, visitor: &mut StreamReader<u8>) -> Option<(Next, Vec<u8>)> {
    let mut buf = Vec::new();
    let head = async {
        loop {
            buf.extend_from_slice(&read(visitor).await?);
            if let Some(next) = settings.read(&buf) {
                return Some(next);
            }
        }
    };
    let next = match within(HEAD_NS, head).await {
        Some(next) => next?,
        None => Own::text(408, "the request took too long").into(),
    };
    Some((next, buf))
}

/// Writes one of our own answers to `visitor`, whole, and says so.
async fn answer(visitor: &TcpSocket, from: SocketAddr, own: &Own) {
    event(
        "localhost-request",
        &[
            ("from", from.to_string()),
            ("status", own.status.to_string()),
            ("reason", own.why.to_owned()),
        ],
    );
    let (mut out, reader) = wasip3::wit_stream::new::<u8>();
    let sent = visitor.send(reader);
    drop(out.write_all(own.bytes()).await);
    drop(out);
    drop(sent.await);
}

/// Carries what `visitor` sends to the page, after `first`, until either ends.
async fn carry(first: Vec<u8>, mut visitor: StreamReader<u8>, mut page: StreamWriter<u8>) {
    let mut next = Some(first);
    while let Some(bytes) = next {
        if !page.write_all(bytes).await.is_empty() {
            return;
        }
        next = read(&mut visitor).await;
    }
}

/// One connection, from its head to the end of its answer.
async fn serve_one(settings: Rc<Settings>, visitor: TcpSocket) {
    let from = visitor
        .get_remote_address()
        .map(to_std)
        .unwrap_or_else(|_| SocketAddr::from(([0, 0, 0, 0], 0)));
    let (mut from_visitor, _visitor_done) = visitor.receive();
    let Some((next, buf)) = asked(&settings, &mut from_visitor).await else {
        return;
    };
    let (name, to, mut first, taken) = match next {
        Next::Answer(own) => return answer(&visitor, from, &own).await,
        Next::Relay {
            name,
            to,
            head,
            taken,
        } => (name, to, head, taken),
    };
    event(
        "localhost-request",
        &[("from", from.to_string()), ("name", name.clone())],
    );
    let page = match connect(to).await {
        Ok(page) => page,
        Err(reason) => {
            event("localhost-unreached", &[("name", name), ("reason", reason)]);
            let own = Own::text(502, "this name's page does not answer");
            return answer(&visitor, from, &own).await;
        }
    };
    first.extend_from_slice(buf.get(taken..).unwrap_or_default());
    let (from_page, _page_done) = page.receive();
    let (to_page, reader) = wasip3::wit_stream::new::<u8>();
    let _asking = page.send(reader);
    let mut asking = pin!(carry(first, from_visitor, to_page));
    let mut answering = pin!(visitor.send(from_page).into_future());
    let mut asked = false;
    // The answer's end is the connection's: a visitor may end its half first, and still be told.
    poll_fn(|cx| {
        asked = asked || asking.as_mut().poll(cx).is_ready();
        answering.as_mut().poll(cx).map(drop)
    })
    .await;
}

type Accepting = Pin<Box<dyn Future<Output = (StreamReader<TcpSocket>, Option<TcpSocket>)>>>;

fn accept_next(mut incoming: StreamReader<TcpSocket>) -> Accepting {
    Box::pin(async move {
        let next = incoming.next().await;
        (incoming, next)
    })
}

async fn serve() -> Result<(), String> {
    let pairs = store::get_all().map_err(|e| format!("config: {e:?}"))?;
    let settings = Rc::new(Settings::from_config(pairs)?);
    let (_listener, incoming) = listen(settings.listen)?;
    let names: Vec<&str> = settings.names.keys().map(String::as_str).collect();
    event(
        "localhost-listening",
        &[
            ("address", settings.listen.to_string()),
            ("names", names.join(",")),
        ],
    );
    let mut accepting = accept_next(incoming);
    let mut serving: Vec<Pin<Box<dyn Future<Output = ()>>>> = Vec::new();
    loop {
        let (incoming, visitor) = poll_fn(|cx| {
            serving.retain_mut(|s| s.as_mut().poll(cx).is_pending());
            accepting.as_mut().poll(cx)
        })
        .await;
        let visitor = visitor.ok_or("the accept stream ended")?;
        accepting = accept_next(incoming);
        if serving.len() < MAX_AT_ONCE {
            serving.push(Box::pin(serve_one(settings.clone(), visitor)));
        }
    }
}

struct Localhost;

impl exports::wasi::cli::run::Guest for Localhost {
    async fn run() -> Result<(), ()> {
        serve().await.map_err(|reason| {
            event("localhost-error", &[("reason", format!("{APP}: {reason}"))]);
        })
    }
}

export!(Localhost);
