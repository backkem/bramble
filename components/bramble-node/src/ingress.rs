//! The layer 7 router (decision 0015): HTTP requests from clients, each sent on to a live replica
//! of the app its `Host` names, on any box, and the answer relayed back. No I/O: the host hands
//! this what the glue read, wrote and connected, and carries out the [`Effect`]s it returns.
//!
//! # One request
//!
//! ```text
//!  client ──head (and body)──▶ ingress ──pick──▶ connect to the replica ──request──▶
//!         ◀── answer head, then its bytes as they come, until the replica closes ◀──
//! ```
//!
//! - **The app** is what the `Host` field names: `web` and `web.home.arpa` (RFC 8375) are the app
//!   `web`, which must be an app name ([`Name`]). A `Host` of one label and
//!   `.local` is a **LAN name** (decision 0030): the app whose desired state gives that name, or
//!   whose name this box's front holds for it on the LAN (`noticeboard-2.local` after a conflict);
//!   a LAN name no app has is `404`. One label and `.localhost` is the app whose LAN name it is,
//!   else the app of that name (decision 0092). Case, port and the root's dot make no difference. Any other
//!   host, an IP address too, is `421`: a web site may point a name of its own at a box
//!   (DNS rebinding; decision 0015, addendum of 2026-12-21). An app no box publishes is `404`; one
//!   with no live replica now is `503`.
//! - **Who may** is asked of the access core for a request at the loopback's listener
//!   ([`Door::Loopback`], decision 0092): `invoke` on the app, with what the request says of the
//!   page that made it. A no is answered in the core's status and words, and each answer's line is
//!   written. The LAN's listener asks nothing yet (`spec/enforcement.md`, section 4).
//! - **The workbench's page** (decision 0096), on a box that has one and at the loopback's listener
//!   alone: `workbench.localhost`, which no app has then, and no other name: a cookie of `localhost` or `127.0.0.1` would go to
//!   whatever listens at another port there. Asked about as an app's (`invoke` on the service `workbench` of scope `system`), and
//!   with what the request shows, for it opens by the box's own key alone (decision 0127); then sent to the one device, once, without
//!   what it showed; a device that is not reached is answered for in words. A browser that came with a ticket
//!   is answered by the node itself: the cookie, and the way on. A refusal is a small page for a browser and words for a program.
//! - **The replica** is the next in turn of the app's live replicas (`Net::pick`): round
//!   robin per app on each box, over the replicas in key order, so a run replays and the shares
//!   are equal within one request; only those at this box's site while any of them is live and
//!   untried, and those at other sites after (decision 0034).
//! - **The request** is read whole (head, and a body framed by `Content-Length`) before it is
//!   sent on, with the hop-by-hop fields dropped and `x-forwarded-for` and `connection: close`
//!   added. The answer head is read whole, sent back with `x-bramble-replica` and
//!   `connection: close`, and the rest is relayed as it comes, one read at a time, the next
//!   asked only once the last is written to the client. One request per client connection.
//! - **A visitor who left** is known by the end of what it sends: it is read, and dropped, for as long as an answer is waited for
//!   or relayed, and its end lets go of the visitor and the replica at once. An answer that stands still, as an idle
//!   screen's, may write nothing for long, and what is written to a visitor who is gone may still be taken on the way, so
//!   writing tells too late or never. Whoever asks therefore keeps its side open until it has the answer, as
//!   browsers do.
//! - **Failures.** A replica that cannot be reached within [`CONNECT_TIME`] is left out for a
//!   while (`Net::eject`) and the next is tried, up to [`MAX_TRIES`] replicas: nothing was
//!   sent, so any request may be. Where no other is left to try, giving up early wins nothing: the last one, which on a box
//!   alone is the only one, is waited for until [`LAST_CONNECT_TIME`]. One that refuses the
//!   connection is not waited for. A replica that closes before any answer is left out too, but only
//!   an idempotent request (`GET`, `HEAD`, `PUT`, `DELETE`, `OPTIONS`) is sent again; others are
//!   `502`. A replica that answers `503` to such a request (decision 0018: a site whose store
//!   cannot give the page now) is not left out, but the request goes to the next live replica
//!   in turn, within the same [`MAX_TRIES`]; the last `503` is relayed as it is, with its
//!   `Retry-After`. An answer head that does not come within [`ANSWER_TIME`] is `504` (the replica may
//!   be alive and slow: it is not tried again). A replica that fails after its head was relayed
//!   cuts the client's connection short: the client sees fewer bytes than the answer said.
//!
//! # Bounds
//!
//! | what | bound | past it |
//! |---|---|---|
//! | client connections at once | [`MAX_CONNECTIONS`] | `503`, closed |
//! | of them, at the loopback's listener | [`MAX_LOOPBACK`] | `503`, closed |
//! | a request head | [`MAX_HEAD`] bytes, [`http::MAX_HEADERS`] fields | `400`, closed |
//! | a request body | [`MAX_BODY`] | `413` before it is read |
//! | `Transfer-Encoding`, `Upgrade`, `CONNECT` | none | `501` |
//! | a request head, from its first byte | [`HEAD_TIME`] | `408`, closed |
//! | a body, from the end of its head | [`BODY_TIME`] | `408`, closed |
//! | connecting to a replica while another is left to try | [`CONNECT_TIME`] | the next replica |
//! | connecting to the last one | [`LAST_CONNECT_TIME`] | `502` |
//! | an answer head, from the request's end | [`ANSWER_TIME`] | `504` |
//! | an answer head | [`MAX_HEAD`] bytes, 32 fields | `502` |
//! | nothing moving while an answer is relayed | [`RELAY_IDLE`] | both connections dropped |
//! | an answer's last bytes not taken | [`RELAY_IDLE`] | the client's connection dropped |
//!
//! So the router holds at most [`MAX_CONNECTIONS`] requests of at most 1 MiB and 8 KiB each, and
//! one read of [`RELAY_CHUNK`] per answer in flight.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use bramble_access::hook::{
    Ask, Core, Entry, Fact, Millis, Named, NamedId, Page, Point, Refusal, Shown, Via,
};
use bramble_appnet::Name;
use bramble_gossip::Time;
use bramble_http_wire::{Ending, Host, Picked};
use bramble_keys::NodeId;

use crate::clients::ClientId;
use crate::consumer::Request;
use crate::host::Effect;
use crate::http::{self, MAX_HEAD, Parsed, Response};
use crate::lines::event_line;
use crate::net::{Net, Pick};
use crate::workbench::{self, Workbench};

/// The bit that marks the router's connection ids, both its clients' and its replicas', apart
/// from the store interface's.
pub const INGRESS_BIT: ClientId = 1 << 62;
/// The most client connections at once.
pub const MAX_CONNECTIONS: usize = 64;
/// The most of them through the machine's own loopback: the rest is the LAN's, whatever a program on
/// the machine opens.
pub const MAX_LOOPBACK: usize = 32;
/// The largest request body.
pub const MAX_BODY: usize = 1 << 20;
/// How long a request head may take from its first byte, in ms.
pub const HEAD_TIME: u64 = 10_000;
/// How long a body may take from the end of its head, in ms.
pub const BODY_TIME: u64 = 30_000;
/// How long connecting to a replica may take while another is left to try, in ms.
pub const CONNECT_TIME: u64 = 300;
/// How long connecting to the last one may take, in ms: a phone that starts a browser beside its box was seen to take 571 and
/// 593 ms for a replica on itself.
pub const LAST_CONNECT_TIME: u64 = 3_000;
/// What the workbench's page says when the device is not reached: only started, or stopped by a
/// fault, after which the box runs on without it.
const NO_WORKBENCH: &str = "The workbench does not answer. If it stays so, it stopped by a fault: \
    start the box again. What your home holds is still on the box's disk.";
/// How long an answer head may take once the request is sent, in ms.
pub const ANSWER_TIME: u64 = 10_000;
/// How long an answer may stand still while it is relayed, in ms.
pub const RELAY_IDLE: u64 = 30_000;
/// The most replicas one request is tried on.
pub const MAX_TRIES: usize = 3;
/// The most bytes read from a replica at a time while relaying.
pub const RELAY_CHUNK: u32 = 64 * 1024;

/// A LAN name (`noticeboard.local`, decision 0030): the app that has it.
const LAN: Ending = Ending::Under("local");
/// A name on the machine itself (RFC 6761, section 6.3): the app whose LAN name it is, as under
/// `.local`, else the app of that name (decision 0092).
const LOCALHOST: Ending = Ending::Under("localhost");
/// The refusal of a label that is no app's name.
const NO_APP: (u16, &str) = (400, "the Host field names no app");
/// The names it takes, and no other: those two, and the app's own name alone or in a home's domain
/// (RFC 8375). None is a name a stranger can
/// have resolved to a box's address.
const NAMES: [Ending; 4] = [LAN, Ending::Bare, LOCALHOST, Ending::Under("home.arpa")];

/// Fields that belong to one connection, never sent on.
const HOP_BY_HOP: [&str; 6] = [
    "connection",
    "keep-alive",
    "proxy-connection",
    "te",
    "trailer",
    "upgrade",
];

/// Which of the router's listeners a client came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Door {
    /// The LAN's (config `ingress`), where a front brings its visitors too.
    Lan,
    /// The one a port of the machine's loopback leads to (config `ingress-loopback`, decision
    /// 0092): the machine's own browser and programs.
    Loopback,
}

/// The apps a request's host names, under each ending that the map gives names under.
pub(crate) trait AppNames {
    /// The app of `<label>.local`.
    fn local(&self, label: &str) -> Option<Name>;
    /// The app of `<label>.localhost`.
    fn localhost(&self, label: &str) -> Option<Name>;
}

impl AppNames for Net {
    fn local(&self, label: &str) -> Option<Name> {
        self.app_of_lan_name(label)
    }

    fn localhost(&self, label: &str) -> Option<Name> {
        self.app_of_localhost(label)
    }
}

/// What a request says of the page that made it, and what it shows, as the access core is told it.
#[derive(Default)]
struct Sender {
    shown: Vec<(String, Vec<u8>)>,
    target: String,
    host: Vec<u8>,
    origin: Option<Vec<u8>>,
    site: Option<Vec<u8>>,
    mode: Option<Vec<u8>>,
    dest: Option<Vec<u8>>,
}

impl Sender {
    fn of(h: &http::Head) -> Sender {
        let field = |name: &str| {
            let values: Vec<&[u8]> = h.all(name).collect();
            (!values.is_empty()).then(|| values.join(&b","[..]))
        };
        Sender {
            shown: (h.fields.iter())
                .filter(|(name, _)| Shown::takes(name))
                .cloned()
                .collect(),
            target: h.target.clone(),
            host: field("host").unwrap_or_default(),
            origin: field("origin"),
            site: field("sec-fetch-site"),
            mode: field("sec-fetch-mode"),
            dest: field("sec-fetch-dest"),
        }
    }

    fn shown(&self) -> Shown<'_> {
        Shown {
            fields: &self.shown,
            target: &self.target,
        }
    }

    fn page(&self) -> Page<'_> {
        Page {
            host: self.host.trim_ascii(),
            origin: self.origin.as_deref(),
            site: self.site.as_deref(),
            mode: self.mode.as_deref(),
            dest: self.dest.as_deref(),
        }
    }
}

/// Asks the access core whether the request `asked` through the machine's loopback may reach its
/// app, and writes the core's line; and what its browser is answered in the app's place, if it came with a ticket. The LAN's listener asks nothing yet (rung W8).
fn may_visit(cx: &mut Ctx<'_>, asked: &Asked) -> Result<Option<Entry>, (u16, String)> {
    let Some(core) = cx.core.as_deref_mut() else {
        return Err((503, "this box is in no mesh".to_owned()));
    };
    let resource = if asked.workbench {
        workbench::named("service", workbench::SERVICE)
    } else {
        Named {
            scope: Some("default"),
            kind: "service",
            id: NamedId::Text(asked.app.as_str()),
            subresource: None,
        }
    };
    let facts = [
        Fact::Via(Via::Loopback),
        Fact::Method(&asked.method),
        Fact::Page(asked.sender.page()),
        Fact::Shown(asked.sender.shown()),
    ];
    let answer = core.ask(
        cx.wall,
        &Ask {
            point: Point::Ingress,
            evidence: &[],
            handed: None,
            action: "invoke",
            resource,
            facts: &facts,
        },
    );
    if let Some(line) = answer.line() {
        cx.requests.push(Request::Print(line.to_owned()));
    }
    let refused = |r: Refusal| (r.status(), r.words().to_owned());
    let entry = answer.entry().cloned();
    let permit = answer.permit().map_err(refused)?;
    permit
        .spend("invoke", &resource, cx.wall)
        .map(|_| entry)
        .map_err(refused)
}

/// Whether who asked for this, the workbench's page, is to ask again by itself.
fn asks_again(cx: &Ctx<'_>, asked: &Asked) -> bool {
    let bench = cx.workbench.filter(|_| asked.workbench);
    bench.is_some_and(|bench| bench.asks_again(cx.now.as_millis()))
}

/// What the router asks of the host in one call: effects for the glue, and requests (lines,
/// mostly) served as the app network consumer's.
pub(crate) struct Ctx<'a> {
    pub(crate) now: Time,
    /// The box's wall clock, for what is asked of the access core.
    pub(crate) wall: Millis,
    /// The access core of the box's mesh, if it is in one.
    pub(crate) core: Option<&'a mut Core>,
    pub(crate) net: &'a mut Net,
    /// The box's workbench, if it has one (decision 0096).
    pub(crate) workbench: Option<&'a Workbench>,
    pub(crate) effects: Vec<Effect>,
    pub(crate) requests: Vec<Request>,
}

/// A request as read, and what became of it so far.
struct Asked {
    method: String,
    /// The app, or the workbench's name.
    app: Name,
    /// It is for the workbench's page, not for an app's replicas.
    workbench: bool,
    /// Its answer is read by a person: it takes a page.
    reads: bool,
    sender: Sender,
    /// The request as it goes to a replica: the rewritten head and the body.
    bytes: Vec<u8>,
    idempotent: bool,
    tried: Vec<(NodeId, Name)>,
    started: u64,
}

enum DownPhase {
    Head,
    /// Reading a body of `length` bytes.
    Body(Asked, usize),
    /// With replica connection `up`.
    Up(Asked, ClientId),
    /// The last of an answer is being written; then the connection closes.
    Answering,
}

struct Down {
    door: Door,
    remote: SocketAddr,
    buf: Vec<u8>,
    scanned: usize,
    phase: DownPhase,
    since: u64,
    /// Writes handed to the glue and not yet reported.
    writes: usize,
}

enum UpPhase {
    /// `last` once [`CONNECT_TIME`] is over and no other replica was left to try.
    Connecting { last: bool },
    /// The request is written (or being written); waiting for the answer head.
    Waiting,
    /// The answer head went to the client; its bytes follow.
    Relaying,
}

struct Up {
    down: ClientId,
    pick: Pick,
    phase: UpPhase,
    since: u64,
    buf: Vec<u8>,
    /// A read was asked and not yet reported.
    reading: bool,
}

/// Every connection of the layer 7 router.
#[derive(Default)]
pub(crate) struct Ingress {
    downs: BTreeMap<ClientId, Down>,
    ups: BTreeMap<ClientId, Up>,
    next: u64,
}

impl Ingress {
    fn id(&mut self) -> ClientId {
        self.next += 1;
        INGRESS_BIT | self.next
    }

    /// Whether `id` is one of the router's connections.
    pub(crate) fn owns(id: ClientId) -> bool {
        id & INGRESS_BIT != 0
    }

    /// A client connected from `remote` at `door`.
    pub(crate) fn accepted(
        &mut self,
        cx: &mut Ctx<'_>,
        door: Door,
        remote: SocketAddr,
    ) -> ClientId {
        let id = self.id();
        let ms = cx.now.as_millis();
        self.downs.insert(
            id,
            Down {
                door,
                remote,
                buf: Vec::new(),
                scanned: 0,
                phase: DownPhase::Head,
                since: ms,
                writes: 0,
            },
        );
        // The workbench is no visitor, nor a device beside it: what it opens to its node is asked of
        // the core.
        if (cx.workbench).is_some_and(|w| w.service_at(remote.ip()).is_some()) {
            let said = workbench::may_connect(
                cx.core.as_deref_mut(),
                cx.wall,
                remote.ip(),
                "service",
                workbench::INGRESS,
            );
            cx.requests.extend(said.line.map(Request::Print));
            if let Err((status, why)) = said.yes {
                self.answer(cx, id, status, &why, None);
                return id;
            }
        }
        let here = self.downs.values().filter(|d| d.door == Door::Loopback);
        if self.downs.len() > MAX_CONNECTIONS
            || (door == Door::Loopback && here.count() > MAX_LOOPBACK)
        {
            self.answer(cx, id, 503, "too many connections", None);
            return id;
        }
        cx.effects.push(Effect::ClientRead {
            client: id,
            max: MAX_HEAD as u32,
        });
        id
    }

    /// The glue read `bytes` from `id`.
    pub(crate) fn bytes(&mut self, cx: &mut Ctx<'_>, id: ClientId, bytes: &[u8]) {
        if let Some(d) = self.downs.get_mut(&id) {
            if matches!(d.phase, DownPhase::Up(..)) {
                // One request per connection: what else it says is nobody's, its end is.
                cx.effects.push(until_it_leaves(id));
                return;
            }
            d.buf.extend_from_slice(bytes);
            self.advance(cx, id);
        } else if let Some(u) = self.ups.get_mut(&id) {
            u.reading = false;
            match u.phase {
                UpPhase::Waiting => {
                    u.buf.extend_from_slice(bytes);
                    self.answer_head(cx, id);
                }
                UpPhase::Relaying => {
                    u.since = cx.now.as_millis();
                    let down = u.down;
                    if let Some(d) = self.downs.get_mut(&down) {
                        d.writes += 1;
                        cx.effects.push(Effect::ClientWrite {
                            client: down,
                            bytes: bytes.to_vec(),
                        });
                    }
                }
                UpPhase::Connecting { .. } => {}
            }
        }
    }

    /// `id` ended (its FIN), or reading it failed.
    pub(crate) fn eof(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        if let Some(d) = self.downs.get(&id) {
            // A client that is gone before its answer is whole: drop everything for it. What is left of a whole one is
            // written, or stands for [`RELAY_IDLE`].
            if !matches!(d.phase, DownPhase::Answering) {
                self.drop_down(cx, id);
            }
            return;
        }
        let Some(u) = self.ups.get_mut(&id) else {
            return;
        };
        u.reading = false;
        match u.phase {
            UpPhase::Relaying => {
                // The answer is over: close the client once it is written.
                let down = u.down;
                self.ups.remove(&id);
                cx.effects.push(Effect::ClientDrop { client: id });
                if let Some(d) = self.downs.get_mut(&down) {
                    d.phase = DownPhase::Answering;
                    d.since = cx.now.as_millis();
                    if d.writes == 0 {
                        self.downs.remove(&down);
                        cx.effects.push(Effect::ClientClose { client: down });
                    }
                }
            }
            UpPhase::Waiting | UpPhase::Connecting { .. } => {
                let empty = u.buf.is_empty();
                self.up_failed(cx, id, empty, "closed");
            }
        }
    }

    /// One write to `id` is done.
    pub(crate) fn written(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        let Some(d) = self.downs.get_mut(&id) else {
            return;
        };
        d.writes = d.writes.saturating_sub(1);
        if d.writes > 0 {
            return;
        }
        match &d.phase {
            DownPhase::Answering => {
                self.downs.remove(&id);
                cx.effects.push(Effect::ClientClose { client: id });
            }
            DownPhase::Up(_, up) => {
                // Relaying: the client took the last chunk; read the next.
                let up = *up;
                if let Some(u) = self.ups.get_mut(&up)
                    && matches!(u.phase, UpPhase::Relaying)
                    && !u.reading
                {
                    u.reading = true;
                    cx.effects.push(Effect::ClientRead {
                        client: up,
                        max: RELAY_CHUNK,
                    });
                }
            }
            _ => {}
        }
    }

    /// Writing to `id` failed: it is gone.
    pub(crate) fn gone(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        if self.downs.contains_key(&id) {
            self.drop_down(cx, id);
        } else if self.ups.contains_key(&id) {
            self.up_failed(cx, id, true, "write failed");
        }
    }

    /// The connection to a replica, `id`, is up: the request goes out.
    pub(crate) fn connected(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        let Some(u) = self.ups.get_mut(&id) else {
            return;
        };
        u.phase = UpPhase::Waiting;
        u.since = cx.now.as_millis();
        let bytes = match self.downs.get(&u.down).map(|d| &d.phase) {
            Some(DownPhase::Up(asked, _)) => asked.bytes.clone(),
            _ => return,
        };
        cx.effects.push(Effect::ClientWrite { client: id, bytes });
        u.reading = true;
        cx.effects.push(Effect::ClientRead {
            client: id,
            max: MAX_HEAD as u32,
        });
    }

    /// Connecting to `id` failed.
    pub(crate) fn connect_failed(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        if self.ups.contains_key(&id) {
            self.up_failed(cx, id, true, "connect failed");
        }
    }

    /// Time passed: what waited too long is answered or dropped.
    pub(crate) fn tick(&mut self, cx: &mut Ctx<'_>) {
        let ms = cx.now.as_millis();
        let downs: Vec<(ClientId, u64)> = self
            .downs
            .iter()
            .filter_map(|(id, d)| match d.phase {
                DownPhase::Head => Some((*id, d.since + HEAD_TIME)),
                DownPhase::Body(..) => Some((*id, d.since + BODY_TIME)),
                DownPhase::Answering => Some((*id, d.since + RELAY_IDLE)),
                DownPhase::Up(..) => None,
            })
            .collect();
        for (id, at) in downs {
            if ms < at {
                continue;
            }
            match self.downs.get(&id).map(|d| &d.phase) {
                // It does not take the end of its answer.
                Some(DownPhase::Answering) => self.drop_down(cx, id),
                _ => self.answer(cx, id, 408, "the request took too long", None),
            }
        }
        let slow: Vec<ClientId> = self
            .ups
            .iter()
            .filter(|(_, u)| matches!(u.phase, UpPhase::Connecting { last: false }))
            .filter(|(_, u)| ms >= u.since + CONNECT_TIME)
            .map(|(id, _)| *id)
            .collect();
        for id in slow {
            if self.another(cx, id) {
                self.up_failed(cx, id, true, "connect timed out");
            } else if let Some(u) = self.ups.get_mut(&id) {
                u.phase = UpPhase::Connecting { last: true };
            }
        }
        let ups: Vec<(ClientId, &'static str)> = self
            .ups
            .iter()
            .filter_map(|(id, u)| match u.phase {
                UpPhase::Connecting { last: true } if ms >= u.since + LAST_CONNECT_TIME => {
                    Some((*id, "connect timed out"))
                }
                UpPhase::Waiting if ms >= u.since + ANSWER_TIME => Some((*id, "no answer")),
                UpPhase::Relaying if ms >= u.since + RELAY_IDLE => Some((*id, "stalled")),
                _ => None,
            })
            .collect();
        for (id, why) in ups {
            match why {
                "connect timed out" => self.up_failed(cx, id, true, why),
                "no answer" => {
                    let Some(u) = self.ups.remove(&id) else {
                        continue;
                    };
                    cx.effects.push(Effect::ClientDrop { client: id });
                    let why = match self.downs.get(&u.down).map(|d| &d.phase) {
                        Some(DownPhase::Up(asked, _)) if asked.workbench => NO_WORKBENCH,
                        _ => "the replica did not answer",
                    };
                    self.answer(cx, u.down, 504, why, Some(&u.pick));
                }
                _ => {
                    if let Some(u) = self.ups.remove(&id) {
                        cx.effects.push(Effect::ClientDrop { client: id });
                        self.downs.remove(&u.down);
                        cx.effects.push(Effect::ClientDrop { client: u.down });
                    }
                }
            }
        }
    }

    /// When to call [`tick`](Self::tick).
    pub(crate) fn next_deadline(&self) -> Option<Time> {
        let downs = self.downs.values().filter_map(|d| match d.phase {
            DownPhase::Head => Some(d.since + HEAD_TIME),
            DownPhase::Body(..) => Some(d.since + BODY_TIME),
            DownPhase::Answering => Some(d.since + RELAY_IDLE),
            DownPhase::Up(..) => None,
        });
        let ups = self.ups.values().map(|u| {
            u.since
                + match u.phase {
                    UpPhase::Connecting { last: false } => CONNECT_TIME,
                    UpPhase::Connecting { last: true } => LAST_CONNECT_TIME,
                    UpPhase::Waiting => ANSWER_TIME,
                    UpPhase::Relaying => RELAY_IDLE,
                }
        });
        downs.chain(ups).min().map(Time::from_millis)
    }

    /// The node stops: every request is answered `503`, every replica connection dropped.
    pub(crate) fn stop(&mut self, cx: &mut Ctx<'_>) {
        for id in std::mem::take(&mut self.ups).into_keys() {
            cx.effects.push(Effect::ClientDrop { client: id });
        }
        let ids: Vec<ClientId> = self.downs.keys().copied().collect();
        for id in ids {
            self.answer(cx, id, 503, "the node stopped", None);
        }
    }

    // ---- Requests. ----

    /// Reads what `id`'s buffer holds as far as it goes.
    fn advance(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        let Some(d) = self.downs.get_mut(&id) else {
            return;
        };
        match &mut d.phase {
            DownPhase::Head => {
                let Some(end) = http::end_of_head(&d.buf, d.scanned) else {
                    d.scanned = d.buf.len();
                    if d.buf.len() >= MAX_HEAD {
                        self.answer(cx, id, 400, "the request head is too large", None);
                    } else {
                        let max = (MAX_HEAD - d.buf.len()) as u32;
                        cx.effects.push(Effect::ClientRead { client: id, max });
                    }
                    return;
                };
                let head_bytes: Vec<u8> = d.buf.drain(..end).collect();
                let remote = d.remote;
                let door = d.door;
                let workbench = cx.workbench.is_some() && door == Door::Loopback;
                let read = read_request(&head_bytes, remote, &*cx.net, workbench);
                match read {
                    Err((status, why)) => self.answer(cx, id, status, why, None),
                    Ok((mut asked, length, expect)) => {
                        asked.started = cx.now.as_millis();
                        if door == Door::Loopback {
                            match may_visit(cx, &asked) {
                                Ok(None) => {}
                                Ok(Some(entry)) => return self.enters(cx, id, &asked, &entry),
                                Err((status, why)) => {
                                    return self.answer_for(cx, id, status, &why, &asked, None);
                                }
                            }
                        }
                        if !asked.workbench && !cx.net.knows(&asked.app) {
                            self.answer_for(cx, id, 404, "no such app", &asked, None);
                            return;
                        }
                        let Some(d) = self.downs.get_mut(&id) else {
                            return;
                        };
                        d.since = cx.now.as_millis();
                        if expect && d.buf.len() < length {
                            d.writes += 1;
                            cx.effects.push(Effect::ClientWrite {
                                client: id,
                                bytes: http::CONTINUE.to_vec(),
                            });
                        }
                        d.phase = DownPhase::Body(asked, length);
                        self.advance(cx, id);
                    }
                }
            }
            DownPhase::Body(_, length) => {
                let length = *length;
                if d.buf.len() < length {
                    let max = (length - d.buf.len()).min(64 * 1024) as u32;
                    cx.effects.push(Effect::ClientRead { client: id, max });
                    return;
                }
                let body: Vec<u8> = d.buf.drain(..length).collect();
                let DownPhase::Body(mut asked, _) =
                    std::mem::replace(&mut d.phase, DownPhase::Answering)
                else {
                    return;
                };
                asked.bytes.extend_from_slice(&body);
                cx.effects.push(until_it_leaves(id));
                self.try_next(cx, id, asked);
            }
            _ => {}
        }
    }

    /// Sends `asked` to the next replica in turn, or answers that there is none.
    fn try_next(&mut self, cx: &mut Ctx<'_>, down: ClientId, asked: Asked) {
        let bench = cx.workbench.filter(|_| asked.workbench);
        if let Some(why) = bench.and_then(Workbench::not_yet) {
            self.answer_for(cx, down, 503, &why, &asked, None);
            return;
        }
        let pick = if asked.workbench {
            // One device, tried once.
            asked.tried.is_empty().then(|| Pick {
                owner: cx.net.node(),
                replica: asked.app.clone(),
                to: Workbench::page(),
            })
        } else if asked.tried.len() >= MAX_TRIES {
            None
        } else {
            cx.net.pick(cx.now, &asked.app, &asked.tried)
        };
        let Some(pick) = pick else {
            let (status, why) = if asked.workbench {
                (502, NO_WORKBENCH)
            } else if asked.tried.is_empty() {
                (503, "no live replica")
            } else {
                (502, "no replica could be reached")
            };
            self.answer_for(cx, down, status, why, &asked, None);
            return;
        };
        self.send(cx, down, asked, pick);
    }

    /// Connects to the replica `pick` for `asked`, the request of client `down`.
    fn send(&mut self, cx: &mut Ctx<'_>, down: ClientId, asked: Asked, pick: Pick) {
        let up = self.id();
        // From the system address, if the box has one: a replica at another site answers it
        // over the tunnels, where the box's LAN address would mean a box on that site's LAN.
        let from = cx
            .net
            .system_address()
            .filter(|_| pick.to.is_ipv6())
            .map(|a| SocketAddr::new(a.into(), 0));
        cx.effects.push(Effect::ClientConnect {
            client: up,
            to: pick.to,
            from,
            watched: false,
        });
        self.ups.insert(
            up,
            Up {
                down,
                pick,
                phase: UpPhase::Connecting { last: false },
                since: cx.now.as_millis(),
                buf: Vec::new(),
                reading: false,
            },
        );
        if let Some(d) = self.downs.get_mut(&down) {
            d.phase = DownPhase::Up(asked, up);
        }
    }

    /// Whether the request on replica connection `up` has another replica to go to, should this one fail.
    fn another(&self, cx: &Ctx<'_>, up: ClientId) -> bool {
        let Some(u) = self.ups.get(&up) else {
            return false;
        };
        let Some(DownPhase::Up(asked, _)) = self.downs.get(&u.down).map(|d| &d.phase) else {
            return false;
        };
        if asked.workbench || asked.tried.len() + 1 >= MAX_TRIES {
            return false;
        }
        let mut tried = asked.tried.clone();
        tried.push((u.pick.owner, u.pick.replica.clone()));
        !cx.net.picks(cx.now, &asked.app, &tried).is_empty()
    }

    /// The replica connection `up` failed before an answer head: `untouched` if it sent
    /// nothing. The replica is left out for a while, and the request tried again if it may be.
    fn up_failed(&mut self, cx: &mut Ctx<'_>, up: ClientId, untouched: bool, why: &str) {
        let Some(u) = self.ups.remove(&up) else {
            return;
        };
        cx.effects.push(Effect::ClientDrop { client: up });
        let Some(d) = self.downs.get_mut(&u.down) else {
            return;
        };
        let DownPhase::Up(mut asked, _) = std::mem::replace(&mut d.phase, DownPhase::Answering)
        else {
            return;
        };
        if !asked.workbench {
            let more = cx
                .net
                .eject(cx.now, &asked.app, u.pick.owner, &u.pick.replica);
            cx.requests.extend(more);
        }
        cx.requests.push(Request::Print(event_line(
            "ingress-retry",
            &[
                ("app", asked.app.to_string()),
                ("replica", u.pick.replica.to_string()),
                ("owner", u.pick.owner.to_string()),
                ("reason", why.to_owned()),
            ],
        )));
        asked.tried.push((u.pick.owner, u.pick.replica.clone()));
        let sent = !matches!(u.phase, UpPhase::Connecting { .. });
        if sent && !(untouched && asked.idempotent) {
            self.answer_for(cx, u.down, 502, "the replica failed", &asked, Some(&u.pick));
            return;
        }
        self.try_next(cx, u.down, asked);
    }

    /// Reads the answer head from replica connection `up`, and sends it on once it is whole.
    fn answer_head(&mut self, cx: &mut Ctx<'_>, up: ClientId) {
        let Some(u) = self.ups.get_mut(&up) else {
            return;
        };
        let parsed = {
            let mut fields = [httparse::EMPTY_HEADER; http::MAX_HEADERS];
            let mut r = httparse::Response::new(&mut fields);
            match r.parse(&u.buf) {
                Ok(httparse::Status::Complete(len)) => Some(Ok((
                    len,
                    r.code.unwrap_or(0),
                    r.reason.unwrap_or("").to_owned(),
                    r.headers
                        .iter()
                        .map(|h| (h.name.to_owned(), h.value.to_vec()))
                        .collect::<Vec<_>>(),
                ))),
                Ok(httparse::Status::Partial) if u.buf.len() < MAX_HEAD => None,
                _ => Some(Err(())),
            }
        };
        let Some(parsed) = parsed else {
            u.reading = true;
            cx.effects.push(Effect::ClientRead {
                client: up,
                max: (MAX_HEAD - u.buf.len()) as u32,
            });
            return;
        };
        let Ok((len, code, reason, fields)) = parsed else {
            let Some(u) = self.ups.remove(&up) else {
                return;
            };
            cx.effects.push(Effect::ClientDrop { client: up });
            self.answer(
                cx,
                u.down,
                502,
                "the replica's answer is malformed",
                Some(&u.pick),
            );
            return;
        };
        // 1xx answers are not passed on: the router read the whole body already.
        if (100..200).contains(&code) {
            u.buf.drain(..len);
            self.answer_head(cx, up);
            return;
        }
        if code == 503 && self.elsewhere(cx, up) {
            return;
        }
        let Some(u) = self.ups.get_mut(&up) else {
            return;
        };
        let rest: Vec<u8> = u.buf.drain(len..).collect();
        u.buf.clear();
        u.phase = UpPhase::Relaying;
        u.since = cx.now.as_millis();
        let pick = u.pick.clone();
        let down = u.down;
        let mut head = format!("HTTP/1.1 {code} {reason}\r\n").into_bytes();
        for (name, value) in &fields {
            if HOP_BY_HOP.iter().any(|h| name.eq_ignore_ascii_case(h)) {
                continue;
            }
            head.extend_from_slice(name.as_bytes());
            head.extend_from_slice(b": ");
            head.extend_from_slice(value);
            head.extend_from_slice(b"\r\n");
        }
        head.extend_from_slice(format!("x-bramble-replica: {}\r\n", pick.replica).as_bytes());
        head.extend_from_slice(b"connection: close\r\n\r\n");
        head.extend_from_slice(&rest);
        let Some(d) = self.downs.get_mut(&down) else {
            self.ups.remove(&up);
            cx.effects.push(Effect::ClientDrop { client: up });
            return;
        };
        if let DownPhase::Up(asked, _) = &d.phase {
            cx.requests.push(Request::Print(request_line(
                d.remote,
                asked,
                code,
                Some(&pick),
                cx.now.as_millis(),
                None,
            )));
        }
        d.writes += 1;
        cx.effects.push(Effect::ClientWrite {
            client: down,
            bytes: head,
        });
    }

    /// The replica on `up` answered `503`: the request goes to another live replica instead, if
    /// it may be sent again and one is left within [`MAX_TRIES`]. The replica is not left out:
    /// a `503` may concern one request (an object its store cannot give now), not the replica.
    /// False if the `503` is to be relayed.
    fn elsewhere(&mut self, cx: &mut Ctx<'_>, up: ClientId) -> bool {
        let Some(u) = self.ups.get(&up) else {
            return false;
        };
        let (down, pick) = (u.down, u.pick.clone());
        let Some(DownPhase::Up(asked, _)) = self.downs.get(&down).map(|d| &d.phase) else {
            return false;
        };
        if asked.workbench || !asked.idempotent || asked.tried.len() + 1 >= MAX_TRIES {
            return false;
        }
        let mut tried = asked.tried.clone();
        tried.push((pick.owner, pick.replica.clone()));
        let Some(next) = cx.net.pick(cx.now, &asked.app, &tried) else {
            return false;
        };
        self.ups.remove(&up);
        cx.effects.push(Effect::ClientDrop { client: up });
        let Some(d) = self.downs.get_mut(&down) else {
            return true;
        };
        let DownPhase::Up(mut asked, _) = std::mem::replace(&mut d.phase, DownPhase::Answering)
        else {
            return true;
        };
        cx.requests.push(Request::Print(event_line(
            "ingress-retry",
            &[
                ("app", asked.app.to_string()),
                ("replica", pick.replica.to_string()),
                ("owner", pick.owner.to_string()),
                ("reason", "503".to_owned()),
            ],
        )));
        asked.tried = tried;
        self.send(cx, down, asked, next);
        true
    }

    /// Answers `id` with the router's own `status` and closes it; `pick` names the replica
    /// involved, if one was.
    fn answer(
        &mut self,
        cx: &mut Ctx<'_>,
        id: ClientId,
        status: u16,
        why: &str,
        pick: Option<&Pick>,
    ) {
        let Some(d) = self.downs.get_mut(&id) else {
            return;
        };
        let mut again = false;
        let line = match &d.phase {
            DownPhase::Body(asked, _) | DownPhase::Up(asked, _) => {
                again = asks_again(cx, asked);
                request_line(d.remote, asked, status, pick, cx.now.as_millis(), Some(why))
            }
            _ => event_line(
                "ingress",
                &[
                    ("client", d.remote.to_string()),
                    ("status", status.to_string()),
                    ("reason", why.to_owned()),
                ],
            ),
        };
        cx.requests.push(Request::Print(line));
        self.respond(cx, id, status, why, false, refresh(again, status));
    }

    /// [`answer`](Self::answer) for a request already read.
    fn answer_for(
        &mut self,
        cx: &mut Ctx<'_>,
        id: ClientId,
        status: u16,
        why: &str,
        asked: &Asked,
        pick: Option<&Pick>,
    ) {
        if let Some(d) = self.downs.get(&id) {
            let line = request_line(d.remote, asked, status, pick, cx.now.as_millis(), Some(why));
            cx.requests.push(Request::Print(line));
        }
        let more = refresh(asks_again(cx, asked), status);
        let page = asked.workbench && asked.reads && status == 403;
        self.respond(cx, id, status, why, page, more);
    }

    /// Answers a browser that opened the workbench by a ticket: with the cookie, and the way to the page without it.
    fn enters(&mut self, cx: &mut Ctx<'_>, id: ClientId, asked: &Asked, entry: &Entry) {
        if let Some(d) = self.downs.get(&id) {
            let line = request_line(d.remote, asked, 200, None, cx.now.as_millis(), None);
            cx.requests.push(Request::Print(line));
        }
        let fields = vec![
            ("Set-Cookie", entry.cookie.clone()),
            ("Refresh", format!("0; url={}", entry.to)),
            ("Referrer-Policy", "no-referrer".to_owned()),
        ];
        self.respond(cx, id, 200, "The workbench opens.", true, fields);
    }

    /// `page`: as a small page, for a person.
    fn respond(
        &mut self,
        cx: &mut Ctx<'_>,
        id: ClientId,
        status: u16,
        why: &str,
        page: bool,
        more: Vec<(&'static str, String)>,
    ) {
        let Some(d) = self.downs.get_mut(&id) else {
            return;
        };
        if let DownPhase::Up(_, up) = d.phase
            && self.ups.remove(&up).is_some()
        {
            cx.effects.push(Effect::ClientDrop { client: up });
        }
        let Some(d) = self.downs.get_mut(&id) else {
            return;
        };
        let (kind, body) = match page {
            true => ("text/html; charset=utf-8", as_page(why)),
            false => ("text/plain", format!("{why}\n")),
        };
        let mut fields = vec![("Content-Type", kind.to_owned())];
        if page {
            fields.push(("Cache-Control", "no-store".to_owned()));
        }
        fields.extend(more);
        let mut r = Response::new(status, fields, body.into_bytes());
        r.close = true;
        d.phase = DownPhase::Answering;
        d.since = cx.now.as_millis();
        d.writes += 1;
        cx.effects.push(Effect::ClientWrite {
            client: id,
            bytes: r.encode(),
        });
    }

    fn drop_down(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        if let Some(d) = self.downs.remove(&id) {
            if let DownPhase::Up(_, up) = d.phase
                && self.ups.remove(&up).is_some()
            {
                cx.effects.push(Effect::ClientDrop { client: up });
            }
            cx.effects.push(Effect::ClientDrop { client: id });
        }
    }
}

/// `again`: a page that shows this asks once more by itself, if what it asked for was not there.
fn refresh(again: bool, status: u16) -> Vec<(&'static str, String)> {
    let field = (again && status > 500).then(|| ("Refresh", "2".to_owned()));
    field.into_iter().collect()
}

/// These words as a page, readable on a phone too.
fn as_page(words: &str) -> String {
    let words = words.replace('&', "&amp;").replace('<', "&lt;");
    format!(
        "<!doctype html><meta charset=utf-8><meta name=viewport content=\"width=device-width\"><title>Bramble</title>\
         <body style=\"font:1rem/1.6 system-ui,sans-serif;max-width:34rem;margin:3rem auto;padding:0 1rem\"><p>{words}\n"
    )
}

/// A read of a client whose request is whole: nothing is wanted of it but its end.
fn until_it_leaves(client: ClientId) -> Effect {
    Effect::ClientRead {
        client,
        max: MAX_HEAD as u32,
    }
}

/// What a request head asks: the request to send on, its body's length, and whether the client
/// waits for `100 Continue`; or the status and reason it is refused with. `workbench`: it came where
/// a workbench's page is opened, and the box has one.
fn read_request(
    head: &[u8],
    remote: SocketAddr,
    names: &dyn AppNames,
    workbench: bool,
) -> Result<(Asked, usize, bool), (u16, &'static str)> {
    let h = match http::parse(head) {
        Parsed::Complete(h, _) => h,
        Parsed::TooManyFields => return Err((400, "too many header fields")),
        Parsed::Invalid(why) => return Err((400, why)),
    };
    if h.method == "CONNECT" || h.one("upgrade").ok().flatten().is_some() {
        return Err((501, "not a request this router forwards"));
    }
    if h.one("transfer-encoding").ok().flatten().is_some() {
        return Err((
            501,
            "Transfer-Encoding is not supported; send Content-Length",
        ));
    }
    let Ok(host) = Host::read(h.all("host")) else {
        return Err((400, "one Host field names the app"));
    };
    let host = host.without_root();
    let picked = host.pick(&NAMES);
    let workbench = workbench && picked == Picked::Label(workbench::SERVICE, LOCALHOST);
    let app = match picked {
        _ if workbench => Name::new(workbench::SERVICE).ok_or(NO_APP)?,
        Picked::Label(name, LAN) => names.local(name).ok_or((404, "no app has this LAN name"))?,
        Picked::Label(name, LOCALHOST) => names.localhost(name).ok_or(NO_APP)?,
        Picked::Label(name, _) => Name::new(name).ok_or(NO_APP)?,
        _ => return Err((421, "not a name this box serves")),
    };
    let length = match h.one("content-length") {
        Ok(None) => 0,
        Ok(Some(v)) => match std::str::from_utf8(v)
            .ok()
            .and_then(|v| v.trim().parse().ok())
        {
            Some(n) => n,
            None => return Err((400, "a Content-Length that is no number")),
        },
        Err(_) => return Err((400, "more than one Content-Length")),
    };
    if length > MAX_BODY {
        return Err((413, "the body is larger than 1 MiB"));
    }
    let expect = h.has_token("expect", "100-continue");
    let mut bytes = format!("{} {} HTTP/1.1\r\n", h.method, h.target).into_bytes();
    for (name, value) in &h.fields {
        if HOP_BY_HOP.contains(&name.as_str()) || name == "expect" || name == "x-forwarded-for" {
            continue;
        }
        // What opens the workbench is not for what runs there.
        if workbench && Shown::takes(name) {
            continue;
        }
        bytes.extend_from_slice(name.as_bytes());
        bytes.extend_from_slice(b": ");
        bytes.extend_from_slice(value);
        bytes.extend_from_slice(b"\r\n");
    }
    bytes.extend_from_slice(format!("x-forwarded-for: {}\r\n", remote.ip()).as_bytes());
    bytes.extend_from_slice(b"connection: close\r\n\r\n");
    let idempotent = matches!(
        h.method.as_str(),
        "GET" | "HEAD" | "PUT" | "DELETE" | "OPTIONS"
    );
    let mut accepts = h.all("accept");
    let reads = accepts.any(|v| v.windows(9).any(|w| w == b"text/html"));
    drop(accepts);
    Ok((
        Asked {
            reads,
            sender: Sender::of(&h),
            method: h.method,
            app,
            workbench,
            bytes,
            idempotent,
            tried: Vec::new(),
            started: 0,
        },
        length,
        expect,
    ))
}

/// One line per request answered: `ingress client=… app=… method=… status=… replica=… owner=…
/// tries=… elapsed-ms=…`.
fn request_line(
    remote: SocketAddr,
    asked: &Asked,
    status: u16,
    pick: Option<&Pick>,
    now: u64,
    reason: Option<&str>,
) -> String {
    let mut fields = vec![
        ("client", remote.to_string()),
        ("app", asked.app.to_string()),
        ("method", asked.method.clone()),
        ("status", status.to_string()),
    ];
    if let Some(p) = pick {
        fields.push(("replica", p.replica.to_string()));
        fields.push(("owner", p.owner.to_string()));
    }
    let tries = asked.tried.len() + usize::from(pick.is_some() && status < 500);
    fields.push(("tries", tries.to_string()));
    fields.push(("elapsed-ms", now.saturating_sub(asked.started).to_string()));
    if let Some(why) = reason {
        fields.push(("reason", why.replace(' ', "-")));
    }
    event_line("ingress", &fields)
}

#[cfg(test)]
mod tests;
