//! The glue: exports `wasi:cli/run@0.3.0`, reads commands on stdin, runs each on a TCP
//! connection of its own over `wasi:sockets`, and writes each answer line to stdout. Compiled
//! for wasm only.
//!
//! One component-model task. `run` polls stdout's stream together with the loop that reads
//! stdin and polls every request that is under way; a request that ends hands back its line,
//! which the loop writes before it goes on.

// The `export!` glue needs unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::{IntoFuture as _, poll_fn};
use std::net::IpAddr;
use std::net::SocketAddr;
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::task::Poll;

use wasip3::clocks::{monotonic_clock, system_clock};
use wasip3::sockets::ip_name_lookup;
use wasip3::sockets::types::{
    IpAddress, IpAddressFamily, IpSocketAddress, Ipv4SocketAddress, Ipv6SocketAddress, TcpSocket,
};
use wit_bindgen::{StreamReader, StreamResult, StreamWriter};

use crate::{
    Command, MAX_LINE, MAX_RESPONSE, Read, Response, Signing, Verb, Via, answer_line, event_line,
    read_page, read_response, signing_line,
};

struct Client;

impl wasip3::exports::cli::run::Guest for Client {
    async fn run() -> Result<(), ()> {
        let (mut out, out_reader) = wasip3::wit_stream::new::<u8>();
        let stdout = wasip3::cli::stdout::write_via_stream(out_reader).into_future();
        let main = async move {
            serve(&mut out).await;
            drop(out);
        };
        let ((), _) = join(main, stdout).await;
        Ok(())
    }
}

wasip3::cli::command::export!(Client);

/// A request under way; it ends with its answer line.
type Request = Pin<Box<dyn Future<Output = String>>>;
/// A read of stdin under way; it hands the stream back.
type StdinRead = Pin<Box<dyn Future<Output = (StreamReader<u8>, StreamResult, Vec<u8>)>>>;

enum Next {
    Stdin(StreamReader<u8>, StreamResult, Vec<u8>),
    Done(usize, String),
}

/// Reads commands until stdin ends and runs each; returns once stdin has ended and every
/// request has been answered.
async fn serve(out: &mut StreamWriter<u8>) {
    let (rx, _done) = wasip3::cli::stdin::read_via_stream();
    let mut stdin: Option<StdinRead> = Some(Box::pin(read_stdin(rx)));
    let mut requests: Vec<Request> = Vec::new();
    let cache: Cache = Rc::new(RefCell::new(BTreeMap::new()));
    let mut line: Vec<u8> = Vec::new();
    let mut signing: Option<Signing> = None;
    while stdin.is_some() || !requests.is_empty() {
        let next = poll_fn(|cx| {
            if let Some(read) = stdin.as_mut()
                && let Poll::Ready((rx, status, chunk)) = read.as_mut().poll(cx)
            {
                return Poll::Ready(Next::Stdin(rx, status, chunk));
            }
            for (i, request) in requests.iter_mut().enumerate() {
                if let Poll::Ready(text) = request.as_mut().poll(cx) {
                    return Poll::Ready(Next::Done(i, text));
                }
            }
            Poll::Pending
        })
        .await;
        match next {
            Next::Done(i, text) => {
                drop(requests.remove(i));
                // If the host stops reading stdout there is no one left to tell.
                drop(out.write_all(text.into_bytes()).await);
            }
            Next::Stdin(rx, status, chunk) => {
                stdin = None;
                for b in chunk {
                    if b != b'\n' {
                        if line.len() <= MAX_LINE {
                            line.push(b);
                        }
                        continue;
                    }
                    if line.last() == Some(&b'\r') {
                        line.pop();
                    }
                    let text = String::from_utf8_lossy(&line).into_owned();
                    line.clear();
                    if let Some(set) = signing_line(&text) {
                        match set {
                            Ok(key) => signing = key,
                            Err(reason) => {
                                let text = event_line("command-error", &[("reason", reason)]);
                                drop(out.write_all(text.into_bytes()).await);
                            }
                        }
                        continue;
                    }
                    match Command::parse(&text) {
                        Ok(Some(mut command)) => {
                            command.signing = signing.clone();
                            requests.push(Box::pin(run(command, cache.clone())));
                        }
                        Ok(None) => {}
                        Err(reason) => {
                            let text = event_line("command-error", &[("reason", reason)]);
                            drop(out.write_all(text.into_bytes()).await);
                        }
                    }
                }
                if !matches!(status, StreamResult::Dropped) {
                    stdin = Some(Box::pin(read_stdin(rx)));
                }
            }
        }
    }
}

async fn read_stdin(mut rx: StreamReader<u8>) -> (StreamReader<u8>, StreamResult, Vec<u8>) {
    let (status, chunk) = rx.read(Vec::with_capacity(4096)).await;
    (rx, status, chunk)
}

/// Resolved names, with when each stops being kept (ns), shared by every command.
type Cache = Rc<RefCell<BTreeMap<String, (IpAddr, u64)>>>;

/// One command, start to end: its answer line, or for a `list` with `pages=all` one line per
/// page, each page asked once the one before it has answered.
async fn run(mut command: Command, cache: Cache) -> String {
    let mut lines = String::new();
    loop {
        let (line, next) = once(&command, &cache).await;
        lines.push_str(&line);
        match next {
            Some(token) if command.all_pages && command.page < MAX_PAGES => {
                command.token = Some(token);
                command.page += 1;
            }
            _ => return lines,
        }
    }
}

/// The most pages one `list` command follows.
const MAX_PAGES: u32 = 1_000;

/// `name`'s address: from the cache while it is kept, else looked up (and kept for `keep_ms`).
/// Also how long that took, in µs, and whether it came from the cache.
async fn resolve(name: &str, keep_ms: u64, cache: &Cache) -> Result<(IpAddr, u64, bool), String> {
    let now = monotonic_clock::now();
    if let Some((ip, until)) = cache.borrow().get(name)
        && *until > now
    {
        return Ok((*ip, 0, true));
    }
    let found = ip_name_lookup::resolve_addresses(name.to_owned())
        .await
        .map_err(|e| format!("resolve-{e:?}"))?;
    let ip = found
        .into_iter()
        .map(|a| match a {
            IpAddress::Ipv4((a, b, c, d)) => IpAddr::from([a, b, c, d]),
            IpAddress::Ipv6((a, b, c, d, e, f, g, h)) => {
                IpAddr::from(std::net::Ipv6Addr::new(a, b, c, d, e, f, g, h))
            }
        })
        .next()
        .ok_or_else(|| "resolve-none".to_owned())?;
    let done = monotonic_clock::now();
    if keep_ms > 0 {
        cache.borrow_mut().insert(
            name.to_owned(),
            (ip, done.saturating_add(keep_ms.saturating_mul(1_000_000))),
        );
    }
    Ok((ip, done.saturating_sub(now) / 1_000, false))
}

/// One request: its answer line, and a listing's next continuation token. A name is resolved
/// first; with `again=`, a request whose connection could not be made or ended before any
/// answer is sent again, all within the command's timeout.
async fn once(command: &Command, cache: &Cache) -> (String, Option<String>) {
    let started = monotonic_clock::now();
    let limit = command.timeout.saturating_mul(1_000_000);
    let deadline = started.saturating_add(limit);
    let mut command = command.clone();
    let mut tries = 0;
    let (outcome, request, sent, received) = loop {
        tries += 1;
        let left = deadline.saturating_sub(monotonic_clock::now());
        let mut via = Via {
            address: None,
            resolve_us: 0,
            cached: false,
            tries,
        };
        if let Some(name) = command.name.clone() {
            match within(left, resolve(&name, command.cache, cache)).await {
                Some(Ok((ip, us, cached))) => {
                    command.to = SocketAddr::new(ip, command.to.port());
                    via.address = Some(command.to);
                    via.resolve_us = us;
                    via.cached = cached;
                }
                found => {
                    command.via = Some(via);
                    let why = match found {
                        Some(Err(why)) => why,
                        _ => "timeout".to_owned(),
                    };
                    let (request, sent) = command.request();
                    break (Err(why), request, sent, 0);
                }
            }
        }
        if command.name.is_some() || command.again > 0 {
            command.via = Some(via);
        }
        command.now = wall_ms();
        let (request, sent) = command.request();
        let mut received = 0;
        let left = deadline.saturating_sub(monotonic_clock::now());
        let outcome = within(left, exchange(&command, &request, &mut received))
            .await
            .unwrap_or_else(|| Err("timeout".to_owned()));
        let again = tries <= command.again
            && received == 0
            && matches!(&outcome, Err(r) if r == "closed" || r.starts_with("connect-"));
        if !again {
            break (outcome, request, sent, received);
        }
    };
    let elapsed = monotonic_clock::now().saturating_sub(started) / 1_000;
    let next = match (&outcome, command.verb) {
        (Ok(r), Verb::List) if r.status == 200 => read_page(&r.body).and_then(|p| p.next),
        _ => None,
    };
    let line = answer_line(&command, &outcome, sent, request.len(), received, elapsed);
    (line, next)
}

/// Connects, sends `request` and reads the answer, both at once: an answer may come before
/// the request is all sent (a refusal before the body). `received` counts the answer's bytes.
async fn exchange(
    command: &Command,
    request: &[u8],
    received: &mut usize,
) -> Result<Response, String> {
    let family = if command.to.is_ipv4() {
        IpAddressFamily::Ipv4
    } else {
        IpAddressFamily::Ipv6
    };
    let socket = TcpSocket::create(family).map_err(|e| format!("connect-{e:?}"))?;
    socket
        .connect(to_wit(command.to))
        .await
        .map_err(|e| format!("connect-{e:?}"))?;
    let (mut rx, _rx_done) = socket.receive();
    let (mut tx, tx_reader) = wasip3::wit_stream::new::<u8>();
    let _sending = socket.send(tx_reader);
    let head_only = command.verb == Verb::Head;
    let pace = command.pace;
    let write = async move {
        let pieces: Vec<&[u8]> = match pace {
            None => vec![request],
            Some((chunk, _)) => request.chunks(chunk as usize).collect(),
        };
        for (i, piece) in pieces.iter().enumerate() {
            if i > 0
                && let Some((_, every)) = pace
            {
                monotonic_clock::wait_for(every.saturating_mul(1_000_000)).await;
            }
            if !tx.write_all(piece.to_vec()).await.is_empty() {
                return;
            }
        }
        // The sending side stays open until the answer: no FIN before it.
        std::future::pending::<()>().await;
    };
    let read = async {
        let mut buf = Vec::new();
        loop {
            let (status, chunk) = rx.read(Vec::with_capacity(64 * 1024)).await;
            let eof = matches!(status, StreamResult::Dropped);
            buf.extend_from_slice(&chunk);
            *received = buf.len();
            if buf.len() > MAX_RESPONSE {
                return Err("too-large".to_owned());
            }
            match read_response(&buf, head_only, eof) {
                Read::Done(response) => return Ok(response),
                Read::Malformed(_) => return Err("malformed".to_owned()),
                Read::Partial if eof => return Err("closed".to_owned()),
                Read::Partial => {}
            }
        }
    };
    let (mut write, mut read) = (pin!(write), pin!(read));
    let mut writing = true;
    poll_fn(|cx| {
        if let Poll::Ready(answer) = read.as_mut().poll(cx) {
            return Poll::Ready(answer);
        }
        if writing && write.as_mut().poll(cx).is_ready() {
            writing = false;
        }
        Poll::Pending
    })
    .await
}

/// `future`'s output, or `None` if `ns` pass first.
async fn within<T>(ns: u64, future: impl Future<Output = T>) -> Option<T> {
    let mut future = pin!(future);
    let mut timer = pin!(monotonic_clock::wait_for(ns));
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

/// The device's wall clock in ms since the Unix epoch: a signature's date (0 before the epoch).
fn wall_ms() -> u64 {
    let now = system_clock::now();
    u64::try_from(now.seconds)
        .unwrap_or(0)
        .saturating_mul(1_000)
        .saturating_add(u64::from(now.nanoseconds / 1_000_000))
}
