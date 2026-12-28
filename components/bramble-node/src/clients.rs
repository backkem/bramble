//! The store interface's connections: HTTP/1.1 clients, each request read within bounds and
//! handed to the store consumer, each answer written back. No I/O: the host hands this what
//! the glue read and wrote, and carries out the [`Effect`]s it returns.
//!
//! # One connection
//!
//! ```text
//!   idle ──first byte──▶ head ──head read──▶ (room) ──▶ body (a PUT) ──▶ asked ──▶ writing ─┐
//!     ▲                                │                    │            the store answers   │
//!     │                                └─▶ upload (a PUT over a chunk) ──┘  (a GET: streaming) │
//!     └───────────────────── keep-alive: the next request ──┴────────────────────────────────┘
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
//! | a body | none of its own (decision 0072): one over a chunk (1 MiB) is handed to the store 64 KiB at a time as it arrives, and must name its SHA-256 at its head | `400 InvalidRequest` without one, before the body is read; closed |
//! | requests holding object bytes (a `PUT` until its body is handed to the store, a `GET` or a listing until its answer is written; a body over a chunk holds one read of 64 KiB at a time here, a `GET` one part of at most 1 MiB, a listing page at most 1.5 MiB: 1,000 entries of the longest keys, escaped) | [`MAX_BODIES`] at once, so at most 6 MiB | the request waits, unread, up to [`ROOM_WAIT`]; then `503 SlowDown`, closed |
//! | an idle connection | [`IDLE`] | closed |
//! | a head, from its first byte | [`HEAD_TIME`] | `400 RequestTimeout`, closed |
//! | a body: silence, from the end of its head or its last byte | [`BODY_TIME`] | `400 RequestTimeout`, closed (a put in pieces is let go) |
//! | an answer being written: silence, from its head or its last part | [`WRITE_TIME`] | dropped (a get in parts is let go) |
//!
//! A request with the store has no deadline of its own: the store answers every request once
//! (a get with `Unavailable` once no source is left; a put that waits for `safe` when the wait
//! is over). When the node stops, every request not yet answered is answered `503` and every
//! connection is closed.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, SocketAddr};

use bramble_access::{self as access, Act, Reach, Seen, Signer, Who};
use bramble_gossip::Time;
use bramble_keys::OwnerKey;

use crate::host::Effect;
use crate::http::{self, Head, MAX_HEAD, Parsed, Response};
use crate::lines::event_line;
use bramble_store::CHUNK;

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
/// How long a body may be silent, from the end of its head or its last byte, in ms.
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
    /// Reading the body of a `PUT` of more than a chunk, handed to the store as it comes under
    /// the token, and how much of it was.
    Upload(Request, u64, u64),
    /// Writing the parts of a `GET` as the store hands them out, under the token; whether the
    /// next part is to be asked for once what was handed to the glue is written.
    Streaming(u64, bool),
    /// The store has the request.
    Asked(Request),
    /// The answer is being written.
    Writing,
}

struct Client {
    remote: SocketAddr,
    /// Where it came from: the LAN, or this box's app network.
    reach: Reach,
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
    /// The service of the box's own it stands for, if it is one of its devices (decision 0104).
    service: Option<String>,
    /// The app whose key asked for desired state under the box's app grant (decision 0077).
    by: Option<String>,
}

/// A request for desired state, for the apps consumer (decision 0052): what `app-apply`,
/// `app-delete` and `app-status` ask on a box's console.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Desire {
    /// `PUT /_apps/<name>`: the Deployment's text, as sent; `name` is the one the path gave.
    Apply { name: String, text: Vec<u8> },
    /// `DELETE /_apps/<name>`.
    Delete(String),
    /// `GET /_apps/<name>`.
    Status(String),
    /// `GET /_apps`.
    List,
    /// `GET /_apps/<name>/image`: which bytes of the store's are the app's file.
    Image(String),
}

/// What one call of [`Clients`] asks of the host: effects for the glue, and requests for the
/// store consumer, each with the token its answer will carry.
#[derive(Default)]
pub(crate) struct Out {
    pub(crate) effects: Vec<Effect>,
    pub(crate) asks: Vec<(u64, ClientOp)>,
    /// Requests for the apps consumer: desired state, by token.
    /// Requests for the apps consumer: desired state, by token, and the app that asked under
    /// the box's app grant, if not the owner (decision 0077).
    pub(crate) desires: Vec<(u64, Desire, Option<String>)>,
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
    /// The box's wall clock, in ms since the Unix epoch: what a signature's date is held to.
    wall: fn() -> u64,
    /// The owner key the mesh's seed names, as the host last told it.
    owner: Option<OwnerKey>,
    /// The keys of this box's replicas, as the host last told them: by id, the secret and the
    /// bucket it is for.
    keys: BTreeMap<String, (String, String)>,
    /// The signatures of writes taken within the window, so that none is taken twice.
    seen: Seen,
    /// The addresses a signed request may name: this box's.
    addressed: BTreeSet<IpAddr>,
    /// The box's app grant, if it was given one (decision 0077, a shortcut).
    grant: Option<access::AppGrant>,
    /// The made apps of desired state, each with its maker, as the host last told them.
    made: BTreeMap<String, String>,
}

/// The most signatures of writes the interface remembers at once ([`Seen`]): 4,096 of about
/// 50 bytes each.
pub const MAX_SEEN: usize = 4_096;

impl Clients {
    /// The interface of a box whose wall clock is `wall`, started now by that clock.
    pub(crate) fn new(wall: fn() -> u64) -> Clients {
        Clients {
            clients: BTreeMap::new(),
            next: 1,
            tokens: BTreeMap::new(),
            next_token: 1,
            rooms: 0,
            wall,
            owner: None,
            keys: BTreeMap::new(),
            seen: Seen::new(wall(), MAX_SEEN),
            addressed: BTreeSet::new(),
            grant: None,
            made: BTreeMap::new(),
        }
    }

    /// The addresses a signed request may name in its `Host`: this box's own.
    pub(crate) fn addressed(mut self, addressed: BTreeSet<IpAddr>) -> Clients {
        self.addressed = addressed;
        self
    }

    /// The box's app grant (decision 0077, a shortcut): desired state from its app's key goes
    /// on to the apps consumer, marked as that app's.
    pub(crate) fn granted(mut self, grant: Option<access::AppGrant>) -> Clients {
        self.grant = grant;
        self
    }

    /// The owner key the mesh's seed names now (none while the box is in no mesh), the made apps, and the
    /// keys of the replicas the box runs now.
    pub(crate) fn set_keys(
        &mut self,
        owner: Option<OwnerKey>,
        keys: BTreeMap<String, (String, String)>,
        made: &BTreeMap<String, String>,
    ) {
        self.owner = owner;
        self.keys = keys;
        if self.made != *made {
            self.made.clone_from(made);
        }
    }

    /// Who signed `head`, and whether they may do what `request` asks from `reach`
    /// (decision 0052): the answer that refuses it, if not. A write's signature, or one that
    /// changes desired state, is taken once. A device of the box's own is its `service`, whatever it
    /// signs with.
    fn authorize(
        &mut self,
        head: &Head,
        request: &Request,
        (reach, service): (Reach, Option<&str>),
    ) -> Result<Option<String>, Response> {
        let fields: Vec<(&str, &[u8])> = head
            .fields
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_slice()))
            .collect();
        let signed = access::Request {
            method: &head.method,
            target: &head.target,
            fields: &fields,
        };
        let refuse = |status, code: &str, message: &str| {
            let mut r = s3::error(status, code, message, request.method == Method::Head);
            r.close = request.length > 0 || !request.keep_alive;
            r
        };
        let refused = |refusal: access::Refusal| {
            refuse(refusal.status(), refusal.code(), &refusal.to_string())
        };
        let now = (self.wall)();
        let keys = &self.keys;
        let secret = |id: &str| keys.get(id).map(|(secret, _)| secret.as_str());
        let who = if let Some(name) = service {
            Who::Service { name }
        } else {
            match access::signer(&signed, now, self.owner.as_ref(), secret) {
                Err(refusal) => return Err(refused(refusal)),
                Ok(Some(Signer::Owner)) => Who::Owner,
                Ok(Some(Signer::Key(id))) => match keys.get(&id) {
                    Some((_, bucket)) => Who::App { bucket },
                    None => return Err(refused(access::Refusal::UnknownKey)),
                },
                Ok(Some(_)) => return Err(refused(access::Refusal::UnknownKey)),
                Ok(None) => Who::Anyone,
            }
        };
        // A signature holds for the address it names (`Host`, signed): it must be this box's,
        // or a request signed for one box could be sent to another. A name is taken as it is.
        if !matches!(who, Who::Anyone | Who::Service { .. })
            && let Some(ip) = host_ip(head)
            && !self.addressed.contains(&ip)
        {
            let why = "the request was signed for another address than this box's";
            return Err(refuse(403, "AccessDenied", why));
        }
        // The bucket, and the key within it (for a listing, its prefix).
        let whole = std::str::from_utf8(&request.key).unwrap_or_default();
        let (bucket, key) = whole.split_once('/').unwrap_or((whole, ""));
        let act = match request.method {
            Method::Get | Method::Head | Method::List => Act::Read { bucket, key },
            Method::Put if bucket == bramble_apps::IMAGES_SEGMENT => Act::Bring,
            Method::Put | Method::Delete => Act::Write { bucket, key },
            Method::Apply
            | Method::AppDelete
            | Method::AppStatus
            | Method::Apps
            | Method::AppImage => Act::Desire,
        };
        // Whom the box's grant names: what it asks of desired state goes on to the grant's bounds, which
        // the apps consumer holds it to (decision 0077, a shortcut).
        let by = (self.grant.as_ref())
            .filter(|g| g.allows(who, act))
            .map(|g| g.app().to_owned());
        // Who made an app may read what it keeps.
        let made_by = self.made.get(bucket).map(String::as_str);
        let own = (self.grant.as_ref()).is_some_and(|g| g.reads(who, act, made_by));
        if by.is_none() && !own && !access::allows(who, reach, act) {
            let why = match (who, act) {
                (Who::Anyone, Act::Desire) => "desired state is the owner's: sign as the owner",
                (Who::Anyone, Act::Write { .. } | Act::Bring) => {
                    "a write needs the owner's signature or an app's"
                }
                (Who::Anyone, _) => "a request from the app network needs its app's signature",
                (Who::App { .. }, Act::Desire) => "desired state is the owner's",
                (Who::Service { .. }, _) => {
                    "a device of this box's brings images, asks for apps of its own and reads what they keep, by its grant alone"
                }
                _ => "this app's key is for its own bucket only",
            };
            return Err(refuse(403, "AccessDenied", why));
        }
        if service.is_none() && !matches!(act, Act::Read { .. }) {
            self.seen.take(&signed, now).map_err(refused)?;
        }
        Ok(by)
    }

    /// A connection from `remote`, on the LAN or this box's app network (`reach`), was
    /// accepted. `service` names the service of the box's own it is, if it is one. `refused` says why it may
    /// not be served, if it may not (a device on the app network outside this box's subnet, a device the
    /// core refuses): it is answered `403 AccessDenied` and closed.
    pub(crate) fn accepted(
        &mut self,
        now: Time,
        remote: SocketAddr,
        (reach, service, refused): (Reach, Option<String>, Option<String>),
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
                reach,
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
                service,
                by: None,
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
            Phase::Asked(_) | Phase::Writing | Phase::Streaming(..) => c.close = true,
            _ => {
                self.forget(id, out);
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
        c.since = now.as_millis();
        if c.writes > 0 {
            return;
        }
        if let Phase::Streaming(token, owed) = &mut c.phase {
            // A part written: the next is asked for.
            if *owed {
                *owed = false;
                out.asks.push((*token, ClientOp::GetMore));
            }
            return;
        }
        if !matches!(c.phase, Phase::Writing) {
            return;
        }
        self.written_all(now, id, out);
    }

    /// Everything of `id`'s answer is written: closed, or ready for the next request.
    fn written_all(&mut self, now: Time, id: ClientId, out: &mut Out) {
        let Some(c) = self.clients.get_mut(&id) else {
            return;
        };
        let close = c.close;
        if c.room {
            c.room = false;
            self.rooms = self.rooms.saturating_sub(1);
        }
        if close {
            self.forget(id, out);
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
            self.forget(id, out);
            out.effects.push(Effect::ClientDrop { client: id });
            self.wake(now, out);
        }
    }

    /// The store answered the request with `token`.
    pub(crate) fn answered(&mut self, now: Time, token: u64, answer: Answer, out: &mut Out) {
        let Some(&id) = self.tokens.get(&token) else {
            return;
        };
        let Some(c) = self.clients.get_mut(&id) else {
            self.tokens.remove(&token);
            return;
        };
        // A get in parts: each part is written as it comes; its end ends the answer.
        if let Phase::Streaming(_, owed) = &mut c.phase {
            match answer {
                Answer::Part(bytes) => {
                    *owed = true;
                    c.writes += 1;
                    c.since = now.as_millis();
                    out.effects.push(Effect::ClientWrite { client: id, bytes });
                }
                end => {
                    // Cut short: the connection closes short of its length, which tells the
                    // client the body is incomplete (decision 0072).
                    c.close = c.close || !matches!(end, Answer::End);
                    c.phase = Phase::Writing;
                    self.tokens.remove(&token);
                    if c.writes == 0 {
                        self.written_all(now, id, out);
                    }
                }
            }
            return;
        }
        self.tokens.remove(&token);
        let request = match std::mem::replace(&mut c.phase, Phase::Writing) {
            Phase::Asked(request) => request,
            Phase::Upload(request, ..) => {
                // Answered before its body was all read (the store refused it): what is left
                // of the body is not read, so the connection closes.
                c.close = true;
                if c.room {
                    c.room = false;
                    self.rooms = self.rooms.saturating_sub(1);
                }
                request
            }
            other => {
                c.phase = other;
                return;
            }
        };
        if let Answer::Image(key) = answer {
            // Whoever may read the app may have its file: the store is asked for it now.
            return self.ask(id, request, ClientOp::Stream(key), out);
        }
        let head = matches!(answer, Answer::Head { .. });
        let response = s3::respond(&request, answer);
        let gets = matches!(request.method, Method::Get | Method::AppImage);
        let stream = head && gets && response.status == 200;
        if head && !stream {
            // Not to be streamed (a condition did not hold): the store lets the get go.
            out.asks.push((token, ClientOp::GetAbort));
        }
        self.respond(now, id, response, out);
        if stream && let Some(c) = self.clients.get_mut(&id) {
            self.tokens.insert(token, id);
            c.phase = Phase::Streaming(token, false);
        }
        self.wake(now, out);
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
                    self.forget(id, out);
                    out.effects.push(Effect::ClientClose { client: id });
                }
                Phase::Head | Phase::Body(..) | Phase::Upload(..) => {
                    let why = "the request took too long to arrive";
                    self.fail(now, id, 400, "RequestTimeout", why, out);
                }
                Phase::Room(_) => {
                    let why = "too many requests hold object bytes now";
                    self.fail(now, id, 503, "SlowDown", why, out);
                }
                Phase::Writing | Phase::Streaming(..) => {
                    self.forget(id, out);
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
            Phase::Upload(request, _, got) => {
                let left = request.length.saturating_sub(*got);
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
            Phase::Body(..) | Phase::Upload(..) => return self.feed(now, id, out),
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
        let (reach, service) = (c.reach, c.service.clone());
        match s3::request(&head) {
            Err(response) => self.respond(now, id, response, out),
            Ok(request) => match self.authorize(&head, &request, (reach, service.as_deref())) {
                Err(response) => self.respond(now, id, response, out),
                Ok(by) => {
                    if let Some(c) = self.clients.get_mut(&id) {
                        c.by = by;
                    }
                    self.start(now, id, request, out);
                }
            },
        }
    }

    /// A request read: it waits for room if it will hold object bytes and there is none.
    fn start(&mut self, now: Time, id: ClientId, request: Request, out: &mut Out) {
        let Some(c) = self.clients.get_mut(&id) else {
            return;
        };
        let holds = match request.method {
            Method::Put | Method::Apply => request.length > 0,
            Method::Get | Method::List | Method::AppImage => true,
            Method::Head
            | Method::Delete
            | Method::AppDelete
            | Method::AppStatus
            | Method::Apps => false,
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
            Method::Put if request.length > u64::from(CHUNK) => {
                let Some(hash) = s3::declared(&request) else {
                    let why = "a body over 1 MiB must name its SHA-256, in hex, in \
                               x-amz-content-sha256";
                    return self.fail(now, id, 400, "InvalidRequest", why, out);
                };
                if request
                    .checksum
                    .as_ref()
                    .is_some_and(|sent| *sent != s3::base64(hash.as_bytes()))
                {
                    let why = "x-amz-checksum-sha256 does not match x-amz-content-sha256";
                    return self.fail(now, id, 400, "BadDigest", why, out);
                }
                if request.expect && request.length > c.buf.len() as u64 {
                    c.writes += 1;
                    out.effects.push(Effect::ClientWrite {
                        client: id,
                        bytes: http::CONTINUE.to_vec(),
                    });
                }
                let token = self.next_token;
                self.next_token += 1;
                self.tokens.insert(token, id);
                out.asks.push((
                    token,
                    ClientOp::PutStart {
                        key,
                        size: request.length,
                        hash,
                        content_type: request.content_type.clone(),
                        wait: request.wait,
                    },
                ));
                c.phase = Phase::Upload(request, token, 0);
                c.since = now.as_millis();
                self.feed(now, id, out);
            }
            Method::Put | Method::Apply => {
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
            Method::Get => self.ask(id, request, ClientOp::Stream(key), out),
            Method::Head => self.ask(id, request, ClientOp::Head(key), out),
            Method::Delete => self.ask(id, request, ClientOp::Delete(key), out),
            Method::List => match request.list.as_ref().map(s3::ListRequest::store) {
                Some(list) => self.ask(id, request, ClientOp::List(list), out),
                None => self.fail(now, id, 400, "InvalidRequest", "a listing without one", out),
            },
            Method::AppDelete => {
                let op = Desire::Delete(String::from_utf8_lossy(&key).into_owned());
                self.ask_desire(id, request, op, out);
            }
            Method::AppStatus => {
                let op = Desire::Status(String::from_utf8_lossy(&key).into_owned());
                self.ask_desire(id, request, op, out);
            }
            Method::Apps => self.ask_desire(id, request, Desire::List, out),
            Method::AppImage => {
                let op = Desire::Image(String::from_utf8_lossy(&key).into_owned());
                self.ask_desire(id, request, op, out);
            }
        }
    }

    /// Hands a request for desired state to the apps consumer, under a token of its own.
    fn ask_desire(&mut self, id: ClientId, request: Request, op: Desire, out: &mut Out) {
        let Some(c) = self.clients.get_mut(&id) else {
            return;
        };
        let token = self.next_token;
        self.next_token += 1;
        self.tokens.insert(token, id);
        c.phase = Phase::Asked(request);
        out.desires.push((token, op, c.by.take()));
    }

    /// Moves body bytes from `id`'s buffer; a whole body is checked and handed to the store.
    fn feed(&mut self, now: Time, id: ClientId, out: &mut Out) {
        let Some(c) = self.clients.get_mut(&id) else {
            return;
        };
        if let Phase::Upload(request, token, got) = &mut c.phase {
            let want = usize::try_from(request.length.saturating_sub(*got)).unwrap_or(usize::MAX);
            let take = want.min(c.buf.len());
            if take > 0 {
                let bytes: Vec<u8> = c.buf.drain(..take).collect();
                *got += take as u64;
                c.since = now.as_millis();
                out.asks.push((*token, ClientOp::PutBytes(bytes)));
            }
            if *got < request.length {
                self.grant(id, out);
                return;
            }
            // The body is all with the store: its answer is awaited, and the room is free.
            let Phase::Upload(request, ..) = std::mem::replace(&mut c.phase, Phase::Writing) else {
                return;
            };
            c.phase = Phase::Asked(request);
            if c.room {
                c.room = false;
                self.rooms = self.rooms.saturating_sub(1);
            }
            self.wake(now, out);
            return;
        }
        let Phase::Body(request, body) = &mut c.phase else {
            return;
        };
        let want = usize::try_from(request.length)
            .unwrap_or(usize::MAX)
            .saturating_sub(body.len());
        let take = want.min(c.buf.len());
        if take > 0 {
            c.since = now.as_millis();
        }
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
            Ok(()) if request.method == Method::Apply => {
                let name = String::from_utf8_lossy(&request.key).into_owned();
                self.ask_desire(id, request, Desire::Apply { name, text: body }, out);
            }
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
            if let Phase::Upload(_, token, _) = c.phase {
                self.tokens.remove(&token);
                out.asks.push((token, ClientOp::PutAbort));
            }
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

    /// Forgets `id`, giving back its room and its token; a stream of it with the store (a put
    /// in pieces, a get in parts, or a get not yet answered) is let go.
    fn forget(&mut self, id: ClientId, out: &mut Out) {
        let Some(c) = self.clients.remove(&id) else {
            return;
        };
        if c.room {
            self.rooms = self.rooms.saturating_sub(1);
        }
        let tokens: Vec<u64> = self
            .tokens
            .iter()
            .filter(|(_, owner)| **owner == id)
            .map(|(t, _)| *t)
            .collect();
        for token in tokens {
            self.tokens.remove(&token);
            match &c.phase {
                Phase::Upload(..) => out.asks.push((token, ClientOp::PutAbort)),
                Phase::Streaming(..) => out.asks.push((token, ClientOp::GetAbort)),
                Phase::Asked(r) if r.method == Method::Get => {
                    out.asks.push((token, ClientOp::GetAbort));
                }
                _ => {}
            }
        }
    }
}

/// When `c`'s phase runs out, in ms.
/// The address a request's `Host` names, if it names one (`10.0.0.1:8080`, `[fd00::1]:8080`,
/// or either without a port); `None` for a name or for no `Host`.
fn host_ip(head: &Head) -> Option<IpAddr> {
    let host = std::str::from_utf8(head.one("host").ok()??).ok()?.trim();
    if let Ok(at) = host.parse::<SocketAddr>() {
        return Some(at.ip());
    }
    let bare = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    bare.parse::<IpAddr>().ok()
}

fn deadline(c: &Client) -> Option<u64> {
    let limit = match c.phase {
        Phase::Idle => IDLE,
        Phase::Head => HEAD_TIME,
        Phase::Room(_) => ROOM_WAIT,
        Phase::Body(..) | Phase::Upload(..) => BODY_TIME,
        Phase::Writing | Phase::Streaming(..) => WRITE_TIME,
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
    // A refusal says why in the line, as it says why to the client: its error's message.
    if r.status >= 400
        && let Ok(body) = core::str::from_utf8(&r.body)
        && let Some((_, rest)) = body.split_once("<Message>")
        && let Some((why, _)) = rest.split_once("</Message>")
    {
        fields.push(("why", why.to_owned()));
    }
    if r.close {
        fields.push(("close", "yes".to_owned()));
    }
    out.effects.push(Effect::Print(event_line("http", &fields)));
}
