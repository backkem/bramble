//! The layer 7 router's out side (decision 0067, sections 13.4 and 13.5): a forward proxy for the
//! box's own devices. No I/O: the host hands this what the glue read, wrote and connected, and
//! carries out the [`Effect`]s it returns.
//!
//! ```text
//!  device ──absolute form──▶ out side ──rules──▶ the box's HTTP edge device ──▶ the world
//!   (169.254.1.x)            169.254.1.1:3128    (or 502: the box has none)
//!         ◀── the answer, whole, without `bramble-refused` ◀──
//! ```
//!
//! - **Who may ask.** It listens on the node's address on its system segment, in the IPv4
//!   link-local range (RFC 3927), which no router forwards and the box's router does not carry:
//!   only a device on that segment reaches it. A connection from any other address is refused.
//! - **One request per connection**, in absolute form (`GET https://relay.example/v1/info
//!   HTTP/1.1`), or a WebSocket's handshake in absolute form. It is held to the rules: an
//!   allow-list of a requesting device (by its address), a scheme, a host and port and a path
//!   prefix. A request no rule names is answered `403` with `bramble-refused: not allowed`.
//! - **Allowed**, it goes to the box's HTTP edge device, still in absolute form, with the fields
//!   that belong to one connection left out; a box with no edge device answers `502`. The answer
//!   is read whole and passed back with its framing written anew, the fields that belong to one
//!   connection and **every `bramble-refused` left out**: that field is the box's own, and no
//!   answer from outside can forge it.
//! - **A WebSocket** is opened hop by hop: its handshake goes on with a key of the node's, the
//!   edge's `101` is checked, and the device gets a `101` for its own key. Then the messages are
//!   relayed both ways one at a time, each read only once the last is written: the device's
//!   unmasked, the edge's masked anew. Pings are answered on their hop; a close is passed on and
//!   ends both.
//! - **Its three endpoints for the meeting device** (decision 0067, sections 12.2 and 11.12;
//!   `docs/protocol.md`): a request for the out side itself, in origin form or with its own
//!   address as the authority. `GET /contact` answers the node's contact (`200`, text), or `404`
//!   if it has none; `POST /contact` with a contact's text in the body is the node's `contact`
//!   command (`202`; `400` for a text that is not a contact). `GET /held` answers the objects
//!   this box holds on its disk (`200`, text: one hash of 64 lower-case hex digits per line,
//!   ascending, at most [`MAX_HELD`]): a stopgap, for a box that is a place of one box to say
//!   what it holds to the tabs it meets, until the store's holders confirm each other (section
//!   11.11). Nothing else (`404`).
//!
//! # Bounds (13.4)
//!
//! | what | bound | past it |
//! |---|---|---|
//! | exchanges at once, WebSockets included | [`MAX_AT_ONCE`] | `503`, closed |
//! | a request head | 8 KiB, 64 fields | `400`, closed |
//! | a request body (`Content-Length`) | 64 KiB | `413` before it is read |
//! | an answer's head; body | 8 KiB, 64 fields; 1 MiB, read whole | `502` |
//! | a WebSocket message, either way | 64 KiB | closed both ways with `1009` |
//! | a request, from its first byte; an answer, from the request's end | [`HEAD_TIME`]; [`ANSWER_TIME`] | `408`; `504` |
//! | a WebSocket with nothing either way | [`SOCKET_IDLE`] | closed both ways with `1001` |
//!
//! # Lines (13.5)
//!
//! One per request out on the node's journal; never a path, a query, a field or a body:
//! `http-out device=<a> method=<m> target=<scheme>://<host>:<port> status=<n> bytes=<in>/<out>
//! ms=<n>`, or `refused=<words>` in place of the status and what follows; `ws-out device=<a>
//! target=... status=<n>` when a WebSocket's handshake is answered, and `ws-out device=<a>
//! closed=<code> messages=<in>/<out>` when it ends. The two endpoints print `node-contact
//! device=<a> asked=<read|write> status=<n>`.

use std::collections::BTreeMap;
use std::fmt;
use std::net::{IpAddr, SocketAddr, SocketAddrV4};

use bramble_gossip::Time;
use bramble_http_wire::{
    self as wire, Answer, Asked, Received, Receiver, RequestTarget, Scheme, Target, bounds,
};

use bramble_store::ObjectHash;

use crate::clients::ClientId;
use crate::host::Effect;
use crate::lines::event_line;

/// The bit that marks the out side's connection ids, both its devices' and the edge's.
pub const FORWARD_BIT: ClientId = 1 << 60;
/// The port it listens on.
pub const PORT: u16 = 3128;
/// The most exchanges at once.
pub const MAX_AT_ONCE: usize = 16;
/// How long a request may take from its first byte to the end of its body, in ms.
pub const HEAD_TIME: u64 = 10_000;
/// How long an answer may take from the end of its request, in ms; also how long a connection
/// that is being closed waits for its last writes.
pub const ANSWER_TIME: u64 = 30_000;
/// How long a WebSocket may carry nothing either way, in ms.
pub const SOCKET_IDLE: u64 = 120_000;
/// The largest contact text taken.
pub const CONTACT_BODY: usize = 512;
/// The most hashes `GET /held` answers: what a door's `held` line carries (`bramble-door`'s
/// `MAX_HELD`). A box that holds more says the first of them, an undercount.
pub const MAX_HELD: usize = 1_000;
/// The field of a refusal by the box's rules.
pub const REFUSED: &str = "bramble-refused";

/// Fields of an answer that belong to its connection or its framing: never passed back.
const ANSWER_OWN: [&str; 9] = [
    "connection",
    "keep-alive",
    "proxy-connection",
    "transfer-encoding",
    "content-length",
    "trailer",
    "upgrade",
    "te",
    REFUSED,
];

/// One rule of the allow-list: a device may ask for this scheme, host and port, under this path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    /// The requesting device's address on the system segment.
    pub device: IpAddr,
    /// The scheme.
    pub scheme: Scheme,
    /// The host, in lower case.
    pub host: String,
    /// The port.
    pub port: u16,
    /// The path prefix, from its `/`.
    pub prefix: String,
}

impl Rule {
    /// `<device address> <scheme>://<host>[:<port>][<path prefix>]`, as config `meeting` gives
    /// the device and the relay (the whole of its paths: `/`).
    pub fn parse(text: &str) -> Option<Rule> {
        let (device, url) = text.trim().split_once(' ')?;
        let device: IpAddr = device.parse().ok()?;
        let target = Target::parse(url.trim()).ok()?;
        if target.path_and_query.contains('?') {
            return None;
        }
        Some(Rule {
            device,
            scheme: target.scheme,
            host: target.host(),
            port: target.port(),
            prefix: target.path_and_query,
        })
    }

    fn allows(&self, device: IpAddr, target: &Target) -> bool {
        self.device == device
            && self.scheme == target.scheme
            && self.host == target.host()
            && self.port == target.port()
            && target.path_and_query.starts_with(&self.prefix)
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {}://{}:{}{}",
            self.device,
            self.scheme.as_str(),
            self.host,
            self.port,
            self.prefix
        )
    }
}

/// Whether a relay may be reached with `scheme` at `host`: `https:` anywhere, plain `http:` only at
/// a loopback host (`localhost`, `127.0.0.0/8`, `[::1]`), as the meeting (`bramble-meeting`'s
/// relay rule) and the page's build allow it. A tab's edge reaches such a relay through the
/// browser's own `fetch` (a check's relay on the machine); a box's edge device reaches nothing
/// there but itself.
pub(crate) fn relay_scheme_allowed(scheme: Scheme, host: &str) -> bool {
    match scheme {
        Scheme::Https => true,
        Scheme::Http => {
            host == "localhost"
                || host == "[::1]"
                || host
                    .parse::<std::net::Ipv4Addr>()
                    .is_ok_and(|a| a.is_loopback())
        }
        _ => false,
    }
}

/// Whether `ip` is on the system segment's range: IPv4 link-local, 169.254.0.0/16.
pub fn on_system_segment(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v4) if v4.is_link_local())
}

/// What the out side is given at the node's boot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    /// Where it listens: the node's address on its system segment.
    pub listen: SocketAddrV4,
    /// The box's HTTP edge device, if it has one.
    pub edge: Option<SocketAddr>,
    /// The allow-list.
    pub rules: Vec<Rule>,
}

/// What the out side asks of the host in one call.
pub(crate) struct Ctx<'a> {
    pub(crate) now: Time,
    /// The node's contact, if it has one: what `GET /contact` answers.
    pub(crate) contact: Option<String>,
    /// What `GET /held` answers: the hashes of the objects this box holds, ascending, at most
    /// [`MAX_HELD`]; asked only when that endpoint is.
    pub(crate) held: &'a dyn Fn() -> Vec<ObjectHash>,
    /// Random bytes: WebSocket keys and masks.
    pub(crate) random: &'a mut dyn FnMut(&mut [u8]),
    pub(crate) effects: Vec<Effect>,
    /// Command lines for the host to run as the owner's: only `contact <text>`.
    pub(crate) commands: Vec<String>,
}

impl Ctx<'_> {
    fn ms(&self) -> u64 {
        self.now.as_millis()
    }

    fn print(&mut self, kind: &str, fields: &[(&str, String)]) {
        self.effects.push(Effect::Print(event_line(kind, fields)));
    }

    fn mask(&mut self) -> [u8; 4] {
        let mut m = [0; 4];
        (self.random)(&mut m);
        m
    }
}

/// A request read, on its way out.
struct Out {
    method: String,
    target: Target,
    fields: Vec<(String, Vec<u8>)>,
    body: Vec<u8>,
    /// For a WebSocket: the device's key as sent, the subprotocols offered, the node's own key
    /// for the next hop.
    socket: Option<(String, Vec<String>, [u8; 16])>,
}

impl Out {
    /// `scheme://host:port`, for the lines.
    fn shown(&self) -> String {
        format!(
            "{}://{}:{}",
            self.target.scheme.as_str(),
            self.target.host(),
            self.target.port()
        )
    }
}

struct Socket {
    from_device: Receiver,
    from_edge: Receiver,
    /// Messages to the device, and from it.
    into: u32,
    out: u32,
    shown: String,
}

enum Phase {
    /// Reading the request head.
    Head,
    /// Reading a body of this many bytes.
    Body(Out, usize),
    /// Connecting to the edge device.
    Connecting(Out),
    /// The request is written; reading the answer.
    Waiting(Out, Vec<u8>),
    /// A WebSocket, relayed.
    Socket(Socket),
    /// Last writes, then both ends closed.
    Closing,
}

struct Exchange {
    device: IpAddr,
    buf: Vec<u8>,
    phase: Phase,
    /// When the phase's clock started: the request's first byte, its end, the last message.
    since: u64,
    started: u64,
    up: Option<ClientId>,
    down_writes: usize,
    up_writes: usize,
    reading_down: bool,
    reading_up: bool,
}

/// Every exchange of the out side.
pub(crate) struct Forward {
    setup: Setup,
    exchanges: BTreeMap<ClientId, Exchange>,
    /// The edge's connections, by the device's.
    ups: BTreeMap<ClientId, ClientId>,
    next: u64,
}

impl Forward {
    pub(crate) fn new(setup: Setup) -> Forward {
        Forward {
            setup,
            exchanges: BTreeMap::new(),
            ups: BTreeMap::new(),
            next: 0,
        }
    }

    /// Whether `id` is one of the out side's connections.
    pub(crate) fn owns(id: ClientId) -> bool {
        id & FORWARD_BIT != 0
    }

    fn id(&mut self) -> ClientId {
        self.next += 1;
        FORWARD_BIT | self.next
    }

    /// A device connected from `remote`. Returns the node's name for the connection.
    pub(crate) fn accepted(&mut self, cx: &mut Ctx<'_>, remote: SocketAddr) -> ClientId {
        let id = self.id();
        let ms = cx.ms();
        self.exchanges.insert(
            id,
            Exchange {
                device: remote.ip(),
                buf: Vec::new(),
                phase: Phase::Head,
                since: ms,
                started: ms,
                up: None,
                down_writes: 0,
                up_writes: 0,
                reading_down: false,
                reading_up: false,
            },
        );
        if !on_system_segment(remote.ip()) {
            cx.print(
                "http-out",
                &[
                    ("device", remote.ip().to_string()),
                    ("refused", "not on the system segment".to_owned()),
                ],
            );
            self.answer(cx, id, 403, Some("not on the system segment"), b"");
        } else if self.exchanges.len() > MAX_AT_ONCE {
            self.local(cx, id, 503, "too many at once");
        } else {
            self.read_down(cx, id);
        }
        id
    }

    /// The glue read `bytes` from `id`.
    pub(crate) fn bytes(&mut self, cx: &mut Ctx<'_>, id: ClientId, bytes: &[u8]) {
        if let Some(down) = self.ups.get(&id).copied() {
            let Some(x) = self.exchanges.get_mut(&down) else {
                return;
            };
            x.reading_up = false;
            match &mut x.phase {
                Phase::Waiting(_, buf) => {
                    buf.extend_from_slice(bytes);
                    self.answered(cx, down, false);
                }
                Phase::Socket(s) => {
                    s.from_edge.push(bytes);
                    self.relay(cx, down);
                }
                _ => {}
            }
        } else if let Some(x) = self.exchanges.get_mut(&id) {
            x.reading_down = false;
            match &mut x.phase {
                Phase::Head | Phase::Body(..) => {
                    x.buf.extend_from_slice(bytes);
                    self.advance(cx, id);
                }
                Phase::Socket(s) => {
                    s.from_device.push(bytes);
                    self.relay(cx, id);
                }
                _ => {}
            }
        }
    }

    /// `id` ended (its FIN), or reading it failed.
    pub(crate) fn eof(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        if let Some(down) = self.ups.get(&id).copied() {
            let Some(x) = self.exchanges.get_mut(&down) else {
                return;
            };
            x.reading_up = false;
            match &x.phase {
                Phase::Waiting(..) => self.answered(cx, down, true),
                Phase::Socket(_) => self.socket_ended(cx, down, 1006),
                _ => {}
            }
        } else if let Some(x) = self.exchanges.get_mut(&id) {
            x.reading_down = false;
            match &x.phase {
                Phase::Head | Phase::Body(..) => self.drop_exchange(cx, id),
                Phase::Socket(_) => self.socket_ended(cx, id, 1006),
                // A device may end its side once its request is sent: its answer still comes.
                _ => {}
            }
        }
    }

    /// One write to `id` is done.
    pub(crate) fn written(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        let (down, up_side) = match self.ups.get(&id) {
            Some(d) => (*d, true),
            None => (id, false),
        };
        let Some(x) = self.exchanges.get_mut(&down) else {
            return;
        };
        if up_side {
            x.up_writes = x.up_writes.saturating_sub(1);
        } else {
            x.down_writes = x.down_writes.saturating_sub(1);
        }
        match x.phase {
            Phase::Closing if x.down_writes == 0 && x.up_writes == 0 => {
                self.close_exchange(cx, down);
            }
            Phase::Socket(_) => self.relay(cx, down),
            _ => {}
        }
    }

    /// Writing to `id` failed: it is gone.
    pub(crate) fn gone(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        let down = self.ups.get(&id).copied().unwrap_or(id);
        if self.exchanges.contains_key(&down) {
            self.drop_exchange(cx, down);
        }
    }

    /// The connection to the edge device is up: the request goes out.
    pub(crate) fn connected(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        let Some(down) = self.ups.get(&id).copied() else {
            return;
        };
        let Some(x) = self.exchanges.get_mut(&down) else {
            return;
        };
        let Phase::Connecting(out) = std::mem::replace(&mut x.phase, Phase::Closing) else {
            return;
        };
        let head = match &out.socket {
            Some((_, protocols, key)) => {
                wire::upgrade_head(&out.target, &out.fields, protocols, key)
            }
            None => wire::request_head(&out.method, &out.target, &out.fields, out.body.len()),
        };
        let Ok(mut bytes) = head else {
            // The device's fields cannot be written on: its request is malformed.
            x.phase = Phase::Waiting(out, Vec::new());
            self.drop_up(cx, down);
            self.local(cx, down, 400, "fields that cannot be sent on");
            return;
        };
        bytes.extend_from_slice(&out.body);
        x.since = cx.ms();
        x.phase = Phase::Waiting(out, Vec::new());
        x.up_writes += 1;
        cx.effects.push(Effect::ClientWrite { client: id, bytes });
        x.reading_up = true;
        cx.effects.push(Effect::ClientRead {
            client: id,
            max: bounds::HEAD as u32,
        });
    }

    /// Connecting to the edge device failed.
    pub(crate) fn connect_failed(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        if let Some(down) = self.ups.get(&id).copied() {
            self.drop_up(cx, down);
            self.fail_out(cx, down, 502, "the edge device was not reached");
        }
    }

    /// Time passed: what waited too long is answered or dropped.
    pub(crate) fn tick(&mut self, cx: &mut Ctx<'_>) {
        let ms = cx.ms();
        let due: Vec<ClientId> = self
            .exchanges
            .iter()
            .filter(|(_, x)| deadline(x).is_some_and(|at| ms >= at))
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            let Some(x) = self.exchanges.get(&id) else {
                continue;
            };
            match x.phase {
                Phase::Head | Phase::Body(..) => {
                    cx.print(
                        "http-out",
                        &[
                            ("device", x.device.to_string()),
                            ("status", "408".to_owned()),
                            ("reason", "the request took too long".to_owned()),
                        ],
                    );
                    self.local(cx, id, 408, "the request took too long");
                }
                Phase::Connecting(_) | Phase::Waiting(..) => {
                    self.drop_up(cx, id);
                    self.fail_out(cx, id, 504, "no answer");
                }
                Phase::Socket(_) => self.close_socket(cx, id, 1001, "idle"),
                Phase::Closing => self.drop_exchange(cx, id),
            }
        }
    }

    /// When to call [`tick`](Self::tick).
    pub(crate) fn next_deadline(&self) -> Option<Time> {
        self.exchanges
            .values()
            .filter_map(deadline)
            .min()
            .map(Time::from_millis)
    }

    /// The node stops: everything is dropped.
    pub(crate) fn stop(&mut self, cx: &mut Ctx<'_>) {
        let ids: Vec<ClientId> = self.exchanges.keys().copied().collect();
        for id in ids {
            self.drop_exchange(cx, id);
        }
    }

    // ---- The request. ----

    fn read_down(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        let Some(x) = self.exchanges.get_mut(&id) else {
            return;
        };
        if x.reading_down {
            return;
        }
        let max = match &x.phase {
            Phase::Body(_, n) => n.saturating_sub(x.buf.len()).max(1),
            Phase::Socket(_) => bounds::MESSAGE + 14,
            _ => bounds::HEAD,
        };
        x.reading_down = true;
        cx.effects.push(Effect::ClientRead {
            client: id,
            max: u32::try_from(max).unwrap_or(u32::MAX),
        });
    }

    fn read_up(&mut self, cx: &mut Ctx<'_>, down: ClientId) {
        let Some(x) = self.exchanges.get_mut(&down) else {
            return;
        };
        let Some(up) = x.up else {
            return;
        };
        if x.reading_up {
            return;
        }
        x.reading_up = true;
        cx.effects.push(Effect::ClientRead {
            client: up,
            max: u32::try_from(bounds::MESSAGE + 14).unwrap_or(u32::MAX),
        });
    }

    /// Reads what `id`'s buffer holds as far as it goes.
    fn advance(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        let Some(x) = self.exchanges.get_mut(&id) else {
            return;
        };
        if let Phase::Body(_, n) = x.phase {
            if x.buf.len() >= n {
                let Phase::Body(mut out, n) = std::mem::replace(&mut x.phase, Phase::Closing)
                else {
                    return;
                };
                out.body = x.buf.get(..n).unwrap_or_default().to_vec();
                self.send_out(cx, id, out);
            } else {
                self.read_down(cx, id);
            }
            return;
        }
        let device = x.device;
        let (request, used) = match wire::request(&x.buf) {
            Ok(None) => return self.read_down(cx, id),
            Ok(Some(r)) => r,
            Err(refusal) => {
                cx.print(
                    "http-out",
                    &[
                        ("device", device.to_string()),
                        ("status", refusal.status.to_string()),
                        ("reason", refusal.why.to_owned()),
                    ],
                );
                return self.local(cx, id, refusal.status, refusal.why);
            }
        };
        let own = match &request.target {
            RequestTarget::Origin(path) => Some(path.clone()),
            RequestTarget::Absolute(t) if t.authority == self.setup.listen.to_string() => {
                Some(t.path_and_query.clone())
            }
            RequestTarget::Absolute(_) => None,
            _ => return self.local(cx, id, 400, "a bad target"),
        };
        if let Some(path) = own {
            if request.length > CONTACT_BODY {
                return self.local(cx, id, 413, "a body too long");
            }
            // The head stays in the buffer until the body is whole: it is read again then.
            let Some(body) = x.buf.get(used..used + request.length) else {
                return self.read_down(cx, id);
            };
            let body = body.to_vec();
            return self.own(cx, id, device, &request, &path, &body);
        }
        x.buf.drain(..used);
        let RequestTarget::Absolute(target) = request.target.clone() else {
            return;
        };
        let socket = match request.websocket_key() {
            Some(key) => {
                let mut ours = [0u8; 16];
                (cx.random)(&mut ours);
                Some((key.to_owned(), request.protocols(), ours))
            }
            None if request.upgrade() => {
                return self.local(cx, id, 400, "an upgrade other than a WebSocket");
            }
            None => None,
        };
        let out = Out {
            method: request.method.clone(),
            target,
            fields: request.end_to_end(),
            body: Vec::new(),
            socket,
        };
        if !self
            .setup
            .rules
            .iter()
            .any(|r| r.allows(device, &out.target))
        {
            let kind = if out.socket.is_some() {
                "ws-out"
            } else {
                "http-out"
            };
            cx.print(
                kind,
                &[
                    ("device", device.to_string()),
                    ("method", out.method.clone()),
                    ("target", out.shown()),
                    ("refused", "not allowed".to_owned()),
                ],
            );
            return self.answer(cx, id, 403, Some("not allowed"), b"");
        }
        if request.length > 0 {
            let Some(x) = self.exchanges.get_mut(&id) else {
                return;
            };
            x.phase = Phase::Body(out, request.length);
            return self.advance(cx, id);
        }
        self.send_out(cx, id, out);
    }

    /// An allowed request, whole: to the edge device, or `502`.
    fn send_out(&mut self, cx: &mut Ctx<'_>, id: ClientId, out: Out) {
        let Some(edge) = self.setup.edge else {
            let Some(x) = self.exchanges.get_mut(&id) else {
                return;
            };
            x.phase = Phase::Waiting(out, Vec::new());
            return self.fail_out(cx, id, 502, "no way out");
        };
        let up = self.id();
        let Some(x) = self.exchanges.get_mut(&id) else {
            return;
        };
        x.up = Some(up);
        x.since = cx.ms();
        x.phase = Phase::Connecting(out);
        self.ups.insert(up, id);
        cx.effects.push(Effect::ClientConnect {
            client: up,
            to: edge,
            from: None,
        });
    }

    /// A request for the out side itself, its body whole: the meeting device's endpoints.
    fn own(
        &mut self,
        cx: &mut Ctx<'_>,
        id: ClientId,
        device: IpAddr,
        request: &wire::Request,
        path: &str,
        body: &[u8],
    ) {
        let note = |cx: &mut Ctx<'_>, asked: &str, status: u16| {
            cx.print(
                "node-contact",
                &[
                    ("device", device.to_string()),
                    ("asked", asked.to_owned()),
                    ("status", status.to_string()),
                ],
            );
        };
        match (request.method.as_str(), path) {
            ("GET", "/contact") => match cx.contact.clone() {
                Some(text) => {
                    note(cx, "read", 200);
                    self.answer(cx, id, 200, None, text.as_bytes());
                }
                None => {
                    note(cx, "read", 404);
                    self.local(cx, id, 404, "this box has no contact");
                }
            },
            ("POST", "/contact") => {
                let text = std::str::from_utf8(body).unwrap_or_default().trim();
                if crate::config::Contact::parse(text).is_some() {
                    note(cx, "write", 202);
                    cx.commands.push(format!("contact {text}"));
                    self.answer(cx, id, 202, None, b"");
                } else {
                    note(cx, "write", 400);
                    self.local(cx, id, 400, "not a contact");
                }
            }
            // Not journalled: the meeting asks every two seconds.
            ("GET", "/held") => {
                let mut body = String::new();
                for hash in (cx.held)().iter().take(MAX_HELD) {
                    body.push_str(&hash.to_string());
                    body.push('\n');
                }
                self.answer(cx, id, 200, None, body.as_bytes());
            }
            _ => self.local(cx, id, 404, "nothing here"),
        }
    }

    // ---- The answer. ----

    /// More of the edge's answer is here (`ended`: all of it).
    fn answered(&mut self, cx: &mut Ctx<'_>, id: ClientId, ended: bool) {
        let Some(x) = self.exchanges.get_mut(&id) else {
            return;
        };
        let Phase::Waiting(out, buf) = &x.phase else {
            return;
        };
        let asked = if out.socket.is_some() {
            Asked::Upgrade
        } else if out.method == "HEAD" {
            Asked::Head
        } else {
            Asked::Request
        };
        match wire::answer(buf, ended, asked) {
            Ok(None) => self.read_up(cx, id),
            Err(_) => {
                self.drop_up(cx, id);
                self.fail_out(cx, id, 502, "a bad answer");
            }
            Ok(Some((answer, used))) => {
                let rest = buf.get(used..).unwrap_or_default().to_vec();
                let Phase::Waiting(out, _) = std::mem::replace(&mut x.phase, Phase::Closing) else {
                    return;
                };
                match out.socket {
                    Some(_) => self.switched(cx, id, out, answer, rest),
                    None => self.pass_back(cx, id, &out, answer),
                }
            }
        }
    }

    /// A whole answer to a request: back to the device.
    fn pass_back(&mut self, cx: &mut Ctx<'_>, id: ClientId, out: &Out, answer: Answer) {
        self.drop_up(cx, id);
        let Some(x) = self.exchanges.get(&id) else {
            return;
        };
        cx.print(
            "http-out",
            &[
                ("device", x.device.to_string()),
                ("method", out.method.clone()),
                ("target", out.shown()),
                ("status", answer.status.to_string()),
                ("bytes", format!("{}/{}", answer.body.len(), out.body.len())),
                ("ms", cx.ms().saturating_sub(x.started).to_string()),
            ],
        );
        let fields = passed_back(&answer);
        let mut bytes = wire::answer_head(answer.status, &fields, answer.body.len());
        if out.method != "HEAD" {
            bytes.extend_from_slice(&answer.body);
        }
        self.write_down_and_close(cx, id, bytes);
    }

    /// The edge's answer to a WebSocket's handshake.
    fn switched(
        &mut self,
        cx: &mut Ctx<'_>,
        id: ClientId,
        out: Out,
        answer: Answer,
        rest: Vec<u8>,
    ) {
        let Some((key, protocols, ours)) = out.socket.clone() else {
            return;
        };
        let device = self.exchanges.get(&id).map(|x| x.device);
        let device = device.map(|d| d.to_string()).unwrap_or_default();
        if answer.status != 101 {
            cx.print(
                "ws-out",
                &[
                    ("device", device),
                    ("target", out.shown()),
                    ("status", answer.status.to_string()),
                ],
            );
            return self.pass_back(cx, id, &out, answer);
        }
        let protocol = match wire::check_upgrade(&answer, &ours, &protocols) {
            Ok(p) => p,
            Err(_) => {
                self.drop_up(cx, id);
                return self.fail_out(cx, id, 502, "a bad switch of protocols");
            }
        };
        cx.print(
            "ws-out",
            &[
                ("device", device),
                ("target", out.shown()),
                ("status", "101".to_owned()),
            ],
        );
        let Some(x) = self.exchanges.get_mut(&id) else {
            return;
        };
        let from_device = Receiver::from_client(&std::mem::take(&mut x.buf));
        x.phase = Phase::Socket(Socket {
            from_device,
            from_edge: Receiver::new(&rest),
            into: 0,
            out: 0,
            shown: out.shown(),
        });
        x.since = cx.ms();
        x.down_writes += 1;
        cx.effects.push(Effect::ClientWrite {
            client: id,
            bytes: wire::switch_head(&key, protocol.as_deref()),
        });
        self.relay(cx, id);
    }

    // ---- A WebSocket. ----

    /// Moves what each end sent to the other, one read at a time each way.
    fn relay(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        loop {
            let Some(x) = self.exchanges.get_mut(&id) else {
                return;
            };
            let Phase::Socket(s) = &mut x.phase else {
                return;
            };
            let Some(up) = x.up else {
                return;
            };
            // From the device, while nothing is still being written to the edge.
            if x.up_writes == 0 {
                match s.from_device.read() {
                    Ok(Some(Received::Message(m))) => {
                        s.out += 1;
                        x.since = cx.ms();
                        let mask = cx.mask();
                        if let Ok(bytes) = wire::message_frame(&m, mask) {
                            x.up_writes += 1;
                            cx.effects.push(Effect::ClientWrite { client: up, bytes });
                        }
                        continue;
                    }
                    Ok(Some(Received::Ping(p))) => {
                        x.down_writes += 1;
                        cx.effects.push(Effect::ClientWrite {
                            client: id,
                            bytes: wire::server::pong_frame(&p),
                        });
                        continue;
                    }
                    Ok(Some(Received::Pong)) => continue,
                    Ok(Some(Received::Close(code, reason))) => {
                        return self.close_socket(cx, id, code.unwrap_or(1000), &reason);
                    }
                    Ok(Some(_)) => continue,
                    Ok(None) => {}
                    Err(fault) => return self.close_socket(cx, id, fault.code, fault.why),
                }
            }
            if x.down_writes == 0 {
                match s.from_edge.read() {
                    Ok(Some(Received::Message(m))) => {
                        s.into += 1;
                        x.since = cx.ms();
                        if let Ok(bytes) = wire::server::message_frame(&m) {
                            x.down_writes += 1;
                            cx.effects.push(Effect::ClientWrite { client: id, bytes });
                        }
                        continue;
                    }
                    Ok(Some(Received::Ping(p))) => {
                        let mask = cx.mask();
                        x.up_writes += 1;
                        cx.effects.push(Effect::ClientWrite {
                            client: up,
                            bytes: wire::pong_frame(&p, mask),
                        });
                        continue;
                    }
                    Ok(Some(Received::Pong)) => continue,
                    Ok(Some(Received::Close(code, reason))) => {
                        return self.close_socket(cx, id, code.unwrap_or(1000), &reason);
                    }
                    Ok(Some(_)) => continue,
                    Ok(None) => {}
                    Err(fault) => return self.close_socket(cx, id, fault.code, fault.why),
                }
            }
            break;
        }
        let Some(x) = self.exchanges.get(&id) else {
            return;
        };
        let (down_free, up_free) = (x.down_writes == 0, x.up_writes == 0);
        if up_free {
            self.read_down(cx, id);
        }
        if down_free {
            self.read_up(cx, id);
        }
    }

    /// Ends a WebSocket both ways with `code`: a close frame to each end, then both closed.
    fn close_socket(&mut self, cx: &mut Ctx<'_>, id: ClientId, code: u16, why: &str) {
        let mask = cx.mask();
        let Some(x) = self.exchanges.get_mut(&id) else {
            return;
        };
        let Phase::Socket(s) = std::mem::replace(&mut x.phase, Phase::Closing) else {
            return;
        };
        // 1005 and 1006 are never sent in a frame (RFC 6455, section 7.4.1).
        let sent = if matches!(code, 1005 | 1006) {
            1000
        } else {
            code
        };
        x.since = cx.ms();
        x.down_writes += 1;
        cx.effects.push(Effect::ClientWrite {
            client: id,
            bytes: wire::server::close_frame(sent, why),
        });
        if let Some(up) = x.up {
            x.up_writes += 1;
            cx.effects.push(Effect::ClientWrite {
                client: up,
                bytes: wire::close_frame(sent, why, mask),
            });
        }
        let device = x.device.to_string();
        cx.print(
            "ws-out",
            &[
                ("device", device),
                ("target", s.shown),
                ("closed", code.to_string()),
                ("messages", format!("{}/{}", s.into, s.out)),
            ],
        );
    }

    /// One end of a WebSocket is gone: the other is closed, nothing more is said.
    fn socket_ended(&mut self, cx: &mut Ctx<'_>, id: ClientId, code: u16) {
        let Some(x) = self.exchanges.get(&id) else {
            return;
        };
        if let Phase::Socket(s) = &x.phase {
            cx.print(
                "ws-out",
                &[
                    ("device", x.device.to_string()),
                    ("target", s.shown.clone()),
                    ("closed", code.to_string()),
                    ("messages", format!("{}/{}", s.into, s.out)),
                ],
            );
        }
        self.close_exchange(cx, id);
    }

    // ---- Answers of the out side's own, and the end of an exchange. ----

    /// A request that went out failed: `status`, journalled.
    fn fail_out(&mut self, cx: &mut Ctx<'_>, id: ClientId, status: u16, why: &'static str) {
        let Some(x) = self.exchanges.get(&id) else {
            return;
        };
        let (method, shown, kind) = match &x.phase {
            Phase::Waiting(out, _) | Phase::Connecting(out) | Phase::Body(out, _) => (
                out.method.clone(),
                out.shown(),
                if out.socket.is_some() {
                    "ws-out"
                } else {
                    "http-out"
                },
            ),
            _ => (String::new(), String::new(), "http-out"),
        };
        cx.print(
            kind,
            &[
                ("device", x.device.to_string()),
                ("method", method),
                ("target", shown),
                ("status", status.to_string()),
                ("reason", why.to_owned()),
                ("ms", cx.ms().saturating_sub(x.started).to_string()),
            ],
        );
        self.local(cx, id, status, why);
    }

    /// An answer of the out side's own, without a refusal: then the connection closes.
    fn local(&mut self, cx: &mut Ctx<'_>, id: ClientId, status: u16, why: &str) {
        let body = format!("{why}\n");
        self.answer(cx, id, status, None, body.as_bytes());
    }

    /// An answer of the out side's own; `refused`: a refusal by the box's rules, which carries
    /// `bramble-refused`.
    fn answer(
        &mut self,
        cx: &mut Ctx<'_>,
        id: ClientId,
        status: u16,
        refused: Option<&str>,
        body: &[u8],
    ) {
        let mut fields = vec![("Content-Type".to_owned(), b"text/plain".to_vec())];
        if let Some(why) = refused {
            fields.push((REFUSED.to_owned(), why.as_bytes().to_vec()));
        }
        let mut bytes = wire::answer_head(status, &fields, body.len());
        bytes.extend_from_slice(body);
        self.write_down_and_close(cx, id, bytes);
    }

    fn write_down_and_close(&mut self, cx: &mut Ctx<'_>, id: ClientId, bytes: Vec<u8>) {
        let Some(x) = self.exchanges.get_mut(&id) else {
            return;
        };
        x.phase = Phase::Closing;
        x.since = cx.ms();
        x.down_writes += 1;
        cx.effects.push(Effect::ClientWrite { client: id, bytes });
    }

    fn drop_up(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        let Some(x) = self.exchanges.get_mut(&id) else {
            return;
        };
        if let Some(up) = x.up.take() {
            x.up_writes = 0;
            x.reading_up = false;
            self.ups.remove(&up);
            cx.effects.push(Effect::ClientDrop { client: up });
        }
    }

    /// Both ends closed once written (FIN), the exchange forgotten.
    fn close_exchange(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        if let Some(x) = self.exchanges.remove(&id) {
            if let Some(up) = x.up {
                self.ups.remove(&up);
                cx.effects.push(Effect::ClientClose { client: up });
            }
            cx.effects.push(Effect::ClientClose { client: id });
        }
    }

    /// Both ends dropped now, the exchange forgotten.
    fn drop_exchange(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
        if let Some(x) = self.exchanges.remove(&id) {
            if let Some(up) = x.up {
                self.ups.remove(&up);
                cx.effects.push(Effect::ClientDrop { client: up });
            }
            cx.effects.push(Effect::ClientDrop { client: id });
        }
    }
}

/// When an exchange's phase runs out, if it can.
fn deadline(x: &Exchange) -> Option<u64> {
    let limit = match x.phase {
        Phase::Head | Phase::Body(..) => HEAD_TIME,
        Phase::Connecting(_) | Phase::Waiting(..) | Phase::Closing => ANSWER_TIME,
        Phase::Socket(_) => SOCKET_IDLE,
    };
    let from = match x.phase {
        Phase::Head | Phase::Body(..) => x.started,
        _ => x.since,
    };
    Some(from + limit)
}

/// The fields of an answer that are passed back: without its framing, its connection's and any
/// `bramble-refused`.
fn passed_back(answer: &Answer) -> Vec<(String, Vec<u8>)> {
    answer
        .fields
        .iter()
        .filter(|(n, _)| !ANSWER_OWN.iter().any(|o| n.eq_ignore_ascii_case(o)))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests;
