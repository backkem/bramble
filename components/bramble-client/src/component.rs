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

use sha2::{Digest as _, Sha256};
use wasip3::clocks::{monotonic_clock, system_clock};
use wasip3::sockets::ip_name_lookup;
use wasip3::sockets::types::{
    IpAddress, IpAddressFamily, IpSocketAddress, Ipv4SocketAddress, Ipv6SocketAddress, TcpSocket,
};
use wit_bindgen::{StreamReader, StreamResult, StreamWriter};

use crate::{
    Command, Input, MAX_RESPONSE, PIECE, Read, Reader, Receiver, Response, Rest, Signing, Upload,
    Verb, Via, answer_line, event_line, read_page, signing_line,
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
    /// The image or the streamed `put` under way answered.
    Image(String),
    /// Input is wanted again, and the reader holds bytes not yet cut.
    Held,
}

/// Where the serve loop hands the parts of an image, or of a `put` past the cap, to its upload,
/// one at a time.
#[derive(Default)]
struct Slot {
    /// The next part, and whether it is the last.
    part: Option<(Vec<u8>, bool)>,
    /// The upload waits for a part: the loop may read stdin.
    hungry: bool,
    /// Stdin ended before the image's last byte.
    ended: bool,
    /// The sender of framed bytes stopped before the last.
    cut: bool,
    /// The last part was taken.
    last: bool,
    /// An image's upload, which hashes every part taken.
    tap: Option<Rc<RefCell<Upload>>>,
}

type Shared = Rc<RefCell<Slot>>;

/// Reads commands until stdin ends and runs each; returns once stdin has ended and every
/// request has been answered. While an image is put (`image`), stdin is read only when its
/// upload waits for its next part, so the device holds one part at a time; lines after an
/// image's bytes are read once it is answered.
async fn serve(out: &mut StreamWriter<u8>) {
    let (rx, _done) = wasip3::cli::stdin::read_via_stream();
    let mut stdin: Option<StdinRead> = Some(Box::pin(read_stdin(rx)));
    // Stdin, while it is not read.
    let mut paused: Option<StreamReader<u8>> = None;
    let mut requests: Vec<Request> = Vec::new();
    let mut image: Option<(Request, Shared)> = None;
    // Framed bytes taken for the job under way, when to say so next, and every how many.
    let mut taken: Option<Said> = None;
    let cache: Cache = Rc::new(RefCell::new(BTreeMap::new()));
    let mut reader = Reader::default();
    let mut signing: Option<Signing> = None;
    while stdin.is_some()
        || paused.is_some()
        || reader.holds()
        || !requests.is_empty()
        || image.is_some()
    {
        let wanted = |image: &Option<(Request, Shared)>| {
            image.as_ref().is_none_or(|(_, slot)| slot.borrow().hungry)
        };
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
            if let Some((job, _)) = image.as_mut()
                && let Poll::Ready(text) = job.as_mut().poll(cx)
            {
                return Poll::Ready(Next::Image(text));
            }
            if wanted(&image) && stdin.is_none() {
                if reader.holds() {
                    return Poll::Ready(Next::Held);
                }
                if let Some(rx) = paused.take() {
                    stdin = Some(Box::pin(read_stdin(rx)));
                    if let Some(read) = stdin.as_mut()
                        && let Poll::Ready((rx, status, chunk)) = read.as_mut().poll(cx)
                    {
                        return Poll::Ready(Next::Stdin(rx, status, chunk));
                    }
                }
            }
            if let Some((_, slot)) = image.as_ref() {
                let mut slot = slot.borrow_mut();
                if slot.hungry && stdin.is_none() && paused.is_none() && !reader.holds() {
                    // Nothing more will come for the upload.
                    slot.ended = true;
                    return Poll::Ready(Next::Held);
                }
            }
            Poll::Pending
        })
        .await;
        let inputs = match next {
            Next::Done(i, text) => {
                drop(requests.remove(i));
                // If the host stops reading stdout there is no one left to tell.
                drop(out.write_all(text.into_bytes()).await);
                continue;
            }
            Next::Image(text) => {
                image = None;
                taken = None;
                // What is left of its bytes, if it ended before them (a refusal), is skipped.
                reader.discard();
                drop(out.write_all(text.into_bytes()).await);
                continue;
            }
            Next::Held => reader.feed(&[]),
            Next::Stdin(rx, status, chunk) => {
                stdin = None;
                if !matches!(status, StreamResult::Dropped) {
                    paused = Some(rx);
                }
                reader.feed(&chunk)
            }
        };
        for read in inputs {
            let (text, follow) = match read {
                Input::Line(text) | Input::Image(text) | Input::Stream(text) => (text, None),
                Input::Put(text, bytes) => (text, Some(bytes)),
                Input::Part(bytes, last) => {
                    if let Some(said) = taken.as_mut()
                        && let Some(text) = said.took(bytes.len() as u64)
                    {
                        drop(out.write_all(text.into_bytes()).await);
                    }
                    if let Some((_, slot)) = image.as_ref() {
                        let mut slot = slot.borrow_mut();
                        slot.part = Some((bytes, last));
                        slot.hungry = false;
                    }
                    continue;
                }
                Input::Cut => {
                    if let Some((_, slot)) = image.as_ref() {
                        let mut slot = slot.borrow_mut();
                        slot.cut = true;
                        slot.hungry = false;
                    }
                    continue;
                }
            };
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
                    if let Some(bytes) = follow {
                        command.body = Some(bytes);
                    }
                    taken = command.taken.map(|every| Said {
                        id: command.id.clone(),
                        every,
                        total: 0,
                        next: every,
                    });
                    if command.stream.is_some() {
                        let slot = Shared::default();
                        image = Some((Box::pin(put_stream(command, slot.clone())), slot));
                    } else if command.verb != Verb::Image {
                        requests.push(Box::pin(run(command, cache.clone())));
                    } else if let Some(upload) = Upload::new(&command) {
                        let slot = Shared::default();
                        image = Some((Box::pin(put_image(upload, slot.clone())), slot));
                    } else {
                        reader.discard();
                    }
                }
                Ok(None) => {}
                Err(reason) => {
                    reader.discard();
                    let text = event_line("command-error", &[("reason", reason)]);
                    drop(out.write_all(text.into_bytes()).await);
                }
            }
        }
    }
}

/// A `put` whose bytes past the cap come from stdin (decision 0072), start to end: its answer
/// line. Its head names their hash; each part is sent as the serve loop hands it over.
async fn put_stream(mut command: Command, slot: Shared) -> String {
    let started = monotonic_clock::now();
    command.now = wall_ms();
    let (head, sent, rest) = command.outgoing();
    let total = head.len() as u64 + rest.len();
    let mut received = 0;
    let outcome = within(
        command.timeout.saturating_mul(1_000_000),
        exchange(&command, &head, rest, Some(&slot), &mut received),
    )
    .await
    .unwrap_or_else(|| Err("timeout".to_owned()));
    let elapsed = monotonic_clock::now().saturating_sub(started) / 1_000;
    let total = usize::try_from(total).unwrap_or(usize::MAX);
    answer_line(&command, &outcome, sent, total, received, elapsed)
}

/// The next part the serve loop hands over, and whether it is the last; `None` if stdin ended
/// first.
async fn next_part(slot: &Shared) -> Option<(Vec<u8>, bool)> {
    poll_fn(|_| {
        let mut slot = slot.borrow_mut();
        if let Some(part) = slot.part.take() {
            slot.hungry = false;
            slot.last = part.1;
            if let Some(upload) = &slot.tap {
                upload.borrow_mut().part(&part.0);
            }
            return Poll::Ready(Some(part));
        }
        if slot.ended || slot.cut {
            slot.hungry = false;
            return Poll::Ready(None);
        }
        // The serve loop polls this again once it has read more.
        slot.hungry = true;
        Poll::Pending
    })
    .await
}

/// Framed bytes taken for a command, said every so many (`taken=`).
struct Said {
    id: String,
    every: u64,
    total: u64,
    next: u64,
}

impl Said {
    /// `n` more bytes taken: the line to say, if another `every` were.
    fn took(&mut self, n: u64) -> Option<String> {
        self.total = self.total.saturating_add(n);
        if self.total < self.next {
            return None;
        }
        while self.next <= self.total {
            self.next = self.next.saturating_add(self.every.max(1));
        }
        Some(event_line(
            "taken",
            &[("id", self.id.clone()), ("bytes", self.total.to_string())],
        ))
    }
}

/// An `image` command, start to end ([`Upload`]): its answer line. Every part read is hashed
/// into the upload as it is taken (the slot's tap). An image that was there is read all the same,
/// to say whether the bytes are its; a failure is answered at once, the rest of its bytes skipped.
async fn put_image(upload: Upload, slot: Shared) -> String {
    let started = monotonic_clock::now();
    let upload = Rc::new(RefCell::new(upload));
    let head = upload.borrow().head();
    let headed = ask(head).await;
    upload.borrow_mut().headed(&headed);
    slot.borrow_mut().tap = Some(upload.clone());
    let put = upload.borrow().put();
    if let Some(mut put) = put {
        put.now = wall_ms();
        let (first, _, rest) = put.outgoing();
        let mut received = 0;
        let outcome = within(
            put.timeout.saturating_mul(1_000_000),
            exchange(&put, &first, rest, Some(&slot), &mut received),
        )
        .await
        .unwrap_or_else(|| Err("timeout".to_owned()));
        upload.borrow_mut().put_answer(&outcome);
    }
    while !slot.borrow().last && upload.borrow().reads_on() {
        if next_part(&slot).await.is_none() {
            break;
        }
    }
    slot.borrow_mut().tap = None;
    let mut upload = upload.borrow_mut();
    upload.finish();
    upload.line(monotonic_clock::now().saturating_sub(started) / 1_000)
}

/// One request of an upload, sent once: its answer. The body is dropped once the request's
/// bytes are made, so that a part is held once.
async fn ask(mut command: Command) -> Result<Response, String> {
    command.now = wall_ms();
    let (request, _) = command.request();
    command.body = None;
    let mut received = 0;
    within(
        command.timeout.saturating_mul(1_000_000),
        exchange(&command, &request, Rest::Nothing, None, &mut received),
    )
    .await
    .unwrap_or_else(|| Err("timeout".to_owned()))
}

async fn read_stdin(mut rx: StreamReader<u8>) -> (StreamReader<u8>, StreamResult, Vec<u8>) {
    let (status, chunk) = rx.read(Vec::with_capacity(64 * 1024)).await;
    (rx, status, chunk)
}

/// Resolved names, with when each stops being kept (ns), shared by every command.
type Cache = Rc<RefCell<BTreeMap<String, (IpAddr, u64)>>>;

/// One command, start to end: its answer line, or for a `list` with `pages=all` one line per
/// page, each page asked once the one before it has answered.
async fn run(mut command: Command, cache: Cache) -> String {
    // Made bytes past the cap are hashed first, a piece at a time with a pause after each
    // MiB, so that no one instant takes all the work of a large object (decision 0072).
    if command.verb == Verb::Put
        && command.body.is_none()
        && let Some((size, version)) = command.made.filter(|(size, _)| *size > crate::MAX_PUT)
    {
        let mut bytes = crate::Made::new(&crate::object_key(&command.path), version, size);
        let mut hash = Sha256::new();
        let mut pieces = 0u32;
        while !bytes.is_empty() {
            hash.update(bytes.next(PIECE));
            pieces += 1;
            if pieces.is_multiple_of(16) {
                monotonic_clock::wait_for(1_000_000).await;
            }
        }
        command.made_hash = Some(hash.finalize().into());
    }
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
    let (outcome, total, sent, received) = loop {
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
                    let (request, sent, rest) = command.outgoing();
                    let total = request.len() as u64 + rest.len();
                    break (Err(why), total, sent, 0);
                }
            }
        }
        if command.name.is_some() || command.again > 0 {
            command.via = Some(via);
        }
        command.now = wall_ms();
        let (request, sent, rest) = command.outgoing();
        let total = request.len() as u64 + rest.len();
        let mut received = 0;
        let left = deadline.saturating_sub(monotonic_clock::now());
        let outcome = within(
            left,
            exchange(&command, &request, rest, None, &mut received),
        )
        .await
        .unwrap_or_else(|| Err("timeout".to_owned()));
        let again = tries <= command.again
            && received == 0
            && matches!(&outcome, Err(r) if r == "closed" || r.starts_with("connect-"));
        if !again {
            break (outcome, total, sent, received);
        }
    };
    let elapsed = monotonic_clock::now().saturating_sub(started) / 1_000;
    let next = match (&outcome, command.verb) {
        (Ok(r), Verb::List) if r.status == 200 => read_page(&r.body).and_then(|p| p.next),
        _ => None,
    };
    let total = usize::try_from(total).unwrap_or(usize::MAX);
    let line = answer_line(&command, &outcome, sent, total, received, elapsed);
    (line, next)
}

/// Connects, sends `request` and then `rest` (made bytes as they are made, or the parts `slot`
/// is handed), and reads the answer, both at once: an answer may come before the request is all
/// sent (a refusal before the body). `received` counts the answer's bytes. A found `GET`'s body
/// is hashed and counted as it comes, not held (decision 0072).
async fn exchange(
    command: &Command,
    request: &[u8],
    rest: Rest,
    slot: Option<&Shared>,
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
                return None;
            }
        }
        match rest {
            Rest::Made(mut made) => {
                while !made.is_empty() {
                    if !tx.write_all(made.next(PIECE)).await.is_empty() {
                        return None;
                    }
                }
            }
            Rest::Stdin(_) => loop {
                let Some((part, last)) = (match slot {
                    Some(slot) => next_part(slot).await,
                    None => None,
                }) else {
                    return Some("short".to_owned());
                };
                if !tx.write_all(part).await.is_empty() {
                    return None;
                }
                if last {
                    break;
                }
            },
            _ => {}
        }
        // The sending side stays open until the answer: no FIN before it.
        std::future::pending::<Option<String>>().await
    };
    let keep = match command.verb {
        Verb::Get => command.show_body.unwrap_or(0),
        _ => usize::MAX,
    };
    let read = async {
        let mut answer = Receiver::new(head_only, keep);
        loop {
            let (status, chunk) = rx.read(Vec::with_capacity(64 * 1024)).await;
            let eof = matches!(status, StreamResult::Dropped);
            *received += chunk.len();
            let read = answer.feed(&chunk, eof);
            if answer.held() > MAX_RESPONSE {
                return Err("too-large".to_owned());
            }
            match read {
                Read::Done(response) => return Ok(response),
                Read::Malformed(_) => return Err("malformed".to_owned()),
                // Its head came and its body ended short: a source gone half way.
                Read::Partial if eof && answer.headed() => return Err("cut".to_owned()),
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
        if writing && let Poll::Ready(failed) = write.as_mut().poll(cx) {
            writing = false;
            if let Some(why) = failed {
                return Poll::Ready(Err(why));
            }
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
