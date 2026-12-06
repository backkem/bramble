//! The glue: exports `wasi:cli/run@0.3.0`, reads the settings from `wasi:config`, listens for
//! visitors over `wasi:sockets` TCP, carries the rules' asks to the store interface ([`Glue`],
//! the rules' [`Env`]), runs the notes the board follows, and writes one event line per request
//! and per follow to stdout. Compiled for wasm only.
//!
//! One component-model task. `run` polls the accept stream, every connection's future, every
//! follow's future and the writer of stdout itself; nothing is spawned.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::future::{IntoFuture as _, poll_fn};
use std::net::SocketAddr;
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::task::Poll;

use wasip3::clocks::{monotonic_clock, system_clock};
use wasip3::sockets::types::{
    IpAddressFamily, IpSocketAddress, Ipv4SocketAddress, Ipv6SocketAddress, TcpSocket,
};
use wit_bindgen::{StreamReader, StreamResult, StreamWriter};

use crate::board::{Board, Env, Failed, StoreAsk};
use crate::http::{
    Answer, Framing, Head, ReadAnswer, Request, StoreAnswer, read_answer, read_head, store_request,
};
use crate::limits::{
    BODY_TIME, HEAD_TIME, IDLE_TIME, MAX_BODY, MAX_CONNECTIONS, MAX_HEAD, MAX_REQUESTS,
    MAX_STORE_ANSWER, STORE_CONNECT, WRITE_CHUNK, WRITE_TIME,
};
use crate::{Settings, event_line};

/// Bindings for what `wasip3` does not cover: `wasi:config/store` (world
/// `bramble:node/app-noticeboard`, `wit/` at the root).
mod bindings {
    wit_bindgen::generate!({
        world: "bramble:node/app-noticeboard@0.1.0",
        path: "../../wit",
        generate_all,
    });
}

use bindings::wasi::config::store;

/// The listen backlog asked of the netstack (it honours up to 64).
const BACKLOG: u64 = 64;
/// The most event lines waiting for stdout; more are counted, not kept.
const MAX_LINES: usize = 1_024;

struct App;

impl wasip3::exports::cli::run::Guest for App {
    async fn run() -> Result<(), ()> {
        let (out, out_reader) = wasip3::wit_stream::new::<u8>();
        let stdout = wasip3::cli::stdout::write_via_stream(out_reader).into_future();
        let (result, _) = join(serve(out), stdout).await;
        result
    }
}

wasip3::cli::command::export!(App);

/// What every connection and follow shares: the board, the store's address, the lines.
struct Shared {
    board: Board,
    glue: Glue,
    lines: RefCell<Vec<String>>,
}

impl Shared {
    fn print(&self, line: String) {
        let mut lines = self.lines.borrow_mut();
        if lines.len() < MAX_LINES {
            lines.push(line);
        }
    }
}

/// The rules' [`Env`]: the store interface over `wasi:sockets`, and the clocks.
struct Glue {
    store: SocketAddr,
    /// The key its box issued it, if any.
    key: Option<crate::Key>,
}

impl Env for Glue {
    async fn ask(&self, ask: StoreAsk) -> Result<StoreAnswer, Failed> {
        ask_store(self.store, self.key.as_ref(), &ask).await
    }

    async fn sleep(&self, ms: u64) {
        monotonic_clock::wait_for(ms.saturating_mul(1_000_000)).await;
    }

    fn wall_ms(&self) -> u64 {
        wall_ms()
    }
}

/// The wall clock in ms since the Unix epoch (0 before it).
fn wall_ms() -> u64 {
    let now = system_clock::now();
    u64::try_from(now.seconds)
        .unwrap_or(0)
        .saturating_mul(1_000)
        .saturating_add(u64::from(now.nanoseconds / 1_000_000))
}

type Task = Pin<Box<dyn Future<Output = ()>>>;
type Accepting = Pin<Box<dyn Future<Output = (StreamReader<TcpSocket>, Option<TcpSocket>)>>>;
type Writing = Pin<Box<dyn Future<Output = StreamWriter<u8>>>>;

/// Reads the settings, listens, and serves until the accept stream ends; an error is printed
/// and returned, so the app host sees the replica's program end.
async fn serve(mut out: StreamWriter<u8>) -> Result<(), ()> {
    let fail = |why: String| event_line("noticeboard-error", &[("reason", why)]);
    let settings = match store::get_all()
        .map_err(|e| format!("config: {e:?}"))
        .and_then(|pairs| Settings::from_config(pairs).map_err(|e| e.to_string()))
    {
        Ok(s) => s,
        Err(why) => {
            drop(out.write_all(fail(why).into_bytes()).await);
            return Err(());
        }
    };
    let (listener, incoming) = match listen(settings.listen) {
        Ok(l) => l,
        Err(why) => {
            drop(out.write_all(fail(why).into_bytes()).await);
            return Err(());
        }
    };
    let shared = Rc::new(Shared {
        glue: Glue {
            store: settings.store,
            key: settings.key.clone(),
        },
        lines: RefCell::new(vec![event_line(
            "noticeboard-listening",
            &[
                ("address", settings.listen.to_string()),
                ("store", settings.store.to_string()),
                ("bucket", settings.bucket.clone()),
                ("site", settings.site.clone().unwrap_or_default()),
            ],
        )]),
        board: Board::new(settings),
    });
    let mut accepting: Option<Accepting> = Some(accept_next(incoming));
    let mut conns: Vec<Task> = Vec::new();
    let mut follows: Vec<Task> = Vec::new();
    let mut writer: Option<StreamWriter<u8>> = Some(out);
    let mut writing: Option<Writing> = None;
    let mut count = 0u64;
    poll_fn(|cx| {
        loop {
            let mut progress = false;
            if let Some(a) = accepting.as_mut()
                && let Poll::Ready((incoming, next)) = a.as_mut().poll(cx)
            {
                match next {
                    Some(socket) => {
                        count += 1;
                        if conns.len() >= MAX_CONNECTIONS {
                            drop(socket);
                            shared.print(event_line(
                                "noticeboard-refused",
                                &[("reason", "too-many-connections".to_owned())],
                            ));
                        } else {
                            conns.push(Box::pin(connection(shared.clone(), count, socket)));
                        }
                        accepting = Some(accept_next(incoming));
                    }
                    None => accepting = None,
                }
                progress = true;
            }
            conns.retain_mut(|c| c.as_mut().poll(cx).is_pending());
            for f in shared.board.take_follows() {
                follows.push(Box::pin(follow(shared.clone(), f)));
                progress = true;
            }
            follows.retain_mut(|f| f.as_mut().poll(cx).is_pending());
            if writing.is_none()
                && let Some(w) = writer.take()
            {
                let text: String = shared.lines.borrow_mut().drain(..).collect();
                if text.is_empty() {
                    writer = Some(w);
                } else {
                    let mut w = w;
                    writing = Some(Box::pin(async move {
                        // If the host stops reading stdout there is no one left to tell.
                        drop(w.write_all(text.into_bytes()).await);
                        w
                    }));
                }
            }
            if let Some(f) = writing.as_mut()
                && let Poll::Ready(w) = f.as_mut().poll(cx)
            {
                writer = Some(w);
                writing = None;
                progress = true;
            }
            if !progress {
                break;
            }
        }
        if accepting.is_none() && conns.is_empty() && follows.is_empty() && writing.is_none() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    // The listener must outlive the loop: dropping it stops listening.
    drop(listener);
    if let Some(mut w) = writer {
        let line = fail("the accept stream ended".to_owned());
        drop(w.write_all(line.into_bytes()).await);
    }
    Err(())
}

/// Follows one note to its end, and says how it ended.
async fn follow(shared: Rc<Shared>, f: crate::board::Follow) {
    let id = f.id.clone();
    shared.print(event_line("noticeboard-follow", &[("id", id.clone())]));
    let started = now_ms();
    let (end, trail) = shared.board.follow(&shared.glue, f).await;
    shared.print(event_line(
        "noticeboard-followed",
        &[
            ("id", id),
            ("end", end.word().to_owned()),
            ("store", trail.word()),
            ("elapsed-ms", now_ms().saturating_sub(started).to_string()),
        ],
    ));
}

/// Opens the listener.
fn listen(at: SocketAddr) -> Result<(TcpSocket, StreamReader<TcpSocket>), String> {
    let listener = TcpSocket::create(family(at)).map_err(|e| format!("create: {e:?}"))?;
    listener
        .set_listen_backlog_size(BACKLOG)
        .map_err(|e| format!("backlog: {e:?}"))?;
    listener
        .bind(to_wit(at))
        .map_err(|e| format!("bind {at}: {e:?}"))?;
    let incoming = listener.listen().map_err(|e| format!("listen: {e:?}"))?;
    Ok((listener, incoming))
}

/// The next connection from the accept stream (the future owns the stream and gives it back).
fn accept_next(mut incoming: StreamReader<TcpSocket>) -> Accepting {
    Box::pin(async move {
        let next = incoming.next().await;
        (incoming, next)
    })
}

/// What reading a request came to.
enum Got {
    /// A head, and its body.
    Request(Request, Vec<u8>),
    /// The visitor closed, or was idle too long: nothing to answer.
    Gone,
    /// An answer of the noticeboard's own, after which the connection closes.
    Refused(u16, &'static str),
}

/// Serves one visitor connection until either side ends it.
async fn connection(shared: Rc<Shared>, conn: u64, socket: TcpSocket) {
    let (mut rx, _rx_done) = socket.receive();
    let (mut tx, tx_reader) = wasip3::wit_stream::new::<u8>();
    let send_done = socket.send(tx_reader);
    let mut buf: Vec<u8> = Vec::new();
    let mut served = 0u32;
    loop {
        let got = next_request(&mut rx, &mut buf).await;
        let started_us = now_us();
        let (mut answer, request, trail) = match got {
            Got::Gone => break,
            Got::Refused(status, why) => {
                let mut a = Answer::text(status, why);
                a.close = true;
                (a, None, None)
            }
            Got::Request(request, body) => {
                let (answer, trail) = shared.board.answer(&shared.glue, &request, &body).await;
                (answer, Some(request), Some(trail))
            }
        };
        served += 1;
        if request.as_ref().is_none_or(Request::closes) || served >= MAX_REQUESTS {
            answer.close = true;
        }
        let written = within(WRITE_TIME, write(&mut tx, &answer)).await == Some(true);
        let mut fields = vec![("conn", conn.to_string())];
        if let Some(r) = &request {
            fields.push(("method", r.method.clone()));
            fields.push(("path", r.target.clone()));
        }
        fields.push(("status", answer.status.to_string()));
        if let Some(ack) = answer.field("x-bramble-ack") {
            fields.push(("ack", ack.to_owned()));
        }
        if let Some(t) = &trail {
            fields.push(("store", t.word()));
        }
        fields.push(("bytes", answer.body.len().to_string()));
        fields.push((
            "elapsed-us",
            now_us().saturating_sub(started_us).to_string(),
        ));
        if !written {
            fields.push(("written", "no".to_owned()));
        }
        shared.print(event_line("noticeboard-request", &fields));
        if answer.close || !written {
            break;
        }
    }
    // Our FIN, after everything written; then nothing more is read.
    drop(tx);
    drop(within(WRITE_TIME, send_done.into_future()).await);
    drop(rx);
}

/// Reads one request: a head within [`IDLE_TIME`] for its first byte and [`HEAD_TIME`] for the
/// rest, then its body (at most [`MAX_BODY`] bytes) within [`BODY_TIME`].
async fn next_request(rx: &mut StreamReader<u8>, buf: &mut Vec<u8>) -> Got {
    let mut deadline = now_ms().saturating_add(if buf.is_empty() { IDLE_TIME } else { HEAD_TIME });
    let request = loop {
        match read_head(buf) {
            Head::Complete(request, len) => {
                buf.drain(..len.min(buf.len()));
                break request;
            }
            Head::TooLarge => return Got::Refused(431, "the request head is too large"),
            Head::Invalid(why) => return Got::Refused(400, why),
            Head::Partial => {}
        }
        let wait = deadline.saturating_sub(now_ms());
        let room = (MAX_HEAD + 1).saturating_sub(buf.len()).max(1);
        let Some((status, chunk)) = within(wait, rx.read(Vec::with_capacity(room))).await else {
            return if buf.is_empty() {
                Got::Gone
            } else {
                Got::Refused(408, "the request head took too long")
            };
        };
        if buf.is_empty() && !chunk.is_empty() {
            deadline = now_ms().saturating_add(HEAD_TIME);
        }
        buf.extend_from_slice(&chunk);
        if matches!(status, StreamResult::Dropped) && matches!(read_head(buf), Head::Partial) {
            return Got::Gone;
        }
    };
    let want = match request.framing() {
        Framing::None => 0,
        Framing::Refused(status, why) => return Got::Refused(status, why),
        Framing::Length(n) if n > MAX_BODY as u64 => {
            return Got::Refused(413, "a body larger than 2048 bytes");
        }
        // At most MAX_BODY, so it fits.
        Framing::Length(n) => n as usize,
    };
    let deadline = now_ms().saturating_add(BODY_TIME);
    while buf.len() < want {
        let wait = deadline.saturating_sub(now_ms());
        let room = want - buf.len();
        let Some((status, chunk)) = within(wait, rx.read(Vec::with_capacity(room))).await else {
            return Got::Refused(408, "the request body took too long");
        };
        buf.extend_from_slice(&chunk);
        if matches!(status, StreamResult::Dropped) && buf.len() < want {
            return Got::Gone;
        }
    }
    let body: Vec<u8> = buf.drain(..want).collect();
    Got::Request(request, body)
}

/// One exchange with the store interface, on a connection of its own, within the ask's time.
async fn ask_store(
    store: SocketAddr,
    key: Option<&crate::Key>,
    ask: &StoreAsk,
) -> Result<StoreAnswer, Failed> {
    let started = now_ms();
    let socket = TcpSocket::create(family(store)).map_err(|_| Failed::Unreached)?;
    match within(STORE_CONNECT, socket.connect(to_wit(store))).await {
        Some(Ok(())) => {}
        _ => return Err(Failed::Unreached),
    }
    let (mut rx, _rx_done) = socket.receive();
    let (mut tx, tx_reader) = wasip3::wit_stream::new::<u8>();
    let _sending = socket.send(tx_reader);
    let key = key.map(|k| (k, wall_ms()));
    let request = store_request(ask.method, &ask.path, store, &ask.fields, &ask.body, key);
    let head_only = ask.method == "HEAD";
    let exchange = async {
        if !tx.write_all(request).await.is_empty() {
            return Err(Failed::Late);
        }
        let mut buf = Vec::new();
        loop {
            let (status, chunk) = rx.read(Vec::with_capacity(64 * 1024)).await;
            let eof = matches!(status, StreamResult::Dropped);
            buf.extend_from_slice(&chunk);
            if buf.len() > MAX_STORE_ANSWER {
                return Err(Failed::Late);
            }
            match read_answer(&buf, head_only, eof) {
                ReadAnswer::Done(a) => return Ok(a),
                ReadAnswer::Malformed(_) => return Err(Failed::Late),
                ReadAnswer::Partial if eof => return Err(Failed::Late),
                ReadAnswer::Partial => {}
            }
        }
    };
    let left = ask.time.saturating_sub(now_ms().saturating_sub(started));
    within(left, exchange).await.unwrap_or(Err(Failed::Late))
}

/// Writes `answer`: its head, then its body in chunks. False if the visitor is gone.
async fn write(tx: &mut StreamWriter<u8>, answer: &Answer) -> bool {
    if !tx.write_all(answer.head()).await.is_empty() {
        return false;
    }
    for chunk in answer.body.chunks(WRITE_CHUNK) {
        if !tx.write_all(chunk.to_vec()).await.is_empty() {
            return false;
        }
    }
    true
}

fn now_ms() -> u64 {
    monotonic_clock::now() / 1_000_000
}

fn now_us() -> u64 {
    monotonic_clock::now() / 1_000
}

/// `future`'s output, or `None` if `ms` pass first.
async fn within<T>(ms: u64, future: impl Future<Output = T>) -> Option<T> {
    let mut future = pin!(future);
    let mut timer = pin!(monotonic_clock::wait_for(ms.saturating_mul(1_000_000)));
    poll_fn(|cx| {
        if let Poll::Ready(v) = future.as_mut().poll(cx) {
            return Poll::Ready(Some(v));
        }
        if timer.as_mut().poll(cx).is_ready() {
            return Poll::Ready(None);
        }
        Poll::Pending
    })
    .await
}

/// Runs two futures to completion in one task, polling each on every wake.
async fn join<A: Future, B: Future>(a: A, b: B) -> (A::Output, B::Output) {
    let (mut a, mut b) = (pin!(a), pin!(b));
    let (mut ra, mut rb) = (None, None);
    poll_fn(move |cx| {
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
                (ra, rb) = (x, y);
                Poll::Pending
            }
        }
    })
    .await
}

fn family(a: SocketAddr) -> IpAddressFamily {
    if a.is_ipv4() {
        IpAddressFamily::Ipv4
    } else {
        IpAddressFamily::Ipv6
    }
}

/// A `std::net` socket address as a `wasi:sockets` one.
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
