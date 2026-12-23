//! A client device for a Bramble node's store interface: a WASI 0.3 component that runs as a
//! device of its own on the fabric, makes the HTTP requests it reads on stdin, and reports each
//! answer as one event line on stdout. It stands in for an app.
//!
//! ```text
//!  stdin: put p1 10.0.0.1:8080 /photos/a 65536 1 wait=safe
//!        ──▶ PUT /photos/a HTTP/1.1 ... x-bramble-wait: safe ... 65,536 bytes ──▶ the node
//!  stdout: response id=p1 method=PUT path=/photos/a status=200 ack=safe etag=… hash=… size=65536 verified=yes … elapsed-us=…
//! ```
//!
//! Every command runs at once, on a connection of its own (`Connection: close`), beside the
//! commands still running; its line is printed when it ends. Nothing is retried.
//!
//! # Commands (lines on stdin)
//!
//! `<verb> <id> <address> <path or bytes> [arguments] [options]`; `id` is the caller's name for
//! the request, repeated in its answer, and `address` is the node's `ip:port`.
//!
//! | command | sends |
//! |---|---|
//! | `put <id> <addr> <path> <size> <version>` | a `PUT` of `size` bytes (any size a `u32` holds; past [`MAX_PUT`] they are made as they are sent, a piece at a time, after a first pass that hashes them: decision 0072): the bytes `object-make` makes for the object key the path names (bucket `/` key, percent-decoded), so the hash equals the node's and `bramble-sim`'s |
//! | `put <id> <addr> <path> body=<bytes>` | a `PUT` of the given bytes, in the node's byte text (`%20` for a space, `%0A` for a line end): a page with real text in it |
//! | `put <id> <addr> <path> bytes=<n> [sha256=<hex>]` | a `PUT` of the `n` bytes that follow the line on stdin, as they are (any bytes at all). Up to [`MAX_PUT`] they are read whole first; past it (decision 0072) they are sent as they are read, a part of 1 MiB at a time, and the line must name their SHA-256 (`sha256=`), which the request states and signs before its body; the device reads no more of stdin than the part it sends. A refused line's `n` bytes are skipped unread, so that the next line is read as one. With `framed` (any `n`, `sha256=` named) they come as frames ([`Reader`]) |
//! | `get`, `head`, `delete <id> <addr> <path>` | that request |
//! | `list <id> <addr> /<bucket>` | `GET /<bucket>?list-type=2&encoding-type=url`, with the options `prefix=`, `delimiter=`, `max-keys=` and `start-after=` (values in byte text) as query parameters; with `pages=all`, the next page and the next, by `NextContinuationToken`, until the last |
//! | `raw <id> <addr> <bytes>` | the bytes as they are, in the node's byte text (`%0D%0A` for a line end; `%20` for a space), for requests the other commands cannot make |
//! | `image <id> <ip:port> sha256:<hex> bytes=<n>` | the owner's image (decisions 0070 and 0072) from the `n` bytes that follow the line (any `n` from 1): a `HEAD` of `/_images/<hex>`, then, unless it is there, one `PUT` of the bytes as they come, `wait=safe`, stating the name as their hash; one answer line for it all ([`Upload`]). The device holds one part at a time and reads nothing after the bytes until the image is answered; `framed` as for `put` |
//!
//! **The key it signs with** (decision 0052): the line `owner <64 hex digits>` gives the device
//! the owner key's secret, and every later request but a `raw` one is signed as the owner
//! (`Authorization`, `x-amz-date` on the device's wall clock, `x-amz-content-sha256`);
//! `key <id> <secret>` signs with an app's key instead, as Signature Version 4 does, and
//! `unsigned` stops signing. Neither line is answered.
//!
//! **A signature given** (decision 0072, part B): `date=<x-amz-date>` and `auth=<Authorization, in
//! byte text>` on a `put` (which is then `framed`), an `image`, a `get`, a `head` or a `delete`
//! line: the device signs nothing and sends those two fields as given, with
//! `x-amz-content-sha256` the hash the line states (the image's name, or `sha256=`; an empty
//! body's otherwise). So a tool that holds the owner key signs its one request itself and the
//! device never holds the key (`brambled ctl image`, `ctl put`, and `ctl made`'s statuses and
//! deletes, decision 0077).
//!
//! **Framed bytes**: with `framed` on a `put … bytes=<n>` or an `image` line, the `n` bytes come
//! as frames, each a line with its length (1 to [`MAX_FRAME`]) and that many bytes; an empty line
//! where a length should be means the sender stopped: the device gives its request up (it drops
//! the connection, and the node lets the put go) and answers `failed=short`. With `taken=<k>` it
//! says `taken id=<id> bytes=<n>` each time it has taken another `k` bytes of them from stdin, so
//! that a sender can keep only so much ahead of it.
//!
//! Options: `type=<content type>` (a `PUT`'s `Content-Type`, in byte text: `%20` for a space),
//! `wait=safe` and `wait-ms=<n>` (a `PUT` that waits for `safe`: `x-bramble-wait`),
//! `pad=<n>` (append `n` bytes `x` to a `raw` request), `chunk=<n>` with `every=<ms>` (send `n`
//! bytes, then pause, until all is sent: a slow client), `timeout=<ms>` (give up the whole
//! request after this long; default 30,000), `host=<name>` (the `Host` field, instead of the
//! address: an app's name, for a node's layer 7 router), and on a `get`, `body=head` or
//! `body=<n>` (report the first 4,096 or `n` bytes of the body read, at most 65,536).
//!
//! **A name instead of an address** (decision 0030): `address` may be `<name>:<port>`
//! (`noticeboard.local:80`), as a visitor's browser has it. The client resolves the name through
//! `wasi:sockets/ip-name-lookup` (the netstack asks a `.local` name by one-shot mDNS), connects
//! to the first address it gets, and sends the name as `Host` (without `:80`). `cache=<ms>` keeps
//! a resolved address that long for later commands to the same name (a browser keeps one for
//! about a minute); without it the name is resolved for every request. `again=<n>` (at most 8)
//! sends the request again on a fresh connection, up to `n` times, when the connection could not
//! be made or ended before any byte of an answer: what a browser does for an idempotent request
//! whose connection was reset.
//!
//! # Answers (lines on stdout)
//!
//! `response id=<id> method=<m> path=<p>`, then either `status=<n>` and what the answer said
//! (`ack` from `x-bramble-ack`; `short` from `x-bramble-short`, a put short of copies for room; `etag` without quotes; `code`, the S3 error code of an error
//! body; `unavailable`, from `x-bramble-unavailable`; `instance`, from `x-instance` (the
//! replica that answered, as wasmnet's `http-server` names itself); `version`, from
//! `x-version` (the version it says it runs); `replica`, from
//! `x-bramble-replica` (the replica a layer 7 router chose); `close=yes` if the node ended the
//! connection), what this client knows (`hash`, the SHA-256 of the bytes it sent with a `PUT`
//! or read with a `GET`, hashed as they come: a `GET`'s body is not held, beyond what `body=` reports; `size`, those bytes, or a `HEAD`'s `Content-Length`; `verified=yes` or
//! `no`, whether `hash` equals the `ETag`; `type`, a `GET`'s or `HEAD`'s `Content-Type`; for a
//! `list`, `page` (from 1), `entries`, `truncated=yes` or `no`, `next` (the token), then one
//! `key=` per object and one `common=` per common prefix, as the node gave them,
//! percent-encoded), or `failed=<reason>` (`timeout`, `closed`: the
//! connection ended before a whole answer, `connect-…`, `resolve-…`: the name did not resolve,
//! `cut`: the answer's head came and its body ended short, as a node ends a `GET` whose source went half way, `too-large`, `malformed`, `short`: stdin ended before a streamed `put`'s bytes); for a request to a name, `address` (what it resolved to),
//! `resolve-us` and `cached=yes` or `no`, and with `again=`, `tries`; and always
//! `request-bytes`, `response-bytes` and `elapsed-us`, from the request's start to its end on
//! the device's clock; last, for a `get` with `body=`, `body-cut=yes` if the body was longer,
//! and `body=` with its first bytes, each byte outside printable ASCII (and `\`) as `\xNN`
//! (decision 0027 asked for it; the noticeboard's scenarios read the board with it). A
//! malformed command is answered `command-error reason=<why>`.

#![deny(unsafe_code)]

use std::collections::BTreeMap;
use std::net::SocketAddr;

use sha2::{Digest, Sha256};

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;
mod image;

pub use image::Upload;

/// The longest command line read; a longer one is refused whole.
pub const MAX_LINE: usize = 16 * 1024;
/// The largest body a `put` holds whole: one made or read past it is sent as it is made or
/// read (decision 0072).
pub const MAX_PUT: u32 = 2 << 20;
/// A piece of a body made as it is sent.
pub const PIECE: usize = 64 * 1024;
/// The part of a body that comes from stdin which the device holds at a time: 1 MiB, a chunk
/// of the store.
pub const PART: u32 = 1 << 20;
/// The longest frame of framed bytes.
pub const MAX_FRAME: u64 = 16 << 20;
/// The largest answer held, head and body. A found `GET`'s body is not held: it is hashed and
/// counted as it comes, and kept only as far as `body=` reports.
pub const MAX_RESPONSE: usize = (2 << 20) + 64 * 1024;
/// The bytes of a body a `get` with `body=head` reports.
pub const BODY_HEAD: usize = 4 * 1024;
/// The most bytes of a body a `get` reports (`body=<n>`).
pub const MAX_BODY_SHOWN: usize = 64 * 1024;
/// How long a request may take when its command does not say, in ms.
pub const TIMEOUT_MS: u64 = 30_000;

/// What a command does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Verb {
    /// `PUT` of made bytes.
    Put,
    /// `GET`.
    Get,
    /// `HEAD`.
    Head,
    /// `DELETE`.
    Delete,
    /// Bytes as given.
    Raw,
    /// `GET /<bucket>?list-type=2`: a listing, a page at a time.
    List,
    /// An image put from the bytes that follow ([`Upload`]).
    Image,
}

/// One command, as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// What it does.
    pub verb: Verb,
    /// The caller's name for it.
    pub id: String,
    /// The node's store interface.
    pub to: SocketAddr,
    /// The request path, or for `raw` its bytes as typed.
    pub path: String,
    /// A `put`'s size and version.
    pub made: Option<(u32, u32)>,
    /// A `put`'s bytes as given (`body=`), instead of made ones.
    pub body: Option<Vec<u8>>,
    /// A `put` that waits for `safe`, and for how long (`None`: the node's default).
    pub wait: Option<Option<u64>>,
    /// Bytes `x` after a `raw` request.
    pub pad: u32,
    /// Send this many bytes at a time, with `every` ms between.
    pub pace: Option<(u32, u64)>,
    /// Give up after this many ms.
    pub timeout: u64,
    /// A `put`'s `Content-Type`, as sent.
    pub content_type: Option<String>,
    /// A `list`'s query parameters (name, value as bytes), in the order given.
    pub query: Vec<(String, Vec<u8>)>,
    /// A `list` that follows `NextContinuationToken` until the last page.
    pub all_pages: bool,
    /// The continuation token of the page a `list` asks for.
    pub token: Option<String>,
    /// Which page of a `list` this request asks for, from 1.
    pub page: u32,
    /// The `Host` field to send, instead of the address: an app's name for a layer 7 router.
    pub host: Option<String>,
    /// A `get` reports the first this many bytes of the body it read (`body=head`: [`BODY_HEAD`];
    /// `body=<n>`: up to [`MAX_BODY_SHOWN`]).
    pub show_body: Option<usize>,
    /// The name the address gave instead of an IP address (`noticeboard.local`), which the
    /// client resolves through `wasi:sockets/ip-name-lookup`; `to` holds its port until then.
    pub name: Option<String>,
    /// How long a name's address is kept once resolved, in ms (`cache=`; a browser keeps one
    /// for about a minute): 0 resolves it for every request.
    pub cache: u64,
    /// How many times a request is sent again on a fresh connection when the connection ended
    /// before any answer came (`again=`), as a browser does for an idempotent request.
    pub again: u32,
    /// How the request went out: filled in by the glue for the answer line.
    pub via: Option<Via>,
    /// The key the request is signed with, if the device holds one: set by the glue from the
    /// last `owner` or `key` line.
    pub signing: Option<Signing>,
    /// The device's wall clock when the request is made, in ms since the Unix epoch: the
    /// signature's date. Set by the glue.
    pub now: u64,
    /// An `image`'s reference and size.
    pub image: Option<(bramble_apps::ImageRef, u64)>,
    /// A `put` whose `bytes=` are past [`MAX_PUT`]: the SHA-256 its line names (`sha256=`) and
    /// their number. Its bytes are sent as stdin gives them.
    pub stream: Option<([u8; 32], u64)>,
    /// The SHA-256 of a `put`'s made bytes past [`MAX_PUT`], if the glue hashed them already (a
    /// piece at a time, across instants, so that no one call does it all): [`Command::outgoing`]
    /// hashes them itself without it.
    pub made_hash: Option<[u8; 32]>,
    /// Its bytes come as frames (`framed`).
    pub framed: bool,
    /// Framed: say how many bytes were taken, every so many (`taken=`).
    pub taken: Option<u64>,
    /// A signature given on the line, sent as it is: `x-amz-date` and `Authorization`.
    pub given: Option<(String, String)>,
}

/// The key a client device signs its requests with (decision 0052).
#[derive(Clone, PartialEq, Eq)]
pub enum Signing {
    /// The owner key's 32 secret bytes: requests are the owner's.
    Owner([u8; 32]),
    /// An app's key: its id and secret, as a box issues them to a replica.
    Key {
        /// The key's id.
        id: String,
        /// The key's secret.
        secret: String,
    },
}

impl std::fmt::Debug for Signing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Signing::Owner(_) => f.write_str("Signing::Owner(..)"),
            Signing::Key { id, .. } => write!(f, "Signing::Key({id}, ..)"),
        }
    }
}

/// Reads a line that sets the device's key, if it is one: `owner <64 hex digits>` (the owner
/// key's secret: every later request is signed as the owner), `key <id> <secret>` (an app's
/// key), or `unsigned` (later requests carry no signature). `None` for any other line.
pub fn signing_line(line: &str) -> Option<Result<Option<Signing>, String>> {
    let words: Vec<&str> = line.split(' ').filter(|w| !w.is_empty()).collect();
    match words.as_slice() {
        ["owner", hex] => Some(
            unhex32(hex)
                .map(|k| Some(Signing::Owner(k)))
                .ok_or_else(|| "owner: expected 64 lowercase hex digits".to_owned()),
        ),
        ["key", id, secret] => Some(Ok(Some(Signing::Key {
            id: (*id).to_owned(),
            secret: (*secret).to_owned(),
        }))),
        ["unsigned"] => Some(Ok(None)),
        ["owner", ..] | ["key", ..] | ["unsigned", ..] => Some(Err(
            "expected `owner <key>`, `key <id> <secret>` or `unsigned`".to_owned(),
        )),
        _ => None,
    }
}

/// Whether a line asks for framed bytes: the word `framed`.
fn framed(line: &str) -> bool {
    line.split(' ').any(|w| w == "framed")
}

/// The `n` of a `put` or `image` line's `bytes=<n>`: how many bytes follow the line on stdin,
/// whatever else the line gets wrong. `None` for any other line, or an `n` that is not a number.
pub fn follows(line: &str) -> Option<u64> {
    let mut words = line.split(' ').filter(|w| !w.is_empty());
    if !matches!(words.next(), Some("put" | "image")) {
        return None;
    }
    let n = words.find_map(|w| w.strip_prefix("bytes="))?;
    if n.is_empty() || n.len() > 19 || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    n.parse().ok()
}

/// What stdin gave, cut into commands: a line, a `put` line with `bytes=<n>` and the `n`
/// bytes that followed it, or an `image` line and then its bytes a part at a time.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Input {
    /// A line, without its line end.
    Line(String),
    /// A `put` line with `bytes=<n>` (at most [`MAX_PUT`]), and the bytes that followed it.
    Put(String, Vec<u8>),
    /// An `image` line with `bytes=<n>`, `n` at least 1: its bytes follow as [`Input::Part`]s.
    Image(String),
    /// A `put` line with `bytes=<n>` past [`MAX_PUT`] (decision 0072), or framed: its bytes
    /// follow as [`Input::Part`]s.
    Stream(String),
    /// The next part of the image or the streamed `put` whose line came last: [`PART`] bytes,
    /// or fewer for its last part (`true`).
    Part(Vec<u8>, bool),
    /// Framed bytes ended early: the sender stopped. No part follows.
    Cut,
}

/// Cuts stdin into [`Input`]s as its chunks come: lines of at most [`MAX_LINE`] bytes (a longer
/// one is kept to its first `MAX_LINE + 1` bytes, which [`Command::parse`] refuses), and after a
/// `put` line with `bytes=<n>`, the next `n` bytes as they are. An `n` over [`MAX_PUT`] gives
/// the line alone, to be refused, and the `n` bytes after it are skipped, never kept.
///
/// After an `image` line, or a `put` line with `bytes=<n>` past [`MAX_PUT`] or `framed`, it cuts
/// the bytes that follow into parts, and returns after the line and after each part, keeping what
/// came after unread ([`Reader::holds`]) until the next [`Reader::feed`], so that whoever reads it
/// takes one part at a time. Framed, the bytes come as frames: a line with a frame's length, then
/// that many bytes; an empty line (or one that is no length, or more than is left) instead gives
/// [`Input::Cut`] and lines again. [`Reader::discard`] skips the rest of a body whose line was
/// refused or whose request ended first: unread bytes as they come, or frames until the last or a
/// cut.
#[derive(Default)]
pub struct Reader {
    line: Vec<u8>,
    /// A `put` line whose bytes are being taken, and how many are still to come.
    taking: Option<(String, Vec<u8>, usize)>,
    /// The body being taken after its line, a part at a time.
    body: Option<Body>,
    /// Bytes still to skip.
    skip: u64,
    /// Bytes read but not yet cut: what followed a body's line or part.
    held: Vec<u8>,
}

/// A body taken a part at a time: the part being filled, the bytes still to come; framed, what
/// is left of the frame (`None`: its length's line is next, `header` what came of it); and
/// whether it is being skipped.
struct Body {
    part: Vec<u8>,
    left: u64,
    framed: bool,
    frame: Option<u64>,
    header: Vec<u8>,
    skipping: bool,
}

impl Reader {
    /// What `chunk` completes, in order, after what was held: up to and including a body's
    /// line or part, the rest held.
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<Input> {
        let mut buf = std::mem::take(&mut self.held);
        buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        let mut rest = &buf[..];
        while !rest.is_empty() {
            if self.skip > 0 {
                let n = usize::try_from(self.skip).map_or(rest.len(), |s| s.min(rest.len()));
                rest = rest.get(n..).unwrap_or_default();
                self.skip = self.skip.saturating_sub(n as u64);
                continue;
            }
            if let Some((_, body, left)) = self.taking.as_mut() {
                let n = (*left).min(rest.len());
                let (taken, after) = rest.split_at(n);
                body.extend_from_slice(taken);
                *left -= n;
                rest = after;
                if *left == 0
                    && let Some((line, body, _)) = self.taking.take()
                {
                    out.push(Input::Put(line, body));
                }
                continue;
            }
            if let Some(body) = self.body.as_mut() {
                if body.framed && body.frame.is_none() {
                    let Some(end) = rest.iter().position(|b| *b == b'\n') else {
                        let room = 32usize.saturating_sub(body.header.len()).min(rest.len());
                        body.header
                            .extend_from_slice(rest.get(..room).unwrap_or_default());
                        rest = &[];
                        continue;
                    };
                    let room = 32usize.saturating_sub(body.header.len()).min(end);
                    body.header
                        .extend_from_slice(rest.get(..room).unwrap_or_default());
                    rest = rest.get(end + 1..).unwrap_or_default();
                    let header = std::mem::take(&mut body.header);
                    let text = std::str::from_utf8(&header).unwrap_or("");
                    let length = text
                        .trim_end_matches('\r')
                        .parse::<u64>()
                        .ok()
                        .filter(|k| (1..=MAX_FRAME).contains(k) && *k <= body.left);
                    match length {
                        Some(k) => body.frame = Some(k),
                        None => {
                            // The sender stopped.
                            let skipping = body.skipping;
                            self.body = None;
                            if !skipping {
                                out.push(Input::Cut);
                                break;
                            }
                        }
                    }
                    continue;
                }
                let room = (PART as usize).saturating_sub(body.part.len());
                let mut n = usize::try_from(body.left)
                    .map_or(room, |l| l.min(room))
                    .min(rest.len());
                if let Some(frame) = body.frame {
                    n = usize::try_from(frame).map_or(n, |f| f.min(n));
                }
                let (taken, after) = rest.split_at(n);
                if !body.skipping {
                    body.part.extend_from_slice(taken);
                }
                body.left = body.left.saturating_sub(n as u64);
                if let Some(frame) = body.frame.as_mut() {
                    *frame = frame.saturating_sub(n as u64);
                    if *frame == 0 {
                        body.frame = None;
                    }
                }
                rest = after;
                let last = body.left == 0;
                let full = body.part.len() >= PART as usize;
                if last || full {
                    let part = std::mem::take(&mut body.part);
                    let skipping = body.skipping;
                    if last {
                        self.body = None;
                    }
                    if !skipping {
                        out.push(Input::Part(part, last));
                        break;
                    }
                }
                continue;
            }
            let (part, after) = match rest.iter().position(|b| *b == b'\n') {
                Some(end) => (rest.get(..end).unwrap_or_default(), rest.get(end + 1..)),
                None => (rest, None),
            };
            let room = (MAX_LINE + 1).saturating_sub(self.line.len());
            self.line
                .extend_from_slice(part.get(..room.min(part.len())).unwrap_or_default());
            let Some(after) = after else {
                rest = &[];
                break;
            };
            rest = after;
            if self.line.last() == Some(&b'\r') {
                self.line.pop();
            }
            let text = String::from_utf8_lossy(&self.line).into_owned();
            self.line.clear();
            let image = text.split(' ').find(|w| !w.is_empty()) == Some("image");
            let framed = framed(&text);
            let body = |left| Body {
                part: Vec::new(),
                left,
                framed,
                frame: None,
                header: Vec::new(),
                skipping: false,
            };
            match follows(&text) {
                Some(n) if image && n > 0 => {
                    self.body = Some(body(n));
                    out.push(Input::Image(text));
                    break;
                }
                Some(n) if image => {
                    self.skip = n;
                    out.push(Input::Line(text));
                }
                Some(0) => out.push(Input::Put(text, Vec::new())),
                Some(n) if n <= u64::from(MAX_PUT) && !framed => {
                    let n = usize::try_from(n).unwrap_or(0);
                    self.taking = Some((text, Vec::with_capacity(n), n));
                }
                Some(n) => {
                    self.body = Some(body(n));
                    out.push(Input::Stream(text));
                    break;
                }
                None => out.push(Input::Line(text)),
            }
        }
        self.held = rest.to_vec();
        out
    }

    /// Whether it holds bytes read but not yet cut: the next [`Reader::feed`], even of nothing,
    /// goes on with them.
    pub fn holds(&self) -> bool {
        !self.held.is_empty()
    }

    /// Skips the rest of the body being taken, unkept: its line was refused, or its request
    /// ended before it. Unframed, the bytes still to come; framed, the frames until the last or
    /// a cut.
    pub fn discard(&mut self) {
        match self.body.take() {
            Some(mut body) if body.framed => {
                body.skipping = true;
                body.part = Vec::new();
                self.body = Some(body);
            }
            Some(body) => self.skip = body.left,
            None => {}
        }
    }
}

fn unhex32(text: &str) -> Option<[u8; 32]> {
    let digits = text.as_bytes();
    if digits.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (byte, pair) in out.iter_mut().zip(digits.chunks(2)) {
        let d = |c: u8| match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            _ => None,
        };
        *byte = d(*pair.first()?)? << 4 | d(*pair.get(1)?)?;
    }
    Some(out)
}

/// How a request to a name went out: what the answer line reports besides the answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Via {
    /// The address the name resolved to, if it did.
    pub address: Option<SocketAddr>,
    /// How long resolving it took, in µs (0 from the cache).
    pub resolve_us: u64,
    /// The address came from the cache.
    pub cached: bool,
    /// How many times the request was sent, from 1.
    pub tries: u32,
}

impl Command {
    /// Reads one line (without its newline). `Ok(None)` for an empty line.
    pub fn parse(line: &str) -> Result<Option<Command>, String> {
        if line.len() > MAX_LINE {
            return Err(format!("longer than {MAX_LINE} bytes"));
        }
        let words: Vec<&str> = line
            .split(' ')
            .filter(|w| !w.is_empty() && *w != "framed")
            .collect();
        let Some((&verb, rest)) = words.split_first() else {
            return Ok(None);
        };
        let is_framed = framed(line);
        let verb = match verb {
            "put" => Verb::Put,
            "get" => Verb::Get,
            "head" => Verb::Head,
            "delete" => Verb::Delete,
            "raw" => Verb::Raw,
            "list" => Verb::List,
            "image" => Verb::Image,
            other => {
                return Err(format!(
                    "{other}: not a command; put, get, head, delete, list, raw, image"
                ));
            }
        };
        let (positional, options): (Vec<&str>, Vec<&str>) =
            // A path may hold `=` in its query (`/apps?list-type=2`): an option never starts with `/`.
            rest.iter().partition(|w| !w.contains('=') || w.starts_with('/'));
        let given = verb == Verb::Put
            && options
                .iter()
                .any(|o| o.starts_with("body=") || o.starts_with("bytes="));
        let wanted = if verb == Verb::Put && !given { 5 } else { 3 };
        if positional.len() != wanted {
            return Err(format!("{}: {}", word(verb), usage(verb)));
        }
        let (to, name) = target(positional[1])?;
        let number = |text: &str| {
            text.parse::<u64>()
                .map_err(|_| format!("{text}: not a number"))
        };
        let made = if verb == Verb::Put && !given {
            let size = u32::try_from(number(positional[3])?)
                .map_err(|_| format!("put: at most {} bytes", u32::MAX))?;
            let version =
                u32::try_from(number(positional[4])?).map_err(|_| "version: too large")?;
            Some((size, version))
        } else {
            None
        };
        let image = if verb == Verb::Image {
            let name = bramble_apps::ImageRef::parse(positional[2])
                .ok_or_else(|| format!("{}: not sha256:<64 lower-case hex>", positional[2]))?;
            let size = follows(line)
                .filter(|n| *n > 0)
                .ok_or("image: bytes=<n>, at least 1")?;
            if name_given(positional[1]) {
                return Err("image: an ip:port, not a name".to_owned());
            }
            Some((name, size))
        } else {
            None
        };
        let path = match &image {
            Some((name, _)) => format!("/{}", String::from_utf8_lossy(&name.key())),
            None => positional[2].to_owned(),
        };
        if verb != Verb::Raw && !path.starts_with('/') {
            return Err(format!("{}: a path starts with /", positional[2]));
        }
        if verb == Verb::List && positional[2].contains('?') {
            return Err("list: the query is made from the options".to_owned());
        }
        if verb == Verb::Raw {
            unescape(positional[2])?;
        }
        let mut command = Command {
            verb,
            id: positional[0].to_owned(),
            to,
            path,
            made,
            body: None,
            wait: None,
            pad: 0,
            pace: None,
            timeout: TIMEOUT_MS,
            content_type: None,
            query: Vec::new(),
            all_pages: false,
            token: None,
            page: 1,
            host: None,
            show_body: None,
            name,
            cache: 0,
            again: 0,
            via: None,
            signing: None,
            now: 0,
            image,
            stream: None,
            made_hash: None,
            framed: false,
            taken: None,
            given: None,
        };
        if is_framed {
            let given = (verb == Verb::Put && follows(line).is_some()) || verb == Verb::Image;
            if !given {
                return Err("framed: for a put of bytes= or an image".to_owned());
            }
            command.framed = true;
        }
        let (mut date, mut auth) = (None, None);
        let (mut chunk, mut every) = (None, None);
        let mut declared = None;
        for option in options {
            let (key, value) = option.split_once('=').unwrap_or((option, ""));
            match key {
                "wait" if value == "safe" && verb == Verb::Put => {
                    command.wait = Some(command.wait.flatten());
                }
                "wait-ms" if verb == Verb::Put => {
                    command.wait = Some(Some(number(value)?));
                }
                "pad" if verb == Verb::Raw => {
                    command.pad = u32::try_from(number(value)?)
                        .ok()
                        .filter(|n| *n <= MAX_PUT)
                        .ok_or("pad: too large")?;
                }
                "cache" if command.name.is_some() => command.cache = number(value)?,
                "again" => {
                    command.again = u32::try_from(number(value)?)
                        .ok()
                        .filter(|n| *n <= 8)
                        .ok_or("again: at most 8")?;
                }
                "chunk" => chunk = Some(number(value)?),
                "every" => every = Some(number(value)?),
                "timeout" => command.timeout = number(value)?,
                "host" if verb != Verb::Raw => {
                    let ok = !value.is_empty()
                        && value.bytes().all(|b| {
                            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b':' | b'_')
                        });
                    if !ok {
                        return Err(format!("{option}: a host name"));
                    }
                    command.host = Some(value.to_owned());
                }
                "type" if verb == Verb::Put => {
                    let bytes = unescape(value)?;
                    let text = String::from_utf8(bytes).map_err(|_| "type: not text")?;
                    command.content_type = Some(text);
                }
                "body" if verb == Verb::Put => {
                    if command.body.is_some() {
                        return Err("put: body= or bytes=, not both".to_owned());
                    }
                    let bytes = unescape(value)?;
                    if bytes.len() > MAX_PUT as usize {
                        return Err(format!("put: at most {MAX_PUT} bytes"));
                    }
                    command.body = Some(bytes);
                }
                "bytes" if verb == Verb::Put => {
                    if command.body.is_some() {
                        return Err("put: body= or bytes=, not both".to_owned());
                    }
                    let n = follows(line).ok_or("put: bytes=<n>, a number")?;
                    if n > u64::from(MAX_PUT) || is_framed {
                        // Sent as stdin gives them: the hash comes from the line.
                        command.stream = Some(([0; 32], n));
                    } else {
                        // The glue puts the bytes that follow in place of these.
                        command.body = Some(Vec::new());
                    }
                }
                "body" if verb == Verb::Get => {
                    let n = if value == "head" {
                        BODY_HEAD
                    } else {
                        usize::try_from(number(value)?)
                            .ok()
                            .filter(|n| *n <= MAX_BODY_SHOWN)
                            .ok_or("body: head, or a number of bytes up to 65536")?
                    };
                    command.show_body = Some(n);
                }
                "sha256" if verb == Verb::Put => {
                    declared = Some(unhex32(value).ok_or("sha256: 64 lower-case hex digits")?);
                }
                // Read by the Reader, checked above.
                "bytes" if verb == Verb::Image => {}
                "taken" if is_framed => {
                    command.taken = Some(number(value)?.max(1));
                }
                "date" if verb != Verb::Raw && verb != Verb::List => {
                    if !(value.len() == 16 && value.bytes().all(|b| b.is_ascii_alphanumeric())) {
                        return Err("date: an x-amz-date, 20260101T000000Z".to_owned());
                    }
                    date = Some(value.to_owned());
                }
                "auth" if verb != Verb::Raw && verb != Verb::List => {
                    let bytes = unescape(value)?;
                    let text = String::from_utf8(bytes)
                        .ok()
                        .filter(|t| !t.is_empty() && t.bytes().all(|b| (0x20..0x7f).contains(&b)))
                        .ok_or("auth: an Authorization field, printable")?;
                    auth = Some(text);
                }
                "pages" if verb == Verb::List && value == "all" => command.all_pages = true,
                "prefix" | "delimiter" | "max-keys" | "start-after" if verb == Verb::List => {
                    command.query.push((key.to_owned(), unescape(value)?));
                }
                _ => return Err(format!("{option}: not an option of {}", word(verb))),
            }
        }
        command.given = match (date, auth) {
            (None, None) => None,
            (Some(_), Some(_)) if verb == Verb::Put && !command.framed => {
                return Err("put: date= and auth= are for a framed put".to_owned());
            }
            (Some(date), Some(auth)) => Some((date, auth)),
            _ => return Err("date= and auth= go together".to_owned()),
        };
        match (&mut command.stream, declared) {
            (Some((hash, _)), Some(given)) => *hash = given,
            (Some(_), None) => {
                return Err(format!(
                    "put: bytes= past {MAX_PUT}, or framed, names its sha256="
                ));
            }
            (None, Some(_)) => {
                return Err(format!(
                    "put: sha256= is for bytes= past {MAX_PUT}, or framed"
                ));
            }
            (None, None) => {}
        }
        command.pace = match (chunk, every) {
            (None, None) => None,
            (Some(c), Some(e)) if c > 0 => Some((u32::try_from(c).unwrap_or(u32::MAX), e)),
            _ => return Err("chunk=<bytes> and every=<ms> go together".to_owned()),
        };
        Ok(Some(command))
    }

    /// The request's method, as its answer line names it.
    pub fn method(&self) -> &'static str {
        match self.verb {
            Verb::Put => "PUT",
            Verb::Get => "GET",
            Verb::Head => "HEAD",
            Verb::Delete => "DELETE",
            Verb::Raw => "RAW",
            Verb::List => "GET",
            Verb::Image => "IMAGE",
        }
    }

    /// The request target: the path, and for a `list` its query: `list-type=2`,
    /// `encoding-type=url` (so that the keys it reports are as the node encoded them), the
    /// options given, and the continuation token.
    pub fn target(&self) -> String {
        if self.verb != Verb::List {
            return self.path.clone();
        }
        let mut target = format!("{}?list-type=2&encoding-type=url", self.path);
        for (name, value) in &self.query {
            target.push_str(&format!("&{name}={}", percent(value)));
        }
        if let Some(token) = &self.token {
            target.push_str(&format!(
                "&continuation-token={}",
                percent(token.as_bytes())
            ));
        }
        target
    }

    /// The request's bytes, and the SHA-256 of a `put`'s body. For a `put` whose body is sent
    /// as it is made or read, see [`Command::outgoing`]; this one makes its body whole.
    pub fn request(&self) -> (Vec<u8>, Option<[u8; 32]>) {
        if self.verb == Verb::Raw {
            let mut bytes = unescape(&self.path).unwrap_or_default();
            bytes.resize(bytes.len() + self.pad as usize, b'x');
            return (bytes, None);
        }
        let body = match (&self.body, self.made) {
            (Some(given), _) => given.clone(),
            (None, Some((size, version))) => {
                let key = object_key(&self.path);
                made(&key, version, size)
            }
            (None, None) => Vec::new(),
        };
        let hash = sha256(&body);
        let mut bytes = self.head(body.len() as u64, &hash, false).into_bytes();
        bytes.extend_from_slice(&body);
        (bytes, (self.verb == Verb::Put).then_some(hash))
    }

    /// The request's first bytes, the SHA-256 of a `put`'s body, and what is sent after them: for
    /// a `put` of made bytes past [`MAX_PUT`], its head and then its bytes as they are made; for
    /// a `put` of `bytes=` past it, its head and then what stdin gives; else [`Command::request`].
    pub fn outgoing(&self) -> (Vec<u8>, Option<[u8; 32]>, Rest) {
        if self.verb == Verb::Put && self.body.is_none() {
            if let Some((hash, size)) = self.stream {
                let head = self.head(size, &hash, true).into_bytes();
                return (head, Some(hash), Rest::Stdin(size));
            }
            if let Some((size, version)) = self.made.filter(|(size, _)| *size > MAX_PUT) {
                let key = object_key(&self.path);
                let hash = self
                    .made_hash
                    .unwrap_or_else(|| made_hash(&key, version, size));
                let head = self.head(u64::from(size), &hash, true).into_bytes();
                return (head, Some(hash), Rest::Made(Made::new(&key, version, size)));
            }
        }
        let (bytes, hash) = self.request();
        (bytes, hash, Rest::Nothing)
    }

    /// The request's head for a body of `length` bytes whose SHA-256 is `body_hash`, signed if
    /// the device holds a key; `stated`: it names the hash even unsigned (`x-amz-content-sha256`,
    /// which a node asks of a body past a chunk).
    fn head(&self, length: u64, body_hash: &[u8; 32], stated: bool) -> String {
        let host = self.host.clone().unwrap_or_else(|| match &self.name {
            // A browser leaves out port 80.
            Some(name) if self.to.port() == 80 => name.clone(),
            Some(name) => format!("{name}:{}", self.to.port()),
            None => self.to.to_string(),
        });
        let mut head = format!(
            "{} {} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n",
            self.method(),
            self.target(),
        );
        if let Some(kind) = &self.content_type {
            head.push_str(&format!("Content-Type: {kind}\r\n"));
        }
        if self.verb == Verb::Put {
            head.push_str(&format!("Content-Length: {length}\r\n"));
        }
        if let Some(wait) = self.wait {
            head.push_str("x-bramble-wait: safe\r\n");
            if let Some(ms) = wait {
                head.push_str(&format!("x-bramble-wait-ms: {ms}\r\n"));
            }
        }
        let (method, target) = (self.method(), self.target());
        if let Some((date, auth)) = &self.given {
            // Given on the line, made by a tool that holds the key: sent as it is.
            head.push_str(&format!(
                "x-amz-date: {date}\r\nx-amz-content-sha256: {}\r\nauthorization: {auth}\r\n\r\n",
                hex(body_hash)
            ));
            return head;
        }
        let now = self.now;
        let signature = match &self.signing {
            None => None,
            Some(Signing::Owner(secret)) => {
                let owner = bramble_keys::OwnerSecret::from_bytes(secret);
                bramble_sigv4::sign_hash_as_owner(&owner, method, &target, &host, body_hash, now)
                    .ok()
            }
            Some(Signing::Key { id, secret }) => bramble_sigv4::sign_hash_with_key(
                id, secret, method, &target, &host, body_hash, now,
            )
            .ok(),
        };
        match &signature {
            Some(s) => {
                for (name, value) in s.fields() {
                    head.push_str(&format!("{name}: {value}\r\n"));
                }
            }
            None if stated => {
                head.push_str(&format!("x-amz-content-sha256: {}\r\n", hex(body_hash)));
            }
            None => {}
        }
        head.push_str("\r\n");
        head
    }
}

/// What a request sends after the bytes [`Command::outgoing`] gives first.
#[derive(Debug)]
#[non_exhaustive]
pub enum Rest {
    /// Nothing: those bytes were the whole request.
    Nothing,
    /// The made bytes of a `put` past [`MAX_PUT`], made as they are sent.
    Made(Made),
    /// This many bytes of a `put`, as stdin gives them ([`Input::Part`]s).
    Stdin(u64),
}

impl Rest {
    /// How many bytes it sends.
    pub fn len(&self) -> u64 {
        match self {
            Rest::Nothing => 0,
            Rest::Made(m) => m.left(),
            Rest::Stdin(n) => *n,
        }
    }

    /// Whether it sends nothing.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Where a command goes: an `ip:port`, or a host name and a port (`noticeboard.local:80`), the
/// name lower-cased, with `to` holding the port until the name is resolved.
fn target(text: &str) -> Result<(SocketAddr, Option<String>), String> {
    if let Ok(to) = text.parse::<SocketAddr>() {
        return Ok((to, None));
    }
    let bad = || format!("{text}: not an ip:port or a name:port");
    let (name, port) = text.rsplit_once(':').ok_or_else(bad)?;
    let port: u16 = port.parse().ok().filter(|p| *p > 0).ok_or_else(bad)?;
    let ok = !name.is_empty()
        && name.len() <= 253
        && name.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        });
    if !ok {
        return Err(bad());
    }
    Ok((
        SocketAddr::from(([0, 0, 0, 0], port)),
        Some(name.to_ascii_lowercase()),
    ))
}

fn word(verb: Verb) -> &'static str {
    match verb {
        Verb::Put => "put",
        Verb::Get => "get",
        Verb::Head => "head",
        Verb::Delete => "delete",
        Verb::Raw => "raw",
        Verb::List => "list",
        Verb::Image => "image",
    }
}

/// Whether an address is a name, not an `ip:port`.
fn name_given(text: &str) -> bool {
    text.parse::<SocketAddr>().is_err()
}

fn usage(verb: Verb) -> &'static str {
    match verb {
        Verb::Put => "`put <id> <ip:port> <path> <size> <version> [wait=safe] [wait-ms=<n>]`",
        Verb::Raw => "`raw <id> <ip:port> <bytes> [pad=<n>]`",
        Verb::List => {
            "`list <id> <ip:port> /<bucket> [prefix=] [delimiter=] [max-keys=] [start-after=] [pages=all]`"
        }
        Verb::Image => {
            "`image <id> <ip:port> sha256:<hex> bytes=<n> [framed] [taken=<n>] [date=<x-amz-date> auth=<Authorization>]`"
        }
        _ => "`<verb> <id> <ip:port> <path>`",
    }
}

/// The object key a path names in the node's store: the path without its `/`,
/// percent-decoded, and without a query.
pub fn object_key(path: &str) -> Vec<u8> {
    let path = path.split('?').next().unwrap_or_default();
    let path = path.strip_prefix('/').unwrap_or(path);
    let mut out = Vec::with_capacity(path.len());
    let bytes = path.as_bytes();
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b, hex) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            _ => {
                out.push(b);
                i += 1;
            }
        }
    }
    out
}

/// The bytes `object-make` makes, as the node and `bramble-sim` make them: a SHA-256 stream
/// whose first block hashes the key, the version (`u32`) and the size (`u64`), big-endian.
pub fn made(key: &[u8], version: u32, size: u32) -> Vec<u8> {
    Made::new(key, version, size).next(size as usize)
}

/// The SHA-256 of [`made`]'s bytes, made a piece at a time and never held whole.
pub fn made_hash(key: &[u8], version: u32, size: u32) -> [u8; 32] {
    let mut bytes = Made::new(key, version, size);
    let mut hash = Sha256::new();
    while !bytes.is_empty() {
        hash.update(bytes.next(PIECE));
    }
    hash.finalize().into()
}

/// [`made`]'s bytes, a piece at a time.
#[derive(Clone, Debug)]
pub struct Made {
    block: [u8; 32],
    /// How much of `block` was handed out.
    at: usize,
    left: u64,
}

impl Made {
    /// The bytes `object-make` makes for this key, version and size, none made yet.
    pub fn new(key: &[u8], version: u32, size: u32) -> Made {
        let size_bytes = u64::from(size).to_be_bytes();
        Made {
            block: sha256(&[key, &version.to_be_bytes(), &size_bytes].concat()),
            at: 0,
            left: u64::from(size),
        }
    }

    /// The next bytes, at most `most`; none at the end.
    pub fn next(&mut self, most: usize) -> Vec<u8> {
        let n = usize::try_from(self.left).map_or(most, |left| left.min(most));
        let mut out = Vec::with_capacity(n);
        while out.len() < n {
            if self.at == self.block.len() {
                self.block = sha256(&self.block);
                self.at = 0;
            }
            let take = (self.block.len() - self.at).min(n - out.len());
            out.extend_from_slice(self.block.get(self.at..self.at + take).unwrap_or_default());
            self.at += take;
        }
        self.left -= n as u64;
        out
    }

    /// How many bytes are still to come.
    pub fn left(&self) -> u64 {
        self.left
    }

    /// Whether every byte was handed out.
    pub fn is_empty(&self) -> bool {
        self.left == 0
    }
}

/// `bytes` percent-encoded for a query: every byte but `A-Z a-z 0-9 - . _ ~` as `%XX`.
pub fn percent(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// What a page of a listing (S3's `ListBucketResult`, asked with `encoding-type=url`) says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    /// The objects' keys, as given (percent-encoded), in order.
    pub keys: Vec<String>,
    /// The common prefixes, as given, in order.
    pub common: Vec<String>,
    /// `IsTruncated`.
    pub truncated: bool,
    /// `NextContinuationToken`.
    pub next: Option<String>,
}

/// Reads a page of a listing from its XML body; `None` if it is not one.
pub fn read_page(body: &[u8]) -> Option<Page> {
    let text = std::str::from_utf8(body).ok()?;
    if !text.contains("<ListBucketResult") {
        return None;
    }
    let element = |within: &str, name: &str| -> Vec<String> {
        let (open, close) = (format!("<{name}>"), format!("</{name}>"));
        let mut out = Vec::new();
        let mut rest = within;
        while let Some((_, after)) = rest.split_once(open.as_str()) {
            let Some((value, tail)) = after.split_once(close.as_str()) else {
                break;
            };
            out.push(value.to_owned());
            rest = tail;
        }
        out
    };
    let mut page = Page::default();
    for contents in element(text, "Contents") {
        page.keys.extend(element(&contents, "Key"));
    }
    for common in element(text, "CommonPrefixes") {
        page.common.extend(element(&common, "Prefix"));
    }
    page.truncated = element(text, "IsTruncated")
        .first()
        .is_some_and(|t| t == "true");
    page.next = element(text, "NextContinuationToken").into_iter().next();
    Some(page)
}

/// SHA-256.
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// Lower-case hex.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Bytes from the node's byte text: `%XX` is a byte, anything else is itself. Fails for a `%`
/// not followed by two hex digits.
pub fn unescape(text: &str) -> Result<Vec<u8>, String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'%' {
            let hex = bytes
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .ok_or_else(|| format!("{text}: a % without two hex digits"))?;
            out.push(hex);
            i += 3;
        } else {
            out.push(b);
            i += 1;
        }
    }
    Ok(out)
}

/// An answer, read whole: its body held, or for a found `GET` hashed and counted as it came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    /// The status code.
    pub status: u16,
    /// Header fields, names in lower case; a repeated field keeps its last value.
    pub fields: BTreeMap<String, String>,
    /// The body, or as much of it as was kept ([`Receiver::new`]).
    pub body: Vec<u8>,
    /// The body's length.
    pub size: u64,
    /// The body's SHA-256.
    pub hash: [u8; 32],
}

/// An answer with its whole body, for the tests.
#[cfg(test)]
pub(crate) fn whole(status: u16, fields: BTreeMap<String, String>, body: Vec<u8>) -> Response {
    Response {
        status,
        fields,
        size: body.len() as u64,
        hash: sha256(&body),
        body,
    }
}

/// What [`read_response`] or a [`Receiver`] found in the bytes so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Read {
    /// More bytes are needed.
    Partial,
    /// A whole answer.
    Done(Response),
    /// Not an HTTP/1.1 answer; the text says why.
    Malformed(String),
}

/// Reads one final answer from `buf`, skipping interim (1xx) answers. `head_only`: it answers a
/// `HEAD`, so it has no body whatever its `Content-Length`. `eof`: no more bytes will come, so
/// an answer without `Content-Length` ends here.
pub fn read_response(buf: &[u8], head_only: bool, eof: bool) -> Read {
    Receiver::new(head_only, usize::MAX).feed(buf, eof)
}

/// Reads one final answer as its bytes come, holding its head and as much of its body as it
/// keeps, and hashing and counting the whole body.
pub struct Receiver {
    head_only: bool,
    /// How much of a `200` answer's body is kept; every other answer's is kept whole.
    keep: usize,
    /// Bytes before the final answer's head is read.
    buf: Vec<u8>,
    /// The final answer's status, fields and `Content-Length`, once read.
    head: Option<(u16, BTreeMap<String, String>, Option<u64>)>,
    body: Vec<u8>,
    size: u64,
    hash: Sha256,
}

impl Receiver {
    /// A reader of the answer to a `HEAD` (`head_only`) or another request, which keeps the
    /// first `keep` bytes of a `200` answer's body.
    pub fn new(head_only: bool, keep: usize) -> Receiver {
        Receiver {
            head_only,
            keep,
            buf: Vec::new(),
            head: None,
            body: Vec::new(),
            size: 0,
            hash: Sha256::new(),
        }
    }

    /// What the answer is, with `chunk` the next bytes; `eof`: no more will come.
    pub fn feed(&mut self, chunk: &[u8], eof: bool) -> Read {
        let mut chunk = chunk;
        if self.head.is_none() {
            self.buf.extend_from_slice(chunk);
            chunk = &[];
            loop {
                let mut fields = [httparse::EMPTY_HEADER; 64];
                let mut parsed = httparse::Response::new(&mut fields);
                let len = match parsed.parse(&self.buf) {
                    Ok(httparse::Status::Complete(len)) => len,
                    Ok(httparse::Status::Partial) => return Read::Partial,
                    Err(e) => return Read::Malformed(format!("{e}")),
                };
                let status = parsed.code.unwrap_or(0);
                let fields: BTreeMap<String, String> = parsed
                    .headers
                    .iter()
                    .map(|h| {
                        let value = String::from_utf8_lossy(h.value).into_owned();
                        (h.name.to_ascii_lowercase(), value)
                    })
                    .collect();
                self.buf.drain(..len);
                if (100..200).contains(&status) {
                    continue;
                }
                let no_body = self.head_only || status == 204 || status == 304;
                let length = match fields.get("content-length") {
                    _ if no_body => Some(0),
                    Some(l) => match l.trim().parse::<u64>() {
                        Ok(n) => Some(n),
                        Err(_) => {
                            return Read::Malformed(
                                "a Content-Length that is no number".to_owned(),
                            );
                        }
                    },
                    None => None,
                };
                self.head = Some((status, fields, length));
                break;
            }
        }
        let rest = std::mem::take(&mut self.buf);
        for piece in [&rest[..], chunk] {
            self.take(piece);
        }
        let Some((status, fields, length)) = &self.head else {
            return Read::Partial;
        };
        match length {
            Some(n) if self.size < *n => return Read::Partial,
            None if !eof => return Read::Partial,
            _ => {}
        }
        Read::Done(Response {
            status: *status,
            fields: fields.clone(),
            body: std::mem::take(&mut self.body),
            size: self.size,
            hash: std::mem::replace(&mut self.hash, Sha256::new())
                .finalize()
                .into(),
        })
    }

    /// Takes body bytes, up to the length the head gave.
    fn take(&mut self, bytes: &[u8]) {
        let Some((status, _, length)) = &self.head else {
            return;
        };
        let room = length.map_or(u64::MAX, |n| n.saturating_sub(self.size));
        let bytes = bytes
            .get(..usize::try_from(room).map_or(bytes.len(), |r| r.min(bytes.len())))
            .unwrap_or_default();
        let keep = if *status == 200 {
            self.keep
        } else {
            usize::MAX
        };
        let kept = keep.saturating_sub(self.body.len()).min(bytes.len());
        self.body
            .extend_from_slice(bytes.get(..kept).unwrap_or_default());
        self.hash.update(bytes);
        self.size += bytes.len() as u64;
    }

    /// Whether the final answer's head was read: an end before its body's end cuts it short.
    pub fn headed(&self) -> bool {
        self.head.is_some()
    }

    /// How many bytes it holds: what [`MAX_RESPONSE`] bounds.
    pub fn held(&self) -> usize {
        self.buf.len() + self.body.len()
    }
}

/// The answer line for `command`: what came back, or why nothing did.
pub fn answer_line(
    command: &Command,
    outcome: &Result<Response, String>,
    sent: Option<[u8; 32]>,
    request_bytes: usize,
    response_bytes: usize,
    elapsed_us: u64,
) -> String {
    let path = if command.verb == Verb::Raw {
        "-".to_owned()
    } else {
        command.path.clone()
    };
    let mut fields: Vec<(&str, String)> = vec![
        ("id", command.id.clone()),
        ("method", command.method().to_owned()),
        ("path", path),
    ];
    match outcome {
        Err(reason) => fields.push(("failed", reason.clone())),
        Ok(r) => {
            fields.push(("status", r.status.to_string()));
            let field = |name: &str| r.fields.get(name).map(|v| v.trim().to_owned());
            if let Some(ack) = field("x-bramble-ack") {
                fields.push(("ack", ack));
            }
            if let Some(short) = field("x-bramble-short") {
                fields.push(("short", short));
            }
            let etag = field("etag").map(|e| e.trim_matches('"').to_owned());
            if let Some(etag) = &etag {
                fields.push(("etag", etag.clone()));
            }
            if r.status >= 400
                && let Some(code) = s3_code(&r.body)
            {
                fields.push(("code", code));
            }
            if let Some(h) = field("x-bramble-unavailable") {
                fields.push(("unavailable", h));
            }
            if let Some(i) = field("x-instance") {
                fields.push(("instance", i));
            }
            if let Some(v) = field("x-version") {
                fields.push(("version", v));
            }
            if let Some(r) = field("x-bramble-replica") {
                fields.push(("replica", r));
            }
            if matches!(command.verb, Verb::Get | Verb::Head)
                && r.status == 200
                && let Some(kind) = field("content-type")
            {
                fields.push(("type", kind));
            }
            if command.verb == Verb::List
                && r.status == 200
                && let Some(page) = read_page(&r.body)
            {
                fields.push(("page", command.page.to_string()));
                fields.push(("entries", (page.keys.len() + page.common.len()).to_string()));
                fields.push((
                    "truncated",
                    if page.truncated { "yes" } else { "no" }.into(),
                ));
                if let Some(next) = page.next {
                    fields.push(("next", next));
                }
                fields.extend(page.keys.into_iter().map(|k| ("key", k)));
                fields.extend(page.common.into_iter().map(|c| ("common", c)));
            }
            let known = match command.verb {
                Verb::Put => sent.map(|h| {
                    let size = match (command.made, command.stream) {
                        (Some((size, _)), _) => u64::from(size),
                        (None, Some((_, size))) => size,
                        (None, None) => 0,
                    };
                    (hex(&h), size)
                }),
                Verb::Get if r.status == 200 => Some((hex(&r.hash), r.size)),
                _ => None,
            };
            if let Some((hash, size)) = known {
                fields.push(("hash", hash.clone()));
                fields.push(("size", size.to_string()));
                if let Some(etag) = &etag {
                    let same = if *etag == hash { "yes" } else { "no" };
                    fields.push(("verified", same.to_owned()));
                }
            } else if command.verb == Verb::Head
                && let Some(l) = field("content-length")
            {
                fields.push(("size", l));
            }
            if field("connection").is_some_and(|c| c.eq_ignore_ascii_case("close")) {
                fields.push(("close", "yes".to_owned()));
            }
        }
    }
    if let Some(via) = &command.via {
        if let Some(a) = via.address {
            fields.push(("address", a.to_string()));
        }
        if command.name.is_some() {
            fields.push(("resolve-us", via.resolve_us.to_string()));
            fields.push(("cached", if via.cached { "yes" } else { "no" }.to_owned()));
        }
        fields.push(("tries", via.tries.to_string()));
    }
    fields.push(("request-bytes", request_bytes.to_string()));
    fields.push(("response-bytes", response_bytes.to_string()));
    fields.push(("elapsed-us", elapsed_us.to_string()));
    let mut line = event_line("response", &fields);
    // The body last, byte for byte in the line's escapes, and whether it was cut.
    if let (Some(n), Ok(r)) = (command.show_body, outcome)
        && command.verb == Verb::Get
    {
        line.pop();
        if r.size > n as u64 {
            line.push_str(" body-cut=yes");
        }
        line.push_str(" body=");
        for &b in r.body.get(..n).unwrap_or(&r.body) {
            if b.is_ascii_graphic() && b != b'\\' {
                line.push(char::from(b));
            } else {
                line.push_str(&format!("\\x{b:02x}"));
            }
        }
        line.push('\n');
    }
    line
}

/// The `<Code>` of an S3 error body.
pub(crate) fn s3_code(body: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(body).ok()?;
    let (_, rest) = text.split_once("<Code>")?;
    let (code, _) = rest.split_once("</Code>")?;
    Some(code.to_owned())
}

/// One event as a line: `<kind> <key>=<value> ...` and a newline. Every byte of a value outside
/// printable ASCII, and every backslash, is written `\xNN`, as the node writes its lines.
pub fn event_line(kind: &str, fields: &[(&str, String)]) -> String {
    let mut line = String::from(kind);
    for (key, value) in fields {
        line.push(' ');
        line.push_str(key);
        line.push('=');
        for b in value.bytes() {
            if b.is_ascii_graphic() && b != b'\\' {
                line.push(char::from(b));
            } else {
                line.push_str(&format!("\\x{b:02x}"));
            }
        }
    }
    line.push('\n');
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_name_is_resolved_and_sent_as_the_host() {
        let get = Command::parse("get v1 Noticeboard.local:80 / cache=60000 again=2")
            .unwrap()
            .unwrap();
        assert_eq!(get.name.as_deref(), Some("noticeboard.local"));
        assert_eq!(get.to.port(), 80);
        assert_eq!((get.cache, get.again), (60_000, 2));
        let (bytes, _) = get.request();
        assert!(
            String::from_utf8_lossy(&bytes)
                .starts_with("GET / HTTP/1.1\r\nHost: noticeboard.local\r\n")
        );
        let other = Command::parse("get v2 site.local:8080 /").unwrap().unwrap();
        let (bytes, _) = other.request();
        assert!(String::from_utf8_lossy(&bytes).contains("Host: site.local:8080\r\n"));
        // The answer line says where it went.
        let mut get = get;
        get.via = Some(Via {
            address: Some("10.0.0.250:80".parse().unwrap()),
            resolve_us: 1_200,
            cached: false,
            tries: 1,
        });
        let line = answer_line(&get, &Err("closed".to_owned()), None, 40, 0, 9);
        assert!(
            line.contains(" address=10.0.0.250:80 resolve-us=1200 cached=no tries=1 "),
            "{line}"
        );
        for bad in [
            "get v1 noticeboard.local /",
            "get v1 -x.local:80 /",
            "get v1 a..b:80 /",
            "get v1 10.0.0.1:80 / cache=5",
            "get v1 a.local:80 / again=9",
        ] {
            assert!(Command::parse(bad).is_err(), "{bad}");
        }
    }

    /// A device that holds the owner key signs every request but `raw`, and a box takes the
    /// signature as the owner's; `unsigned` and `key` lines change what it signs with.
    #[test]
    fn requests_are_signed_with_the_key_the_device_holds() {
        let secret = [0x0e; 32];
        let owner = bramble_keys::OwnerSecret::from_bytes(&secret).owner_key();
        let line = format!("owner {}", hex(&secret));
        let Some(Ok(signing)) = signing_line(&line) else {
            panic!("{line}")
        };
        assert_eq!(signing, Some(Signing::Owner(secret)));
        assert_eq!(signing_line("unsigned"), Some(Ok(None)));
        assert!(matches!(
            signing_line("key k1 s1"),
            Some(Ok(Some(Signing::Key { .. })))
        ));
        assert!(matches!(signing_line("owner 00"), Some(Err(_))));
        assert_eq!(signing_line("put p1 10.0.0.1:8080 /a/b 1 1"), None);

        let mut put = Command::parse("put p1 [fd00:1a::1]:8080 /board/n1 body=hello")
            .unwrap()
            .unwrap();
        put.signing = signing;
        put.now = 1_767_225_600_000;
        let (bytes, _) = put.request();
        let text = String::from_utf8(bytes).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        assert_eq!(body, "hello");
        let mut lines = head.split("\r\n");
        let start = lines.next().unwrap();
        assert_eq!(start, "PUT /board/n1 HTTP/1.1");
        let fields: Vec<(String, Vec<u8>)> = lines
            .map(|l| {
                let (n, v) = l.split_once(": ").unwrap();
                (n.to_ascii_lowercase(), v.as_bytes().to_vec())
            })
            .collect();
        let fields: Vec<(&str, &[u8])> = fields
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_slice()))
            .collect();
        let request = bramble_access::Request {
            method: "PUT",
            target: "/board/n1",
            fields: &fields,
        };
        assert_eq!(
            bramble_access::signer(&request, put.now, Some(&owner), |_| None),
            Ok(Some(bramble_access::Signer::Owner))
        );
    }

    #[test]
    fn commands_and_their_requests() {
        let put = Command::parse("put p1 10.0.0.1:8080 /photos/a%20b 40 1 wait=safe wait-ms=500")
            .unwrap()
            .unwrap();
        assert_eq!(put.verb, Verb::Put);
        assert_eq!(put.made, Some((40, 1)));
        assert_eq!(put.wait, Some(Some(500)));
        let (bytes, hash) = put.request();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("PUT /photos/a%20b HTTP/1.1\r\nHost: 10.0.0.1:8080\r\n"));
        assert!(text.contains("Content-Length: 40\r\n"));
        assert!(text.contains("x-bramble-wait: safe\r\nx-bramble-wait-ms: 500\r\n\r\n"));
        // The body is what `object-make photos/a%20b 40 1` makes on the node.
        let body = made(b"photos/a b", 1, 40);
        assert!(bytes.ends_with(&body));
        assert_eq!(hash, Some(sha256(&body)));
        let get = Command::parse("get g1 10.0.0.1:8080 /photos/a")
            .unwrap()
            .unwrap();
        assert!(get.request().0.starts_with(b"GET /photos/a HTTP/1.1\r\n"));
        let raw = Command::parse("raw r1 10.0.0.1:8080 BAD%0D%0A%0D%0A pad=3 chunk=1 every=500")
            .unwrap()
            .unwrap();
        assert_eq!(raw.request().0, b"BAD\r\n\r\nxxx");
        assert_eq!(raw.pace, Some((1, 500)));
        // A put of given bytes: a page with text in it.
        let page = Command::parse(
            "put p2 [fd00:1a::1]:8080 /web/index.html body=%3Ch1%3EHi%3C/h1%3E%0A type=text/html",
        )
        .unwrap()
        .unwrap();
        assert_eq!(page.made, None);
        let (bytes, hash) = page.request();
        assert!(bytes.ends_with(b"Content-Length: 12\r\n\r\n<h1>Hi</h1>\n"));
        assert_eq!(hash, Some(sha256(b"<h1>Hi</h1>\n")));
        assert!(Command::parse("put p3 10.0.0.1:1 /a 10 1 body=x").is_err());
        assert_eq!(Command::parse("   "), Ok(None));
        for bad in [
            "fetch a 10.0.0.1:1 /a",
            "put a 10.0.0.1:1 /a 10",
            "put a 10.0.0.1:1 /a 4294967296 1",
            "get a 10.0.0.1 /a",
            "get a 10.0.0.1:1 a",
            "get a 10.0.0.1:1 /a wait=safe",
            "raw a 10.0.0.1:1 %zz",
            "get a 10.0.0.1:1 /a chunk=5",
        ] {
            assert!(Command::parse(bad).is_err(), "{bad}");
        }
    }

    /// `bytes=<n>` (decision 0070): the `n` bytes after the line are the body, whatever they
    /// are and however stdin cuts them; past the cap they come as parts (decision 0072).
    #[test]
    fn a_put_takes_the_bytes_that_follow_its_line() {
        let part: Vec<u8> = (0..=255u8).chain(*b"\nput x\n\r\n").collect();
        let mut stdin = format!(
            "owner {}\nput i0 10.0.0.1:8080 /_images/ab/0 bytes={}\n",
            "0".repeat(64),
            part.len()
        )
        .into_bytes();
        stdin.extend_from_slice(&part);
        stdin.extend_from_slice(b"get g 10.0.0.1:8080 /_images/ab\n");
        stdin.extend_from_slice(
            format!("put big 10.0.0.1:8080 /a bytes={}\n", MAX_PUT + 1).as_bytes(),
        );
        stdin.extend(std::iter::repeat_n(b'\n', MAX_PUT as usize + 1));
        stdin.extend_from_slice(b"put none 10.0.0.1:8080 /a bytes=0\nhead h 10.0.0.1:8080 /a\n");
        let expected = vec![
            Input::Line(format!("owner {}", "0".repeat(64))),
            Input::Put(
                format!("put i0 10.0.0.1:8080 /_images/ab/0 bytes={}", part.len()),
                part.clone(),
            ),
            Input::Line("get g 10.0.0.1:8080 /_images/ab".to_owned()),
            Input::Stream(format!("put big 10.0.0.1:8080 /a bytes={}", MAX_PUT + 1)),
            Input::Part(vec![b'\n'; PART as usize], false),
            Input::Part(vec![b'\n'; PART as usize], false),
            Input::Part(vec![b'\n'], true),
            Input::Put("put none 10.0.0.1:8080 /a bytes=0".to_owned(), Vec::new()),
            Input::Line("head h 10.0.0.1:8080 /a".to_owned()),
        ];
        for cut in [1, 7, 4096, stdin.len()] {
            let mut reader = Reader::default();
            let mut got: Vec<Input> = stdin.chunks(cut).flat_map(|c| reader.feed(c)).collect();
            while reader.holds() {
                got.extend(reader.feed(&[]));
            }
            assert_eq!(got, expected, "cut {cut}");
        }
        let put =
            Command::parse("put i0 10.0.0.1:8080 /_images/ab/0 bytes=265 type=application/wasm")
                .unwrap()
                .unwrap();
        assert_eq!(put.verb, Verb::Put);
        assert_eq!(put.made, None);
        for bad in [
            format!("put big 10.0.0.1:8080 /a bytes={}", MAX_PUT + 1),
            "put a 10.0.0.1:8080 /a bytes=x".to_owned(),
            "put a 10.0.0.1:8080 /a bytes=1 body=x".to_owned(),
            "put a 10.0.0.1:8080 /a 10 1 bytes=1".to_owned(),
        ] {
            assert!(Command::parse(&bad).is_err(), "{bad}");
        }
        let refused = Command::parse(&format!("put big 10.0.0.1:8080 /a bytes={}", MAX_PUT + 1));
        assert!(refused.unwrap_err().contains("2097152"));
        assert_eq!(follows("get a 10.0.0.1:1 /a bytes=3"), None);
        assert_eq!(
            follows("put a 10.0.0.1:1 /a bytes=99999999999999999999"),
            None
        );
    }

    /// The first block is SHA-256 over the key, the version and the size, as the node's
    /// `object-make` makes it (its own test pins the same bytes).
    #[test]
    fn made_bytes_are_the_nodes() {
        let bytes = made(b"a", 1, 40);
        let first = sha256(&[&b"a"[..], &[0, 0, 0, 1], &40u64.to_be_bytes()].concat());
        assert_eq!(&bytes[..32], &first);
        assert_eq!(&bytes[32..], &sha256(&first)[..8]);
    }

    /// A put past [`MAX_PUT`] (decision 0072): made bytes are sent after a head that names
    /// their hash, made a piece at a time, the same bytes `made` makes whole; `bytes=` past it
    /// names its hash on the line and its bytes come from stdin as parts.
    #[test]
    fn a_put_past_the_cap_is_sent_as_it_is_made_or_read() {
        let size = MAX_PUT + 70_001;
        let put = Command::parse(&format!("put p 10.0.0.1:8080 /film/a {size} 2 wait=safe"))
            .unwrap()
            .unwrap();
        let (head, hash, rest) = put.outgoing();
        let whole = made(b"film/a", 2, size);
        assert_eq!(hash, Some(sha256(&whole)));
        assert_eq!(made_hash(b"film/a", 2, size), sha256(&whole));
        let text = String::from_utf8(head).unwrap();
        assert!(text.ends_with("\r\n\r\n"), "{text}");
        assert!(text.contains(&format!("\r\nContent-Length: {size}\r\n")));
        assert!(text.contains(&format!(
            "\r\nx-amz-content-sha256: {}\r\n",
            hex(&sha256(&whole))
        )));
        let Rest::Made(mut bytes) = rest else {
            panic!("{rest:?}")
        };
        let mut sent = Vec::new();
        while !bytes.is_empty() {
            sent.extend(bytes.next(PIECE - 7));
        }
        assert!(sent == whole);
        // Signed, the head is the one `request` makes for the whole body.
        let mut signed = put.clone();
        signed.signing = Some(Signing::Owner([7; 32]));
        signed.now = 1_767_225_600_000;
        let (head, _, _) = signed.outgoing();
        let (all, _) = signed.request();
        assert!(all.starts_with(&head));
        assert_eq!(all.len(), head.len() + size as usize);
        // From stdin: the line names the hash.
        let n = u64::from(MAX_PUT) + 1;
        let line = format!(
            "put q 10.0.0.1:8080 /b/k bytes={n} sha256={}",
            hex(&[9; 32])
        );
        let put = Command::parse(&line).unwrap().unwrap();
        assert_eq!(put.stream, Some(([9; 32], n)));
        let (head, hash, rest) = put.outgoing();
        assert_eq!(hash, Some([9; 32]));
        assert!(matches!(rest, Rest::Stdin(m) if m == n));
        assert!(
            String::from_utf8(head)
                .unwrap()
                .contains(&format!("Content-Length: {n}\r\n"))
        );
        assert!(Command::parse(&format!("put q 10.0.0.1:8080 /b/k bytes={n}")).is_err());
        assert!(
            Command::parse(&format!(
                "put q 10.0.0.1:8080 /b/k bytes=5 sha256={}",
                hex(&[9; 32])
            ))
            .is_err()
        );
        let mut stdin = format!("{line}\n").into_bytes();
        stdin.extend(vec![3u8; n as usize]);
        stdin.extend(b"get g 10.0.0.1:8080 /b/k\n");
        let mut reader = Reader::default();
        let mut inputs = reader.feed(&stdin);
        while reader.holds() {
            inputs.extend(reader.feed(&[]));
        }
        assert_eq!(inputs.first(), Some(&Input::Stream(line.clone())));
        let parts: Vec<(usize, bool)> = inputs
            .iter()
            .filter_map(|i| match i {
                Input::Part(b, last) => Some((b.len(), *last)),
                _ => None,
            })
            .collect();
        let mib = PART as usize;
        assert_eq!(parts, [(mib, false), (mib, false), (1, true)]);
        assert_eq!(
            inputs.last(),
            Some(&Input::Line("get g 10.0.0.1:8080 /b/k".to_owned()))
        );
    }

    /// A found `GET`'s body is hashed and counted as it comes and kept only as far as asked;
    /// any other answer is kept whole; cut anywhere, the bytes give the same answer.
    #[test]
    fn a_body_is_hashed_as_it_comes() {
        let body: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let mut text =
            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
        text.extend_from_slice(&body);
        for cut in [1, 17, 4_096, 65_536] {
            let mut rx = Receiver::new(false, 10);
            let mut done = None;
            for piece in text.chunks(cut) {
                assert!(done.is_none());
                match rx.feed(piece, false) {
                    Read::Done(r) => done = Some(r),
                    Read::Partial => assert!(rx.held() <= 64 * 1024 + cut),
                    Read::Malformed(m) => panic!("{m}"),
                }
            }
            let r = done.unwrap();
            assert_eq!((r.size, r.hash), (body.len() as u64, sha256(&body)));
            assert_eq!(r.body, &body[..10]);
        }
        let mut rx = Receiver::new(false, 0);
        assert_eq!(rx.feed(&text[..text.len() - 1], true), Read::Partial);
        assert!(rx.headed());
        let error = b"HTTP/1.1 404 Not Found\r\nContent-Length: 5\r\n\r\n<E/>x";
        let Read::Done(r) = Receiver::new(false, 0).feed(error, false) else {
            panic!()
        };
        assert_eq!(r.body, b"<E/>x");
    }

    #[test]
    fn answers_are_read_whole() {
        let text = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nETag: \"ab\"\r\nContent-Length: 3\r\n\r\nxyz";
        let Read::Done(r) = read_response(text, false, false) else {
            panic!()
        };
        assert_eq!((r.status, r.body.as_slice()), (200, &b"xyz"[..]));
        assert_eq!(
            read_response(&text[..text.len() - 1], false, false),
            Read::Partial
        );
        let head = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n";
        assert!(matches!(read_response(head, true, false), Read::Done(_)));
        assert!(matches!(
            read_response(b"nonsense\r\n\r\n", false, false),
            Read::Malformed(_)
        ));
    }

    #[test]
    fn an_answer_line_says_what_came_back() {
        let get = Command::parse("get g 10.0.0.1:8080 /b0b/k")
            .unwrap()
            .unwrap();
        let body = b"hello".to_vec();
        let mut fields = BTreeMap::new();
        fields.insert("etag".to_owned(), format!("\"{}\"", hex(&sha256(&body))));
        let r = whole(200, fields, body);
        let line = answer_line(&get, &Ok(r), None, 40, 120, 1500);
        assert!(line.contains(" status=200 "), "{line}");
        assert!(line.contains(" verified=yes "), "{line}");
        assert!(line.ends_with(" request-bytes=40 response-bytes=120 elapsed-us=1500\n"));
        let failed = answer_line(&get, &Err("timeout".to_owned()), None, 40, 0, 9);
        assert!(failed.contains(" failed=timeout "), "{failed}");
        let error = whole(
            503,
            BTreeMap::new(),
            b"<Error><Code>ObjectUnavailable</Code></Error>".to_vec(),
        );
        let line = answer_line(&get, &Ok(error), None, 1, 1, 1);
        assert!(line.contains(" code=ObjectUnavailable "), "{line}");
    }

    #[test]
    fn a_get_may_report_its_body() {
        let r = |body: &[u8]| whole(200, BTreeMap::new(), body.to_vec());
        let get = Command::parse("get g 10.0.0.1:80 / body=head host=board")
            .unwrap()
            .unwrap();
        assert_eq!(get.show_body, Some(BODY_HEAD));
        let line = answer_line(&get, &Ok(r(b"{\"a\": 1}\n\\")), None, 1, 1, 1);
        assert!(
            line.ends_with(" elapsed-us=1 body={\"a\":\\x201}\\x0a\\x5c\n"),
            "{line}"
        );
        let get = Command::parse("get g 10.0.0.1:80 / body=3")
            .unwrap()
            .unwrap();
        let line = answer_line(&get, &Ok(r(b"abcdef")), None, 1, 1, 1);
        assert!(line.ends_with(" body-cut=yes body=abc\n"), "{line}");
        // Without the option, nothing of the body.
        let get = Command::parse("get g 10.0.0.1:80 /").unwrap().unwrap();
        assert!(!answer_line(&get, &Ok(r(b"abc")), None, 1, 1, 1).contains("body"));
        for bad in ["body=65537", "body=x"] {
            assert!(Command::parse(&format!("get g 10.0.0.1:80 / {bad}")).is_err());
        }
    }

    #[test]
    fn a_get_and_a_delete_carry_a_signature_given() {
        let auth = "BRAMBLE1-ED25519%20Credential=ab";
        for (verb, method) in [("get", "GET"), ("head", "HEAD"), ("delete", "DELETE")] {
            let line = format!(
                "{verb} g 10.0.0.1:80 /_apps/agent-made-book date=20261212T100000Z auth={auth}"
            );
            let c = Command::parse(&line).unwrap().unwrap();
            let (bytes, _) = c.request();
            let text = String::from_utf8(bytes).unwrap();
            assert!(
                text.starts_with(&format!("{method} /_apps/agent-made-book ")),
                "{text}"
            );
            assert!(text.contains("x-amz-date: 20261212T100000Z\r\n"), "{text}");
            assert!(
                text.contains("authorization: BRAMBLE1-ED25519 Credential=ab\r\n"),
                "{text}"
            );
            // The hash of an empty body.
            assert!(text.contains(
                "x-amz-content-sha256: e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\r\n"
            ));
        }
        // A path with a query, `=` in it, is the path: a listing read whole, signed by the tool.
        let c = Command::parse(
            "get l 10.0.0.1:80 /apps?list-type=2&encoding-type=url&prefix=a- body=65536 date=20261212T100000Z auth=x",
        )
        .unwrap()
        .unwrap();
        assert_eq!(c.target(), "/apps?list-type=2&encoding-type=url&prefix=a-");
        assert_eq!(c.show_body, Some(65536));
        // Not on a list or a raw request, and never one without the other.
        for bad in [
            format!("list l 10.0.0.1:80 /apps date=20261212T100000Z auth={auth}"),
            format!("raw r 10.0.0.1:80 x date=20261212T100000Z auth={auth}"),
            "get g 10.0.0.1:80 /x date=20261212T100000Z".to_owned(),
        ] {
            assert!(Command::parse(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_typed_put_and_a_list() {
        let put = Command::parse("put p 10.0.0.1:8080 /site/a.css 10 1 type=text/css;%20q=1")
            .unwrap()
            .unwrap();
        let text = String::from_utf8_lossy(&put.request().0).into_owned();
        assert!(
            text.contains("\r\nContent-Type: text/css; q=1\r\n"),
            "{text}"
        );
        let list = Command::parse(
            "list l 10.0.0.1:8080 /site prefix=img/ delimiter=/ max-keys=2 pages=all",
        )
        .unwrap()
        .unwrap();
        assert!(list.all_pages);
        let text = String::from_utf8(list.request().0).unwrap();
        assert!(
            text.starts_with(
                "GET /site?list-type=2&encoding-type=url&prefix=img%2F&delimiter=%2F&max-keys=2 \
                 HTTP/1.1\r\n"
            ),
            "{text}"
        );
        let mut next = list.clone();
        next.token = Some("ab12".into());
        assert!(next.target().ends_with("&continuation-token=ab12"));
        for bad in [
            "list l 10.0.0.1:8080 /site?list-type=2",
            "list l 10.0.0.1:8080 /site type=a/b",
            "get g 10.0.0.1:8080 /site/a prefix=x",
        ] {
            assert!(Command::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_page_is_read_and_reported() {
        let xml = "<?xml version=\"1.0\"?><ListBucketResult><Name>site</Name>\
                   <KeyCount>3</KeyCount><IsTruncated>true</IsTruncated>\
                   <NextContinuationToken>73697465</NextContinuationToken>\
                   <Contents><Key>a%20b.html</Key><Size>1</Size></Contents>\
                   <Contents><Key>c.css</Key></Contents>\
                   <CommonPrefixes><Prefix>img/</Prefix></CommonPrefixes></ListBucketResult>";
        let page = read_page(xml.as_bytes()).unwrap();
        assert_eq!(page.keys, ["a%20b.html", "c.css"]);
        assert_eq!(page.common, ["img/"]);
        assert!(page.truncated);
        assert_eq!(page.next.as_deref(), Some("73697465"));
        assert_eq!(read_page(b"<Error/>"), None);
        let list = Command::parse("list l 10.0.0.1:8080 /site")
            .unwrap()
            .unwrap();
        let r = whole(200, BTreeMap::new(), xml.as_bytes().to_vec());
        let line = answer_line(&list, &Ok(r), None, 1, 1, 1);
        assert!(
            line.contains(
                " page=1 entries=3 truncated=yes next=73697465 key=a%20b.html key=c.css \
                 common=img/ "
            ),
            "{line}"
        );
    }

    proptest! {
        #[test]
        fn no_page_makes_it_panic(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            let _ = read_page(&bytes);
        }

        #[test]
        fn no_line_makes_it_panic(line in "\\PC{0,80}") {
            if let Ok(Some(command)) = Command::parse(&line) {
                let _ = command.request();
            }
        }

        #[test]
        fn no_answer_makes_it_panic(bytes in proptest::collection::vec(any::<u8>(), 0..300), head in any::<bool>()) {
            let _ = read_response(&bytes, head, true);
            let _ = read_response(&bytes, head, false);
        }
    }
}
