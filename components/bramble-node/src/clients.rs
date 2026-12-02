//! The store interface's connections: HTTP/1.1 clients, each request read within bounds and
//! handed to the store consumer, each answer written back. No I/O: the host hands this what
//! the glue read and wrote, and carries out the [`Effect`]s it returns.
//!
//! # One connection
//!
//! ```text
//!   idle â”€â”€first byteâ”€â”€â–¶ head â”€â”€head readâ”€â”€â–¶ (room) â”€â”€â–¶ body (a PUT) â”€â”€â–¶ asked â”€â”€â–¶ writing â”€â”
//!     â–²                                                     â”‚            the store answers   â”‚
//!     â””â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€ keep-alive: the next request â”€â”€â”´â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”˜
//! ```
//!
//! A connection is read only when the interface asks the glue for bytes
//! ([`Effect::ClientRead`]), at most [`MAX_HEAD`] for a head and [`READ_CHUNK`] at a time for a
//! body, and never while its request is with the store or its answer is being written: a client
//! that sends faster than it is served fills TCP's window, not the node's memory. One request at
//! a time per connection; bytes that follow a request (pipelining) wait in the connection's
//! buffer for the next turn. Keep-alive is HTTP/1.1's default; `Connection: close`, HTTP/1.0,
//! and every answer given before a body was read end the connection after the answer.
//!
//! # Bounds
//!
//! | what | bound | past it |
//! |---|---|---|
//! | connections at once | [`MAX_CLIENTS`] | `503 SlowDown`, closed |
//! | a request head | [`MAX_HEAD`] bytes, [`http::MAX_HEADERS`] fields | `400 RequestHeaderSectionTooLarge`, closed |
//! | a body | the store's cap, 1 MiB | `400 EntityTooLarge`, before the body is read; closed |
//! | requests holding object bytes (a `PUT` until its body is handed to the store, a `GET` or a listing until its answer is written; a listing page is at most 1.5 MiB: 1,000 entries of the longest keys, escaped) | [`MAX_BODIES`] at once, so at most 6 MiB | the request waits, unread, up to [`ROOM_WAIT`]; then `503 SlowDown`, closed |
//! | an idle connection | [`IDLE`] | closed |
//! | a head, from its first byte | [`HEAD_TIME`] | `400 RequestTimeout`, closed |
//! | a body, from the end of its head | [`BODY_TIME`] | `400 RequestTimeout`, closed |
//! | an answer being written | [`WRITE_TIME`] | dropped |
//!
//! A request with the store has no deadline of its own: the store answers every request once
//! (a get with `Unavailable` once no source is left; a put that waits for `safe` when the wait
//! is over). When the node stops, every request not yet answered is answered `503` and every
//! connection is closed.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use bramble_gossip::Time;

use crate::host::Effect;
use crate::http::{self, MAX_HEAD, Parsed, Response};
use crate::lines::event_line;
use crate::objects::ClientOp;
use crate::s3::{self, Answer, Method, Request};

/// The node's name for one client connection.
pub type ClientId = u64;

/// The most client connections at once; more are answered `503` and closed.
pub const MAX_CLIENTS: usize = 32;
/// The most bytes of a body the glue is asked to read at a time.
pub const READ_CHUNK: u32 = 64 * 1024;
/// The most requests holding object bytes at once: a `PUT` from its head until its body is
/// handed to the store, a `GET` or a listing from its ask until its answer is written.
pub const MAX_BODIES: usize = 4;
/// How long a connection may wait for a request, in ms.
pub const IDLE: u64 = 15_000;
/// How long a request head may take to arrive from its first byte, in ms.
pub const HEAD_TIME: u64 = 10_000;
/// How long a body may take to arrive from the end of its head, in ms.
pub const BODY_TIME: u64 = 30_000;
/// How long a request waits for room among [`MAX_BODIES`], in ms.
pub const ROOM_WAIT: u64 = 10_000;
/// How long an answer may take to be written, in ms.
pub const WRITE_TIME: u64 = 30_000;

/// Where one connection's request is.
enum Phase {
    /// Waiting for the first byte of a request.
    Idle,
    /// Reading a request head.
    Head,
    /// A request read, waiting for room among [`MAX_BODIES`].
    Room(Request),
    /// Reading a `PUT`'s body.
    Body(Request, Vec<u8>),
    /// The store has the request.
    Asked(Request),
    /// The answer is being written.
    Writing,
}

struct Client {
    remote: SocketAddr,
    buf: Vec<u8>,
    /// How much of `buf` was searched for the end of a head.
    scanned: usize,
    phase: Phase,
    /// When the phase began, in ms.
    since: u64,
    /// A read was asked of the glue and not yet reported.
    reading: bool,
    /// Writes handed to the glue and not yet reported.
    writes: usize,
    /// Close once the answer is written.
    close: bool,
    /// Holds one of [`MAX_BODIES`].
    room: bool,
    /// The client sent its FIN.
    eof: bool,
    /// The request line, for the `http` line.
    asked: (String, String),
}

/// What one call of [`Clients`] asks of the host: effects for the glue, and requests for the
/// store consumer, each with the token its answer will carry.
#[derive(Default)]
pub(crate) struct Out {
    pub(crate) effects: Vec<Effect>,
    pub(crate) asks: Vec<(u64, ClientOp)>,
}

/// Every client connection of the store interface.
pub(crate) struct Clients {
    clients: BTreeMap<ClientId, Client>,
    next: ClientId,
    /// The connection each request with the store belongs to, by token.
    tokens: BTreeMap<u64, ClientId>,
    next_token: u64,
    /// How many of [`MAX_BODIES`] are taken.
    rooms: usize,
    max_object: u32,
}

impl Clients {
    pub(crate) fn new(max_object: u32) -> Clients {
        Clients {
            clients: BTreeMap::new(),
            next: 1,
            tokens: BTreeMap::new(),
            next_token: 1,
            rooms: 0,
            max_object,
        }
    }

    /// A connection from `remote` was accepted.
    /// A connection from `remote` was accepted; `refused` says why it may not be served, if it
    /// may not (a device on the app network outside this box's subnet): it is answered
    /// `403 AccessDenied` and closed.
    pub(crate) fn accepted(
        &mut self,
        now: Time,
        remote: SocketAddr,
        refused: Option<String>,
        out: &mut Out,
    ) -> ClientId {
        let id = self.next;
        self.next += 1;
        if refused.is_some() || self.clients.len() >= MAX_CLIENTS {
            let mut r = match &refused {
                Some(why) => s3::error(403, "AccessDenied", why, false),
                None => s3::error(503, "SlowDown", "too many connections", false),
            };
            r.close = true;
            log(out, id, &remote, ("-", "-"), &r);
            out.effects.push(Effect::ClientWrite {
                client: id,
                bytes: r.encode(),
            });
            out.effects.push(Effect::ClientClose { client: id });
            return id;
        }
        self.clients.insert(
            id,
            Client {
                remote,
                buf: Vec::new(),
                scanned: 0,
                phase: Phase::Idle,
                since: now.as_millis(),
                reading: false,
                writes: 0,
                close: false,
                room: false,
                eof: false,
                asked: (String::new(), String::new()),
            },
        );
        self.grant(id, out);
        id
    }

    /// The glue read `bytes` from `id`, as asked.
    pub(crate) fn bytes(&mut self, now: Time, id: ClientId, bytes: &[u8], out: &mut Out) {
        let Some(c) = self.clients.get_mut(&id) else {
            return;
        };
        c.reading = false;
        c.buf.extend_from_slice(bytes);
        self.advance(now, id, out);
    }

    /// The client sent its FIN, or reading failed. A request not yet with the store is given
    /// up; one with the store is answered all the same, and the connection closed after.
    pub(crate) fn eof(&mut self, now: Time, id: ClientId, out: &mut Out) {
        let Some(c) = self.clients.get_mut(&id) else {
            return;
        };
        c.eof = true;
        c.reading = false;
        match c.phase {
            Phase::Asked(_) | Phase::Writing => c.close = true,
            _ => {
                self.forget(id);
                out.effects.push(Effect::ClientClose { client: id });
                self.wake(now, out);
            }
        }
    }

    /// The glue wrote one of `id`'s writes, the oldest not yet reported.
    pub(crate) fn written(&mut self, now: Time, id: ClientId, out: &mut Out) {
        let Some(c) = self.clients.get_mut(&id) else {
            return;
        };
        c.writes = c.writes.saturating_sub(1);
        if c.writes > 0 || !matches!(c.phase, Phase::Writing) {
            return;
        }
        let close = c.close;
        if c.room {
            c.room = false;
            self.rooms = self.rooms.saturating_sub(1);
        }
        if close {
            self.forget(id);
            out.effects.push(Effect::ClientClose { client: id });
        } else if let Some(c) = self.clients.get_mut(&id) {
            c.phase = Phase::Idle;
            c.since = now.as_millis();
            self.advance(now, id, out);
        }
        self.wake(now, out);
    }

    /// Writing to `id` failed: it is gone.
    pub(crate) fn gone(&mut self, now: Time, id: ClientId, out: &mut Out) {
        if self.clients.contains_key(&id) {
            self.forget(id);
            out.effects.push(Effect::ClientDrop { client: id });
            self.wake(now, out);
        }
    }

    /// The store answered the request with `token`.
    pub(crate) fn answered(&mut self, now: Time, token: u64, answer: Answer, out: &mut Out) {
        let Some(id) = self.tokens.remove(&token) else {
            return;
        };
        let Some(c) = self.clients.get_mut(&id) else {
            return;
        };
        let Phase::Asked(request) = std::mem::replace(&mut c.phase, Phase::Writing) else {
            return;
        };
        let response = s3::respond(&request, answer);
        self.respond(now, id, response, out);
    }

    /// Time passed: what waited too long is answered, closed or dropped.
    pub(crate) fn tick(&mut self, now: Time, out: &mut Out) {
        let ms = now.as_millis();
        let ids: Vec<ClientId> = self.clients.keys().copied().collect();
        for id in ids {
            let Some(c) = self.clients.get(&id) else {
                continue;
            };
            if deadline(c).is_none_or(|d| d > ms) {
                continue;
            }
            match c.phase {
                Phase::Idle => {
                    self.forget(id);
                    out.effects.push(Effect::ClientClose { client: id });
                }
                Phase::Head | Phase::Body(..) => {
                    let why = "the request took too long to arrive";
                    self.fail(now, id, 400, "RequestTimeout", why, out);
                }
                Phase::Room(_) => {
                    let why = "too many requests hold object bytes now";
                    self.fail(now, id, 503, "SlowDown", why, out);
                }
                Phase::Writing => {
                    self.forget(id);
                    out.effects.push(Effect::ClientDrop { client: id });
                }
                Phase::Asked(_) => {}
            }
        }
        self.wake(now, out);
    }

    /// When to call [`tick`](Self::tick) if nothing else happens.
    pub(crate) fn next_deadline(&self) -> Option<Time> {
        self.clients
            .values()
            .filter_map(deadline)
            .min()
            .map(Time::from_millis)
    }

    /// The node stops: every request not yet answered is answered `503`, and every connection
    /// is closed once what it was handed is written.
    pub(crate) fn stop(&mut self, now: Time, out: &mut Out) {
        let ids: Vec<ClientId> = self.clients.keys().copied().collect();
        for id in ids {
            let unanswered = self
                .clients
                .get(&id)
                .is_some_and(|c| !matches!(c.phase, Phase::Idle | Phase::Writing));
            if unanswered {
                let mut r = s3::error(503, "ServiceUnavailable", "the node is stopping", false);
                r.close = true;
                if let Some(c) = self.clients.get_mut(&id) {
                    c.phase = Phase::Writing;
                }
                self.respond(now, id, r, out);
            }
            out.effects.push(Effect::ClientClose { client: id });
        }
        self.clients.clear();
        self.tokens.clear();
        self.rooms = 0;
    }

    // ---- Within. ----

    /// Asks the glue to read more of `id`, if nothing is being read and the phase reads.
    fn grant(&mut self, id: ClientId, out: &mut Out) {
        let Some(c) = self.clients.get_mut(&id) else {
            return;
        };
        if c.reading || c.eof {
            return;
        }
        let max = match &c.phase {
            Phase::Idle | Phase::Head => MAX_HEAD.saturating_sub(c.buf.len()),
            Phase::Body(request, body) => {
                let left = request.length.saturating_sub(body.len() as u64);
                usize::try_from(left.min(u64::from(READ_CHUNK))).unwrap_or(0)
            }
            _ => 0,
        };
        if max == 0 {
            return;
        }
        c.reading = true;
        out.effects.push(Effect::ClientRead {
            client: id,
            max: u32::try_from(max).unwrap_or(READ_CHUNK),
        });
    }

    /// Takes what `id`'s buffer holds as far as its phase allows.
    fn advance(&mut self, now: Time, id: ClientId, out: &mut Out) {
        let ms = now.as_millis();
        let Some(c) = self.clients.get_mut(&id) else {
            return;
        };
        match c.phase {
            Phase::Body(..) => return self.feed(now, id, out),
            Phase::Idle | Phase::Head => {}
            _ => return,
        }
        if c.buf.is_empty() {
            self.grant(id, out);
            return;
        }
        if matches!(c.phase, Phase::Idle) {
            c.phase = Phase::Head;
            c.since = ms;
        }
        let Some(end) = http::end_of_head(&c.buf, c.scanned) else {
            c.scanned = c.buf.len();
            if c.buf.len() >= MAX_HEAD {
                let why = "the request head is over 8 KiB";
                self.fail(now, id, 400, "RequestHeaderSectionTooLarge", why, out);
            } else {
                self.grant(id, out);
            }
            return;
        };
        let head: Vec<u8> = c.buf.drain(..end).collect();
        c.scanned = 0;
        let head = match http::parse(&head) {
            Parsed::Complete(head, _) => head,
            Parsed::TooManyFields => {
                let why = "the request head has more than 32 fields";
                return self.fail(now, id, 400, "RequestHeaderSectionTooLarge", why, out);
            }
            Parsed::Invalid(why) => return self.fail(now, id, 400, "InvalidRequest", why, out),
        };
        c.asked = (head.method.clone(), head.target.clone());
        match s3::request(&head, self.max_object) {
            Err(response) => self.respond(now, id, response, out),
            Ok(request) => self.start(now, id, request, out),
        }
    }

    /// A request read: it waits for room if it will hold object bytes and there is none.
    fn start(&mut self, now: Time, id: ClientId, request: Request, out: &mut Out) {
        let Some(c) = self.clients.get_mut(&id) else {
            return;
        };
        let holds = match request.method {
            Method::Put => request.length > 0,
            Method::Get | Method::List => true,
            Method::Head | Method::Delete => false,
        };
        if holds {
            if self.rooms >= MAX_BODIES {
                c.phase = Phase::Room(request);
                c.since = now.as_millis();
                return;
            }
            self.rooms += 1;
            c.room = true;
        }
        self.proceed(now, id, request, out);
    }

    /// A request with its room: a `PUT` reads its body, the others go to the store.
    fn proceed(&mut self, now: Time, id: ClientId, request: Request, out: &mut Out) {
        let Some(c) = self.clients.get_mut(&id) else {
            return;
        };
        let key = request.key.clone();
        match request.method {
            Method::Put => {
                if request.expect && request.length > c.buf.len() as u64 {
                    c.writes += 1;
                    out.effects.push(Effect::ClientWrite {
                        client: id,
                        bytes: http::CONTINUE.to_vec(),
                    });
                }
                let capacity = usize::try_from(request.length).unwrap_or(0);
                c.phase = Phase::Body(request, Vec::with_capacity(capacity));
                c.since = now.as_millis();
                self.feed(now, id, out);
            }
            Method::Get => self.ask(id, request, ClientOp::Get(key), out),
            Method::Head => self.ask(id, request, ClientOp::Head(key), out),
            Method::Delete => self.ask(id, request, ClientOp::Delete(key), out),
            Method::List => match request.list.as_ref().map(s3::ListRequest::store) {
                Some(list) => self.ask(id, request, ClientOp::List(list), out),
                None => self.fail(now, id, 400, "InvalidRequest", "a listing without one", out),
            },
        }
    }

    /// Moves body bytes from `id`'s buffer; a whole body is checked and handed to the store.
    fn feed(&mut self, now: Time, id: ClientId, out: &mut Out) {
        let Some(c) = self.clients.get_mut(&id) else {
            return;
        };
        let Phase::Body(request, body) = &mut c.phase else {
            return;
        };
        let want = usize::try_from(request.length)
            .unwrap_or(usize::MAX)
            .saturating_sub(body.len());
        let take = want.min(c.buf.len());
        body.extend(c.buf.drain(..take));
        if (body.len() as u64) < request.length {
            self.grant(id, out);
            return;
        }
        let Phase::Body(request, body) = std::mem::replace(&mut c.phase, Phase::Writing) else {
            return;
        };
        // The body leaves the interface: its room is free again.
        if c.room {
            c.room = false;
            self.rooms = self.rooms.saturating_sub(1);
        }
        match s3::check_body(&request, &body) {
            Err(response) => self.respond(now, id, response, out),
            Ok(()) => {
                let op = ClientOp::Put {
                    key: request.key.clone(),
                    bytes: body,
                    content_type: request.content_type.clone(),
                    wait: request.wait,
                };
                self.ask(id, request, op, out);
            }
        }
        self.wake(now, out);
    }

    fn ask(&mut self, id: ClientId, request: Request, op: ClientOp, out: &mut Out) {
        let Some(c) = self.clients.get_mut(&id) else {
            return;
        };
        let token = self.next_token;
        self.next_token += 1;
        self.tokens.insert(token, id);
        c.phase = Phase::Asked(request);
        out.asks.push((token, op));
    }

    /// Answers the connection's request with an error, closing it after.
    fn fail(
        &mut self,
        now: Time,
        id: ClientId,
        status: u16,
        code: &str,
        message: &str,
        out: &mut Out,
    ) {
        let mut r = s3::error(status, code, message, false);
        r.close = true;
        if let Some(c) = self.clients.get_mut(&id) {
            if c.room {
                c.room = false;
                self.rooms = self.rooms.saturating_sub(1);
            }
            c.phase = Phase::Writing;
        }
        self.respond(now, id, r, out);
    }

    /// Hands the glue `response` for `id`, which is in [`Phase::Writing`].
    fn respond(&mut self, now: Time, id: ClientId, response: Response, out: &mut Out) {
        let Some(c) = self.clients.get_mut(&id) else {
            return;
        };
        c.phase = Phase::Writing;
        c.since = now.as_millis();
        c.close = c.close || response.close || c.eof;
        c.writes += 1;
        let (method, target) = (c.asked.0.as_str(), c.asked.1.as_str());
        log(out, id, &c.remote, (method, target), &response);
        out.effects.push(Effect::ClientWrite {
            client: id,
            bytes: response.encode(),
        });
    }

    /// Gives the free rooms to the requests that waited longest.
    fn wake(&mut self, now: Time, out: &mut Out) {
        while self.rooms < MAX_BODIES {
            let next = self
                .clients
                .iter()
                .filter(|(_, c)| matches!(c.phase, Phase::Room(_)))
                .min_by_key(|(id, c)| (c.since, **id))
                .map(|(id, _)| *id);
            let Some(id) = next else {
                return;
            };
            let Some(c) = self.clients.get_mut(&id) else {
                return;
            };
            let Phase::Room(request) = std::mem::replace(&mut c.phase, Phase::Writing) else {
                return;
            };
            self.rooms += 1;
            c.room = true;
            self.proceed(now, id, request, out);
        }
    }

    /// Forgets `id`, giving back its room and its token.
    fn forget(&mut self, id: ClientId) {
        if let Some(c) = self.clients.remove(&id)
            && c.room
        {
            self.rooms = self.rooms.saturating_sub(1);
        }
        self.tokens.retain(|_, c| *c != id);
    }
}

/// When `c`'s phase runs out, in ms.
fn deadline(c: &Client) -> Option<u64> {
    let limit = match c.phase {
        Phase::Idle => IDLE,
        Phase::Head => HEAD_TIME,
        Phase::Room(_) => ROOM_WAIT,
        Phase::Body(..) => BODY_TIME,
        Phase::Writing => WRITE_TIME,
        Phase::Asked(_) => return None,
    };
    Some(c.since.saturating_add(limit))
}

/// One `http` line per answer: the connection, the request line, the status, and how a put
/// was acknowledged.
fn log(
    out: &mut Out,
    id: ClientId,
    remote: &SocketAddr,
    (method, target): (&str, &str),
    r: &Response,
) {
    let mut fields = vec![
        ("client", id.to_string()),
        ("remote", remote.to_string()),
        ("method", method.to_owned()),
        ("target", target.to_owned()),
        ("status", r.status.to_string()),
    ];
    if let Some((_, ack)) = r.fields.iter().find(|(n, _)| *n == "x-bramble-ack") {
        fields.push(("ack", ack.clone()));
    }
    if r.close {
        fields.push(("close", "yes".to_owned()));
    }
    out.effects.push(Effect::Print(event_line("http", &fields)));
}
