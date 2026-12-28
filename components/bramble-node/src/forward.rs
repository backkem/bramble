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
//! - **An app** (decision 0075). While some out rule names an app (`from=app:<name>`), it also
//!   listens on the node's LAN address, [`PORT`], where only this box's app subnet is taken (and
//!   its replicas are told it, `app.bramble.out`). A request there must carry its replica's
//!   signature (0052's key, Signature Version 4's shape, the target's origin signed as `host`,
//!   the body's SHA-256 signed and checked), each taken once; it is refused `403` in words before
//!   any rule is read otherwise. The app it proves is the requester the rules are read for, and
//!   the signature's fields never go on. The meeting device's endpoints are not served there.
//! - **One request per connection**, in absolute form (`GET https://relay.example/v1/info
//!   HTTP/1.1`), or a WebSocket's handshake in absolute form. It is held to the rules: an
//!   allow-list of a requesting device (by its address), a scheme, a host and port and a path
//!   prefix. A request no rule names is answered `403` with `bramble-refused: not allowed`.
//! - **The owner's out rules** (decision 0074, `bramble-out-rules`) come after the meeting's: the
//!   first that matches decides. Under any of them every field named `bramble-*` is dropped; under
//!   one that names a secret, also the fields that carry a credential and the rule's own, and the
//!   node adds `bramble-secret: <name> <header>`, for the edge device to put the value on. The
//!   node never holds the value. One that names a lease (decision 0078) is the same, the node
//!   adding `bramble-lease: <name> <header>` instead: it never sees the lease's value or how the
//!   edge gets it. A rule with a cap lets at most that many through an hour, then answers `429`
//!   with `retry-after`. A WebSocket under a secret's or a lease's rule is refused. The edge's
//!   refusals (`bramble-edge: <word>`) come back as `403` (`502` for an echo or a lease not
//!   answered) with `bramble-refused` in words: for a lease, the kind's words when the edge gives
//!   them (`bramble-edge-words`), and its `retry-after` when it has one.
//! - **Allowed**, it goes to the box's HTTP edge device, still in absolute form, with the fields
//!   that belong to one connection left out; a box with no edge device answers `502`. The answer
//!   is read whole and passed back with its framing written anew, the fields that belong to one
//!   connection and **every field named `bramble-*` left out**: `bramble-refused` is the box's
//!   own, and no answer from outside can forge it.
//! - **A WebSocket** is opened hop by hop: its handshake goes on with a key of the node's, the
//!   edge's `101` is checked, and the device gets a `101` for its own key. Then the messages are
//!   relayed both ways one at a time, each read only once the last is written: the device's
//!   unmasked, the edge's masked anew. Pings are answered on their hop; a close is passed on and
//!   ends both.
//! - **A tunnel** (decision 0091): a `CONNECT` in authority form from a device on the system
//!   segment, to a host and port a **tunnel rule** (`out-rule 4 from=<device>
//!   to=tunnel://<host>:<port> cap=<n>`) names for that device, exactly (the name in lower case).
//!   It counts against the rule's cap when it opens. The edge device is sent the node's own
//!   `CONNECT` to the rule's host and port with `bramble-tunnel: <host>:<port>`, nothing of the
//!   device's request; on its `2xx` the device gets `200 Connection established` and the bytes
//!   are relayed both ways as they come, each end read once what was read from the other is
//!   written. Anything else the edge answers comes back as a refusal in the box's words. An app
//!   opens no tunnel; a `CONNECT` no rule names is `403`.
//! - **The workbench's tunnels** (decision 0096, `workbench`) are the access core's to say, not a
//!   rule's here: it is asked whether the device may `connect` to that address and port of the
//!   Internet, before anything is opened and again each time its yes runs out (ten seconds). The
//!   edge device connects to the address that was asked about; a name in its place is refused, for
//!   nobody has looked at where it leads. Such a tunnel lasts, quiet or not, until an end closes
//!   it, the core says no, or
//!   the room is needed ([`BENCH_AT_ONCE`]). Anything else the workbench asks here is asked of the
//!   core too, and refused in its words: no grant names it.
//! - **Its three endpoints for the meeting device** (decision 0067, sections 12.2 and 11.12;
//!   `docs/protocol.md`): a request for the out side itself, in origin form or with its own
//!   address as the authority. `GET /contact` answers the node's contact (`200`, text), or `404`
//!   if it has none; `POST /contact` with a contact's text in the body is the node's `contact`
//!   command (`202`; `400` for a text that is not a contact). `GET /held` answers the objects
//!   this box holds on its disk (`200`, text: one hash of 64 lower-case hex digits per line,
//!   ascending, at most [`MAX_HELD`]; its `ETag` a hash of that text; and, decision 0110, asked with
//!   `If-None-Match` and `Prefer: wait=<seconds>` (RFC 9110, section 13.1.2; RFC 7240, section 4.3),
//!   only once it is another text, or `304` after that long, at most [`HELD_WAIT`]): a stopgap, for a box that is a place of one box to say
//!   what it holds to the tabs it meets, until the store's holders confirm each other (section
//!   11.11). Nothing else (`404`).
//!
//! # Bounds (13.4)
//!
//! | what | bound | past it |
//! |---|---|---|
//! | exchanges at once, WebSockets included, but for the workbench's | [`MAX_AT_ONCE`] | `503`, closed |
//! | the workbench's exchanges at once | [`BENCH_AT_ONCE`] | its tunnel quiet the longest is closed (`closed=room`), or `503` |
//! | a request head | 8 KiB, 64 fields | `400`, closed |
//! | a request body (`Content-Length`) | 64 KiB, or its out rule's `body` (at most 1 MiB) | `413` before it is read |
//! | an answer's head; body | 8 KiB, 64 fields; 1 MiB, read whole | `502` |
//! | a WebSocket message, either way | 64 KiB | closed both ways with `1009` |
//! | a request, from its first byte; an answer, from the request's end | [`HEAD_TIME`]; [`ANSWER_TIME`], or its out rule's `wait` (told to the edge in `bramble-wait`) | `408`; `504` |
//! | a `GET /held` that waits | what it asks, at most [`HELD_WAIT`] | `304` |
//! | a WebSocket with nothing either way | [`SOCKET_IDLE`] | closed both ways with `1001` |
//! | a tunnel's `CONNECT` answered by the edge | [`ANSWER_TIME`] | `504` |
//! | a tunnel with nothing either way; a tunnel at all | [`SOCKET_IDLE`]; [`TUNNEL_LIFE`]; the workbench's as long as the core's yes | both ends closed |
//!
//! # Lines (13.5)
//!
//! One per request out on the node's journal; never a path, a query, a field or a body:
//! `http-out device=<a> method=<m> target=<scheme>://<host>:<port> status=<n> bytes=<in>/<out>
//! ms=<n>`, or `refused=<words>` in place of the status and what follows; under an out rule,
//! `secret=<name>` (or `lease=<name>`, 0078) and `dropped=<fields>` after the target when it
//! names a secret or a lease or drops a field (0074); `ws-out device=<a> target=... status=<n>`
//! when a WebSocket's handshake is answered, and `ws-out device=<a> closed=<code> messages=<in>/<out>` when it ends. The two
//! endpoints print `node-contact device=<a> asked=<read|write> status=<n>`. A tunnel prints
//! `tunnel-out device=<a> target=<host>:<port> status=200 bytes=<in>/<out> ms=<n>
//! closed=<ended|idle|life|refused|room>` when it ends, `refused=<words>` or `status=<n> reason=<words>` when it
//! does not open. An app's request is
//! named `app=<name>` in place of `device=<a>`, and `from=<a>` until its signature is checked.

use std::collections::BTreeMap;
use std::fmt;
use std::net::{IpAddr, SocketAddr, SocketAddrV4};

use bramble_access::{self as access, Seen, Signer};
use bramble_appnet::Prefix;
use bramble_gossip::Time;
use bramble_http_wire::{
    self as wire, Answer, Asked, Form, Received, Receiver, RequestTarget, Scheme, Target, bounds,
};
use bramble_out_rules::{
    self as rules, AppName, Count, EdgeRefusal, LeaseUse, Requester, SecretUse,
};
use sha2::{Digest, Sha256};

use bramble_store::ObjectHash;

use crate::clients::ClientId;
use crate::host::Effect;
use crate::lines::event_line;
use crate::workbench::{self, Workbench};

/// The bit that marks the out side's connection ids, both its devices' and the edge's.
pub const FORWARD_BIT: ClientId = 1 << 60;
/// The port it listens on.
pub const PORT: u16 = 3128;
/// The most exchanges at once.
pub const MAX_AT_ONCE: usize = 16;
/// The most of the workbench's at once (decision 0096), counted apart: its tunnels last, and
/// must not take the others' places.
pub const BENCH_AT_ONCE: usize = 256;
/// How long a request may take from its first byte to the end of its body, in ms.
pub const HEAD_TIME: u64 = 10_000;
/// How long an answer may take from the end of its request, in ms; also how long a connection
/// that is being closed waits for its last writes.
pub const ANSWER_TIME: u64 = 30_000;
/// How long a `GET /held` waits at most for its answer to change, in ms.
pub const HELD_WAIT: u64 = 60_000;
/// How long a WebSocket or a tunnel may carry nothing either way, in ms.
pub const SOCKET_IDLE: u64 = 120_000;
/// How long a tunnel may stay open at all, in ms (decision 0091): a sign-in's exchange and a
/// refresh take seconds, and a sign-in device's tool ends each run, so five minutes is far past
/// what one needs and still ends a tunnel held open on purpose.
pub const TUNNEL_LIFE: u64 = 300_000;
/// What one read of a tunnel's either end asks for.
const TUNNEL_READ: usize = 16 * 1024;
/// The largest contact text taken.
pub const CONTACT_BODY: usize = 512;
/// The most hashes `GET /held` answers: what a door's `held` line carries (`bramble-door`'s
/// `MAX_HELD`). A box that holds more says the first of them, an undercount.
pub const MAX_HELD: usize = 1_000;
/// The field of a refusal by the box's rules.
pub const REFUSED: &str = "bramble-refused";
/// The most signatures of apps' requests remembered at once, to take each once ([`Seen`]).
pub const MAX_SEEN: usize = 4_096;
/// The fields of an app's signature (decision 0075): read by the node, never sent on.
const SIGNATURE_FIELDS: [&str; 3] = ["authorization", "x-amz-date", "x-amz-content-sha256"];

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
    /// The owner's out rules, held to after `rules` (decision 0074).
    pub out_rules: Vec<rules::Rule>,
    /// Where it listens for this box's apps, if some out rule names an app (decision 0075): the
    /// node's address on its LAN, [`PORT`].
    pub apps: Option<SocketAddr>,
    /// The box's workbench (decision 0096): what it asks, the access core answers.
    pub workbench: Option<Workbench>,
}

/// Which of its listeners a connection came in on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Listener {
    /// The node's address on its system segment: the box's devices.
    System,
    /// The node's address on its LAN, from this box's app subnet only: its apps' replicas.
    Apps,
}

/// Who asks on a connection, as far as the out side knows.
#[derive(Clone, Copy, Debug)]
enum Who {
    /// A device on the system segment, by its address.
    Device(IpAddr),
    /// A connection at the apps' listener before its signature is checked, by its address.
    Unproven(IpAddr),
    /// A replica of this app, proven by its key's signature.
    App(AppName),
}

impl Who {
    /// How a line names it.
    fn field(&self) -> (&'static str, String) {
        match self {
            Who::Device(a) => ("device", a.to_string()),
            Who::Unproven(a) => ("from", a.to_string()),
            Who::App(name) => ("app", name.as_str().to_owned()),
        }
    }
}

/// What the out side asks of the host in one call.
pub(crate) struct Ctx<'a> {
    pub(crate) now: Time,
    /// The node's contact, if it has one: what `GET /contact` answers.
    pub(crate) contact: Option<String>,
    /// What `GET /held` answers: the hashes of the objects this box holds, ascending, at most
    /// [`MAX_HELD`]; asked only when that endpoint is.
    pub(crate) held: &'a dyn Fn() -> Vec<ObjectHash>,
    /// A count that moves whenever those may have.
    pub(crate) held_changes: u64,
    /// Random bytes: WebSocket keys and masks.
    pub(crate) random: &'a mut dyn FnMut(&mut [u8]),
    pub(crate) effects: Vec<Effect>,
    /// Command lines for the host to run as the owner's: only `contact <text>`.
    pub(crate) commands: Vec<String>,
    /// The box's wall clock, in ms since the Unix epoch: what an app's signature is dated against.
    pub(crate) wall: u64,
    /// This box's app subnet, once it knows its mesh: the only sources the apps' listener takes.
    pub(crate) subnet: Option<Prefix>,
    /// The keys of the replicas this box runs, by id: each one's secret and app (decision 0052).
    pub(crate) keys: &'a BTreeMap<String, (String, String)>,
    /// The access core of the box's mesh, if it is in one: asked for the workbench.
    pub(crate) core: Option<&'a mut access::hook::Core>,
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
    /// The secret the edge device is asked to put on, under an out rule that names one.
    secret: Option<SecretUse>,
    /// The lease the edge device is asked to put on, under an out rule that names one (decision
    /// 0078); never with a secret.
    lease: Option<LeaseUse>,
    /// The device's fields dropped, in lower case, in the order they came.
    dropped: Vec<String>,
    /// How long the answer may take from the end of the request, in ms: the rule's wait.
    wait: u64,
    /// For an app's request, the SHA-256 its signature names for the body.
    signed_body: Option<[u8; 32]>,
}

impl Out {
    /// A line's fields: who asked, the method and target, then its secret or lease and what was
    /// dropped.
    fn noted(&self, who: Who) -> Vec<(&'static str, String)> {
        let mut fields = vec![
            who.field(),
            ("method", self.method.clone()),
            ("target", self.shown()),
        ];
        if let Some(s) = &self.secret {
            fields.push(("secret", s.name().to_owned()));
        }
        if let Some(l) = &self.lease {
            fields.push(("lease", l.name().to_owned()));
        }
        if !self.dropped.is_empty() {
            fields.push(("dropped", self.dropped.join(",")));
        }
        fields
    }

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

impl Tunnel {
    fn new(shown: String, opened: u64) -> Tunnel {
        Tunnel {
            shown,
            into: 0,
            out: 0,
            opened,
            asked_until: None,
            beside: false,
        }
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
    /// A tunnel's `CONNECT` allowed: connecting to the edge device (decision 0091).
    TunnelConnecting(Tunnel),
    /// Its `CONNECT` written to the edge; reading the edge's answer.
    TunnelWaiting(Tunnel, Vec<u8>),
    /// A tunnel open: bytes relayed both ways as they come.
    Tunnel(Tunnel),
    /// A `GET /held` whose answer is what the device has already: until that changes.
    Held(HeldWait),
    /// Last writes, then both ends closed.
    Closing,
}

/// A `GET /held` that waits (decision 0110).
struct HeldWait {
    /// The tag of the answer the device has.
    has: String,
    /// [`Ctx::held_changes`] when that was still the answer.
    seen: u64,
    /// How long it waits at most, in ms.
    wait: u64,
}

/// A tunnel (decision 0091): what the node writes to its edge, and what it has relayed.
struct Tunnel {
    /// `host:port`, as its rule names them: for the lines and the edge's `CONNECT`.
    shown: String,
    /// Bytes to the device, and from it.
    into: u64,
    out: u64,
    /// When it opened, in ms: the start of its life ([`TUNNEL_LIFE`]).
    opened: u64,
    /// For the workbench's: when the core's yes runs out, in ms, and it is asked again. No other
    /// end of time holds for it.
    asked_until: Option<u64>,
    /// Its far end is a device beside the workbench, which the node connects to itself.
    beside: bool,
}

struct Exchange {
    who: Who,
    listener: Listener,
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
    /// What each out rule let through in the last hour, by its index: for its cap.
    counts: Vec<Count>,
    /// The apps' signatures taken, each once.
    seen: Seen,

    next: u64,
}

impl Forward {
    /// The out side of a node started at `wall`, in ms since the Unix epoch: no app's signature
    /// dated before it is taken.
    pub(crate) fn new(setup: Setup, wall: u64) -> Forward {
        Forward {
            counts: vec![Count::default(); setup.out_rules.len()],
            seen: Seen::new(wall, MAX_SEEN),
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

    /// Which service `who` stands for, if it is the box's workbench or a device beside it: one the
    /// core is asked about.
    fn service(&self, who: Who) -> Option<&str> {
        match who {
            Who::Device(ip) => self.setup.workbench.as_ref()?.service_at(ip),
            _ => None,
        }
    }

    /// The exchanges of `who`: a device the core is asked about has its own, all others one count.
    fn at_once(&self, who: Who) -> usize {
        let its = self.service(who);
        let of = |x: &&Exchange| self.service(x.who) == its;
        self.exchanges.values().filter(of).count()
    }

    /// Closes the tunnel of `who`, the workbench, that has been quiet the longest; false if it has
    /// none open.
    fn make_room(&mut self, cx: &mut Ctx<'_>, who: Who) -> bool {
        let its = self.service(who);
        let quietest = self
            .exchanges
            .iter()
            .filter(|(_, x)| matches!(&x.phase, Phase::Tunnel(t) if t.asked_until.is_some()))
            .filter(|(_, x)| self.service(x.who) == its)
            .min_by_key(|(id, x)| (x.since, **id))
            .map(|(id, _)| *id);
        if let Some(id) = quietest {
            self.tunnel_ended(cx, id, "room");
        }
        quietest.is_some()
    }

    /// Whether it listens for this box's apps (decision 0075).
    pub(crate) fn takes_apps(&self) -> bool {
        self.setup.apps.is_some()
    }

    /// A device, or an app's replica, connected from `remote` on `listener`. Returns the node's
    /// name for the connection.
    pub(crate) fn accepted(
        &mut self,
        cx: &mut Ctx<'_>,
        remote: SocketAddr,
        listener: Listener,
    ) -> ClientId {
        let id = self.id();
        let ms = cx.ms();
        let who = match listener {
            Listener::System => Who::Device(remote.ip()),
            Listener::Apps => Who::Unproven(remote.ip()),
        };
        self.exchanges.insert(
            id,
            Exchange {
                who,
                listener,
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
        let bench = self.service(who).is_some();
        let refused = match listener {
            // The core is asked about it once it has said what it asks.
            Listener::System if bench => None,
            Listener::System if !on_system_segment(remote.ip()) => {
                Some("not on the system segment")
            }
            Listener::Apps if !self.takes_apps() || !ours(cx.subnet, remote.ip()) => {
                Some("not this box's apps")
            }
            _ => None,
        };
        if let Some(why) = refused {
            cx.print("http-out", &[who.field(), ("refused", why.to_owned())]);
            self.answer(cx, id, 403, Some(why), b"", &[]);
        } else if self.at_once(who) > if bench { BENCH_AT_ONCE } else { MAX_AT_ONCE }
            && !(bench && self.make_room(cx, who))
        {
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
                Phase::TunnelWaiting(_, buf) => {
                    buf.extend_from_slice(bytes);
                    self.tunnel_answered(cx, down, false);
                }
                Phase::Tunnel(t) => {
                    t.into = t.into.saturating_add(bytes.len() as u64);
                    x.since = cx.ms();
                    x.down_writes += 1;
                    cx.effects.push(Effect::ClientWrite {
                        client: down,
                        bytes: bytes.to_vec(),
                    });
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
                Phase::Tunnel(t) => {
                    t.out = t.out.saturating_add(bytes.len() as u64);
                    x.since = cx.ms();
                    if let Some(up) = x.up {
                        x.up_writes += 1;
                        cx.effects.push(Effect::ClientWrite {
                            client: up,
                            bytes: bytes.to_vec(),
                        });
                    }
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
                Phase::TunnelWaiting(..) => self.tunnel_answered(cx, down, true),
                Phase::Tunnel(_) => self.tunnel_ended(cx, down, "ended"),
                _ => {}
            }
        } else if let Some(x) = self.exchanges.get_mut(&id) {
            x.reading_down = false;
            match &x.phase {
                Phase::Head | Phase::Body(..) => self.drop_exchange(cx, id),
                Phase::Socket(_) => self.socket_ended(cx, id, 1006),
                Phase::Tunnel(_) => self.tunnel_ended(cx, id, "ended"),
                Phase::TunnelConnecting(_) | Phase::TunnelWaiting(..) => {
                    self.drop_exchange(cx, id);
                }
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
            Phase::Tunnel(_) => self.pump(cx, down),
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
        if let Phase::TunnelConnecting(_) = x.phase {
            return self.tunnel_connected(cx, down, id);
        }
        let Phase::Connecting(out) = std::mem::replace(&mut x.phase, Phase::Closing) else {
            return;
        };
        let head = match &out.socket {
            Some((_, protocols, key)) => {
                wire::upgrade_head(&out.target, &out.fields, protocols, key)
            }
            None => wire::request_head_within(
                Form::Absolute,
                &out.method,
                &out.target,
                &out.fields,
                out.body.len(),
                bounds::LARGE_BODY,
            ),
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
            let edge = "the edge device was not reached";
            match self.exchanges.get(&down).map(|x| &x.phase) {
                Some(Phase::TunnelConnecting(t)) if t.beside => {
                    self.tunnel_failed(cx, down, 502, "nothing answers at that port");
                }
                Some(Phase::TunnelConnecting(_)) => self.tunnel_failed(cx, down, 502, edge),
                _ => self.fail_out(cx, down, 502, edge),
            }
        }
    }

    /// Time passed: what waited too long is answered or dropped.
    pub(crate) fn tick(&mut self, cx: &mut Ctx<'_>) {
        let ms = cx.ms();
        let due: Vec<ClientId> = self
            .exchanges
            .iter()
            .filter(|(_, x)| {
                deadline(x).is_some_and(|at| ms >= at)
                    || matches!(&x.phase, Phase::Held(w) if w.seen != cx.held_changes)
            })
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
                            x.who.field(),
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
                Phase::TunnelConnecting(_) | Phase::TunnelWaiting(..) => {
                    self.drop_up(cx, id);
                    self.tunnel_failed(cx, id, 504, "no answer");
                }
                // The workbench's: the core's yes ran out. Asked again; only a no ends it, and
                // only a no is written, or a quiet tunnel would write a line every ten seconds.
                Phase::Tunnel(ref t) if t.asked_until.is_some() => {
                    let (who, shown) = (x.who, t.shown.clone());
                    match self.ask_tunnel_of(cx, who, &shown, false) {
                        Ok(until) => {
                            if let Some(Phase::Tunnel(t)) =
                                self.exchanges.get_mut(&id).map(|x| &mut x.phase)
                            {
                                t.asked_until = Some(until);
                            }
                        }
                        Err(_) => self.tunnel_ended(cx, id, "refused"),
                    }
                }
                Phase::Tunnel(ref t) => {
                    let why = if ms >= t.opened + TUNNEL_LIFE {
                        "life"
                    } else {
                        "idle"
                    };
                    self.tunnel_ended(cx, id, why);
                }
                Phase::Held(ref w) => {
                    let (has, wait) = (w.has.clone(), w.wait);
                    let over = ms >= x.since + wait;
                    self.say_held(cx, id, Some((has, if over { 0 } else { wait })));
                }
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

    /// Whether a device waits for what the box holds to change and it may have, by the count of
    /// its changes: then [`tick`](Self::tick) is due.
    pub(crate) fn held_moved(&self, changes: u64) -> bool {
        (self.exchanges.values()).any(|x| matches!(&x.phase, Phase::Held(w) if w.seen != changes))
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
            Phase::Tunnel(_) => TUNNEL_READ,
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
                // An app's body must be the one its signature names.
                if out
                    .signed_body
                    .is_some_and(|h| h != <[u8; 32]>::from(Sha256::digest(&out.body)))
                {
                    return self.refuse(cx, id, &out, 403, "the body is not the one signed", &[]);
                }
                self.send_out(cx, id, out);
            } else {
                self.read_down(cx, id);
            }
            return;
        }
        let (who, listener) = (x.who, x.listener);
        // Read up to the most a rule may let through; the rule's own bound is held below, before
        // the body is read.
        let (request, used) = match wire::request_or_tunnel(&x.buf, bounds::LARGE_BODY) {
            Ok(None) => return self.read_down(cx, id),
            Ok(Some(r)) => r,
            Err(refusal) => {
                cx.print(
                    "http-out",
                    &[
                        who.field(),
                        ("status", refusal.status.to_string()),
                        ("reason", refusal.why.to_owned()),
                    ],
                );
                return self.local(cx, id, refusal.status, refusal.why);
            }
        };
        if let RequestTarget::Tunnel { host, port } = &request.target {
            let (host, port) = (host.clone(), *port);
            // What the device sends after its `CONNECT` waits for the tunnel.
            x.buf.drain(..used);
            return self.open_tunnel(cx, id, who, listener, &host, port);
        }
        // Whatever else the workbench or a device beside it asks here, before anything of it is read
        // further.
        if let (Who::Device(from), Some(_)) = (who, self.service(who)) {
            let (kind, asked) = match &request.target {
                RequestTarget::Absolute(t) if t.authority != self.setup.listen.to_string() => (
                    "destination",
                    format!("{}://{}:{}", t.scheme.as_str(), t.host(), t.port()),
                ),
                _ => ("service", workbench::OUT_SIDE.to_owned()),
            };
            let said = workbench::may_connect(cx.core.as_deref_mut(), cx.wall, from, kind, &asked);
            cx.effects.extend(said.line.map(Effect::Print));
            if let Err((status, why)) = said.yes {
                return self.answer(cx, id, status, Some(&why), b"", &[]);
            }
        }
        let Some(x) = self.exchanges.get_mut(&id) else {
            return;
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
            // The meeting device's endpoints are the system segment's alone.
            let Who::Device(device) = who else {
                return self.local(cx, id, 400, "a request out names its destination in full");
            };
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
        let mut out = Out {
            method: request.method.clone(),
            target,
            fields: request.end_to_end(),
            body: Vec::new(),
            socket,
            secret: None,
            lease: None,
            dropped: Vec::new(),
            wait: ANSWER_TIME,
            signed_body: None,
        };
        // An app proves itself by its replica's signature before any rule is read.
        let requester = match (who, listener) {
            (Who::Device(IpAddr::V4(a)), Listener::System) => Some(Requester::Device(a)),
            (_, Listener::Apps) => match self.prove(cx, &out) {
                Ok((app, body)) => {
                    out.signed_body = Some(body);
                    if let Some(x) = self.exchanges.get_mut(&id) {
                        x.who = Who::App(app);
                    }
                    Some(Requester::App(app))
                }
                Err(why) => return self.refuse(cx, id, &out, 403, &why, &[]),
            },
            _ => None,
        };
        let held = match (who, requester) {
            (Who::Device(device), _)
                if self
                    .setup
                    .rules
                    .iter()
                    .any(|r| r.allows(device, &out.target)) =>
            {
                Some(None)
            }
            (_, Some(requester)) => self.out_rule(requester, &out).map(Some),
            _ => None,
        };
        let Some(rule) = held else {
            return self.refuse(cx, id, &out, 403, "not allowed", &[]);
        };
        let mut body_bound = bounds::REQUEST_BODY;
        if let Some(i) = rule {
            let Some(r) = self.setup.out_rules.get(i) else {
                return;
            };
            out.secret = r.secret().cloned();
            out.lease = r.lease().cloned();
            let filled = r.filled().map(str::to_owned);
            out.wait = r.wait_ms();
            body_bound = usize::try_from(r.body_bytes()).unwrap_or(bounds::REQUEST_BODY);
            let cap = r.cap();
            if out.secret.is_some() && out.socket.is_some() {
                return self.refuse(cx, id, &out, 403, "a secret goes on requests only", &[]);
            }
            if out.lease.is_some() && out.socket.is_some() {
                return self.refuse(cx, id, &out, 403, "a lease goes on requests only", &[]);
            }
            if request.length > body_bound {
                let why = format!("a body larger than this rule's {} KiB", body_bound / 1024);
                return self.refuse(cx, id, &out, 413, &why, &[]);
            }
            if let (Some(cap), Some(count)) = (cap, self.counts.get_mut(i))
                && let Err(wait_ms) = count.take(cap, cx.ms())
            {
                let seconds = wait_ms.div_ceil(1_000).to_string();
                let why = format!("over the cap of {cap} an hour");
                let after = [("retry-after".to_owned(), seconds.into_bytes())];
                return self.refuse(cx, id, &out, 429, &why, &after);
            }
            let fields = std::mem::take(&mut out.fields);
            for (name, value) in fields {
                // An app's signature is the node's to read, never the destination's.
                if out.signed_body.is_some()
                    && SIGNATURE_FIELDS
                        .iter()
                        .any(|f| name.eq_ignore_ascii_case(f))
                {
                    continue;
                }
                if rules::keep_field(&name, filled.as_deref()) {
                    out.fields.push((name, value));
                } else {
                    out.dropped.push(name.to_ascii_lowercase());
                }
            }
            if let Some(s) = &out.secret {
                out.fields.push((
                    rules::SECRET_FIELD.to_owned(),
                    rules::ask_secret(s).into_bytes(),
                ));
            }
            if let Some(l) = &out.lease {
                out.fields.push((
                    rules::LEASE_FIELD.to_owned(),
                    rules::ask_lease(l).into_bytes(),
                ));
            }
            if out.wait != ANSWER_TIME {
                out.fields.push((
                    rules::WAIT_FIELD.to_owned(),
                    rules::ask_wait(out.wait).into_bytes(),
                ));
            }
        } else {
            if request.length > body_bound {
                return self.local(cx, id, 413, "a body too large");
            }
            // The meeting's rule: no field of the box's goes on from a device either.
            out.fields.retain(|(name, _)| rules::keep_field(name, None));
        }
        if request.length > 0 {
            let Some(x) = self.exchanges.get_mut(&id) else {
                return;
            };
            x.phase = Phase::Body(out, request.length);
            return self.advance(cx, id);
        }
        if out
            .signed_body
            .is_some_and(|h| h != <[u8; 32]>::from(Sha256::digest(b"")))
        {
            return self.refuse(cx, id, &out, 403, "the body is not the one signed", &[]);
        }
        self.send_out(cx, id, out);
    }

    /// Which app signed `out` at the apps' listener, and the body's SHA-256 its signature names
    /// (decision 0075, section 2): its replica's key, one this box made, over the method, the
    /// path and query, the origin as `host`, the body's hash and the date; each signature taken
    /// once. Refused in words.
    fn prove(&mut self, cx: &Ctx<'_>, out: &Out) -> Result<(AppName, [u8; 32]), String> {
        let host = origin(&out.target);
        let mut fields: Vec<(&str, &[u8])> = out
            .fields
            .iter()
            .filter(|(n, _)| !n.eq_ignore_ascii_case("host"))
            .map(|(n, v)| (n.as_str(), v.as_slice()))
            .collect();
        fields.push(("host", host.as_bytes()));
        let signed = access::Request {
            method: &out.method,
            target: &out.target.path_and_query,
            fields: &fields,
        };
        let keys = cx.keys;
        let secret = |id: &str| keys.get(id).map(|(secret, _)| secret.as_str());
        let not_ours = "this signature is not one this box made";
        let id = match access::signer(&signed, cx.wall, None, secret) {
            Ok(None) => {
                return Err("a request out from an app must carry its replica's signature".into());
            }
            Ok(Some(Signer::Key(id))) => id,
            Ok(Some(_)) => return Err(not_ours.into()),
            Err(access::Refusal::UnknownKey | access::Refusal::BadSignature) => {
                return Err(not_ours.into());
            }
            Err(access::Refusal::Skewed) => {
                return Err("this signature's date is too far from this box's clock".into());
            }
            Err(other) => return Err(format!("a signature this box does not take: {other}")),
        };
        let app = keys
            .get(&id)
            .and_then(|(_, app)| AppName::new(app))
            .ok_or_else(|| not_ours.to_owned())?;
        let body = signed
            .fields
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case("x-amz-content-sha256"))
            .and_then(|(_, v)| unhex32(v))
            .ok_or("a request out from an app must sign its body's SHA-256")?;
        match self.seen.take(&signed, cx.wall) {
            Ok(()) => Ok((app, body)),
            Err(access::Refusal::Replayed) => Err("this signature was used before".into()),
            Err(access::Refusal::BeforeStart) => {
                Err("this signature is dated before this box's node started".into())
            }
            Err(other) => Err(format!("a signature this box does not take: {other}")),
        }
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
            watched: false,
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
                    self.answer(cx, id, 200, None, text.as_bytes(), &[]);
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
                    self.answer(cx, id, 202, None, b"", &[]);
                } else {
                    note(cx, "write", 400);
                    self.local(cx, id, 400, "not a contact");
                }
            }
            // Not journalled: the meeting asks for as long as it runs.
            ("GET", "/held") => {
                let text = |name| {
                    Some(
                        std::str::from_utf8(request.values(name).next()?)
                            .ok()?
                            .trim(),
                    )
                };
                let has =
                    text("if-none-match").map(|tag| (tag.to_owned(), held_wait(text("prefer"))));
                self.say_held(cx, id, has);
            }
            _ => self.local(cx, id, 404, "nothing here"),
        }
    }

    /// Answers a `GET /held` of a device that `has` the answer of that tag and waits this many ms
    /// for another: at once if it has another or waits no longer, or else when that changes.
    fn say_held(&mut self, cx: &mut Ctx<'_>, id: ClientId, has: Option<(String, u64)>) {
        let mut body = String::new();
        for hash in (cx.held)().iter().take(MAX_HELD) {
            body.push_str(&hash.to_string());
            body.push('\n');
        }
        let hash = Sha256::digest(body.as_bytes());
        let hex: String = hash.iter().take(16).map(|b| format!("{b:02x}")).collect();
        let tag = format!("\"{hex}\"");
        let tagged = [("ETag".to_owned(), tag.clone().into_bytes())];
        match has {
            Some((has, 0)) if has == tag => self.answer(cx, id, 304, None, b"", &tagged),
            Some((has, wait)) if has == tag => {
                if let Some(x) = self.exchanges.get_mut(&id) {
                    if !matches!(x.phase, Phase::Held(_)) {
                        x.since = cx.ms();
                    }
                    let seen = cx.held_changes;
                    x.phase = Phase::Held(HeldWait { has, seen, wait });
                }
            }
            _ => self.answer(cx, id, 200, None, body.as_bytes(), &tagged),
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
        // The edge device's own refusal: in the box's words, never passed on as it came.
        if let Some(word) = answer
            .fields
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(rules::EDGE_FIELD))
            .map(|(_, v)| v.as_slice())
        {
            let (status, why) = match (EdgeRefusal::from_word(word), &out.lease) {
                (Some(r), Some(lease)) => {
                    // A lease's kind may say better than the word (decision 0078).
                    let said = answer
                        .text(rules::EDGE_WORDS_FIELD)
                        .map(edge_words)
                        .filter(|w| !w.is_empty());
                    (
                        r.status(),
                        said.unwrap_or_else(|| r.lease_words(lease.name())),
                    )
                }
                (Some(r), None) => {
                    let name = out.secret.as_ref().map_or("", SecretUse::name);
                    (r.status(), r.words(name))
                }
                (None, _) => (502, "the edge device refused".to_owned()),
            };
            // While a lease waits, the device is told when to ask again.
            let after: Vec<(String, Vec<u8>)> = answer
                .text("retry-after")
                .filter(|s| !s.is_empty() && s.len() <= 9 && s.bytes().all(|b| b.is_ascii_digit()))
                .map(|s| vec![("retry-after".to_owned(), s.as_bytes().to_vec())])
                .unwrap_or_default();
            return self.refuse(cx, id, out, status, &why, &after);
        }
        let mut fields = out.noted(x.who);
        fields.extend([
            ("status", answer.status.to_string()),
            ("bytes", format!("{}/{}", answer.body.len(), out.body.len())),
            ("ms", cx.ms().saturating_sub(x.started).to_string()),
        ]);
        cx.print("http-out", &fields);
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
        let Some(who) = self.exchanges.get(&id).map(|x| x.who) else {
            return;
        };
        if answer.status != 101 {
            cx.print(
                "ws-out",
                &[
                    who.field(),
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
                who.field(),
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
        let who = x.who.field();
        cx.print(
            "ws-out",
            &[
                who,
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
                    x.who.field(),
                    ("target", s.shown.clone()),
                    ("closed", code.to_string()),
                    ("messages", format!("{}/{}", s.into, s.out)),
                ],
            );
        }
        self.close_exchange(cx, id);
    }

    // ---- A tunnel (decision 0091). ----

    /// Asks the core whether the workbench `who` may keep a tunnel to `shown` (`host:port`): until
    /// when, in ms by the node's own clock, or the status and words of its no. The core's line is
    /// written for a no, and for a yes if `first`.
    fn ask_tunnel_of(
        &self,
        cx: &mut Ctx<'_>,
        who: Who,
        shown: &str,
        first: bool,
    ) -> Result<u64, (u16, String)> {
        let (Who::Device(from), Some(bench)) = (who, self.setup.workbench.as_ref()) else {
            return Err((403, "a tunnel is a device's alone".to_owned()));
        };
        let said = bench.may_dial(cx.core.as_deref_mut(), cx.wall, from, shown);
        if first || said.yes.is_err() {
            cx.effects.extend(said.line.map(Effect::Print));
        }
        said.yes.map(|ms| cx.ms().saturating_add(ms))
    }

    /// A `CONNECT` to `host` and `port`, read whole: held to the tunnel rules, counted against
    /// its rule's cap, then on to the edge device, or refused.
    fn open_tunnel(
        &mut self,
        cx: &mut Ctx<'_>,
        id: ClientId,
        who: Who,
        listener: Listener,
        host: &str,
        port: u16,
    ) {
        let shown = format!("{host}:{port}");
        let refused = |cx: &mut Ctx<'_>, why: &str| {
            cx.print(
                "tunnel-out",
                &[
                    who.field(),
                    ("target", shown.clone()),
                    ("refused", why.to_owned()),
                ],
            );
        };
        // The workbench's: the core's answer in place of a rule (decision 0096), and the node itself
        // at a device beside it.
        if self.service(who).is_some() && listener == Listener::System {
            return match self.ask_tunnel_of(cx, who, &shown, true) {
                Ok(until) => {
                    let beside = self.setup.workbench.as_ref().and_then(|w| w.beside(&shown));
                    self.reach(cx, id, shown, Some(until), beside);
                }
                Err((status, why)) => {
                    refused(cx, &why);
                    self.answer(cx, id, status, Some(&why), b"", &[])
                }
            };
        }
        // A device on the system segment alone: an app opens no tunnel.
        let device = match (who, listener) {
            (Who::Device(IpAddr::V4(a)), Listener::System) => a,
            _ => {
                let why = "a tunnel is a device's alone";
                refused(cx, why);
                return self.answer(cx, id, 403, Some(why), b"", &[]);
            }
        };
        let requester = Requester::Device(device);
        let Some(i) = self
            .setup
            .out_rules
            .iter()
            .position(|r| r.tunnels(requester, host, port))
        else {
            let why = "no tunnel rule names this device, host and port";
            refused(cx, why);
            return self.answer(cx, id, 403, Some(why), b"", &[]);
        };
        let Some(rule) = self.setup.out_rules.get(i) else {
            return;
        };
        let (cap, field) = (rule.cap(), rules::ask_tunnel(rule).unwrap_or_default());
        // Counted when it opens: a tunnel is one of its rule's cap.
        if let (Some(cap), Some(count)) = (cap, self.counts.get_mut(i))
            && let Err(wait_ms) = count.take(cap, cx.ms())
        {
            let why = format!("over the cap of {cap} an hour");
            refused(cx, &why);
            let after = [(
                "retry-after".to_owned(),
                wait_ms.div_ceil(1_000).to_string().into_bytes(),
            )];
            return self.answer(cx, id, 429, Some(&why), b"", &after);
        }
        self.reach(cx, id, field, None, None);
    }

    /// A tunnel that may open, to `shown` (`host:port`): on to the edge device, or straight to
    /// `beside`. `asked_until`: when the core's yes for it runs out, for the workbench's.
    fn reach(
        &mut self,
        cx: &mut Ctx<'_>,
        id: ClientId,
        shown: String,
        asked_until: Option<u64>,
        beside: Option<SocketAddr>,
    ) {
        let Some(to) = beside.or(self.setup.edge) else {
            let Some(x) = self.exchanges.get_mut(&id) else {
                return;
            };
            x.phase = Phase::TunnelWaiting(Tunnel::new(shown, 0), Vec::new());
            return self.tunnel_failed(cx, id, 502, "no way out");
        };
        let up = self.id();
        let ms = cx.ms();
        let Some(x) = self.exchanges.get_mut(&id) else {
            return;
        };
        x.up = Some(up);
        x.since = ms;
        x.phase = Phase::TunnelConnecting(Tunnel {
            asked_until,
            beside: beside.is_some(),
            ..Tunnel::new(shown, ms)
        });
        self.ups.insert(up, id);
        cx.effects.push(Effect::ClientConnect {
            client: up,
            to,
            from: None,
            watched: beside.is_some(),
        });
    }

    /// The connection to the edge is up: the node's own `CONNECT`, to the rule's host and port and
    /// naming them in [`rules::TUNNEL_FIELD`]; nothing of the device's request goes on. One to a
    /// device beside the workbench is the tunnel.
    fn tunnel_connected(&mut self, cx: &mut Ctx<'_>, down: ClientId, up: ClientId) {
        let Some(x) = self.exchanges.get_mut(&down) else {
            return;
        };
        let Phase::TunnelConnecting(t) = std::mem::replace(&mut x.phase, Phase::Closing) else {
            return;
        };
        if t.beside {
            return self.tunnel_opened(cx, down, t, &[]);
        }
        let head = format!(
            "CONNECT {s} HTTP/1.1\r\nHost: {s}\r\n{}: {s}\r\n\r\n",
            rules::TUNNEL_FIELD,
            s = t.shown
        );
        x.since = cx.ms();
        x.phase = Phase::TunnelWaiting(t, Vec::new());
        x.up_writes += 1;
        cx.effects.push(Effect::ClientWrite {
            client: up,
            bytes: head.into_bytes(),
        });
        x.reading_up = true;
        cx.effects.push(Effect::ClientRead {
            client: up,
            max: bounds::HEAD as u32,
        });
    }

    /// More of the edge's answer to a tunnel's `CONNECT` (`ended`: all of it): a `2xx` opens the
    /// tunnel; anything else is passed back as a refusal, never as it came.
    fn tunnel_answered(&mut self, cx: &mut Ctx<'_>, id: ClientId, ended: bool) {
        let Some(x) = self.exchanges.get_mut(&id) else {
            return;
        };
        let Phase::TunnelWaiting(_, buf) = &x.phase else {
            return;
        };
        let (answer, used) = match wire::answer(buf, ended, Asked::Tunnel) {
            Ok(None) => return self.read_up(cx, id),
            Ok(Some(a)) => a,
            Err(_) => {
                self.drop_up(cx, id);
                return self.tunnel_failed(cx, id, 502, "a bad answer");
            }
        };
        if !(200..300).contains(&answer.status) {
            self.drop_up(cx, id);
            let (status, why) = match answer
                .fields
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(rules::EDGE_FIELD))
                .and_then(|(_, v)| EdgeRefusal::from_word(v))
            {
                Some(r) => (r.status(), r.words("")),
                None => (502, "the edge device did not open the tunnel".to_owned()),
            };
            let Some(x) = self.exchanges.get(&id) else {
                return;
            };
            let mut fields = vec![x.who.field()];
            if let Phase::TunnelWaiting(t, _) = &x.phase {
                fields.push(("target", t.shown.clone()));
            }
            fields.push(("refused", why.clone()));
            cx.print("tunnel-out", &fields);
            return self.answer(cx, id, status, Some(&why), b"", &[]);
        }
        let Phase::TunnelWaiting(t, buf) = std::mem::replace(&mut x.phase, Phase::Closing) else {
            return;
        };
        self.tunnel_opened(cx, id, t, buf.get(used..).unwrap_or_default());
    }

    /// The far end of a tunnel is there: the device's `200`, with `early`, the first bytes of the far
    /// end if any came.
    fn tunnel_opened(&mut self, cx: &mut Ctx<'_>, id: ClientId, mut t: Tunnel, early: &[u8]) {
        let Some(x) = self.exchanges.get_mut(&id) else {
            return;
        };
        let ms = cx.ms();
        t.into = early.len() as u64;
        t.opened = ms;
        let mut to_device = b"HTTP/1.1 200 Connection established\r\n\r\n".to_vec();
        to_device.extend_from_slice(early);
        x.since = ms;
        x.down_writes += 1;
        cx.effects.push(Effect::ClientWrite {
            client: id,
            bytes: to_device,
        });
        // What the device sent after its `CONNECT`, held until now.
        let held = std::mem::take(&mut x.buf);
        if !held.is_empty()
            && let Some(up) = x.up
        {
            t.out = held.len() as u64;
            x.up_writes += 1;
            cx.effects.push(Effect::ClientWrite {
                client: up,
                bytes: held,
            });
        }
        x.phase = Phase::Tunnel(t);
        self.pump(cx, id);
    }

    /// Reads each end of a tunnel once all that was read from the other is written to it.
    fn pump(&mut self, cx: &mut Ctx<'_>, id: ClientId) {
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

    /// A tunnel ends (`why`: `ended`, `idle` or `life`): its line, then both ends closed once
    /// written.
    fn tunnel_ended(&mut self, cx: &mut Ctx<'_>, id: ClientId, why: &str) {
        let Some(x) = self.exchanges.get(&id) else {
            return;
        };
        if let Phase::Tunnel(t) = &x.phase {
            cx.print(
                "tunnel-out",
                &[
                    x.who.field(),
                    ("target", t.shown.clone()),
                    ("status", "200".to_owned()),
                    ("bytes", format!("{}/{}", t.into, t.out)),
                    ("ms", cx.ms().saturating_sub(x.started).to_string()),
                    ("closed", why.to_owned()),
                ],
            );
        }
        self.close_exchange(cx, id);
    }

    /// A tunnel that was allowed and did not open: `status`, journalled.
    fn tunnel_failed(&mut self, cx: &mut Ctx<'_>, id: ClientId, status: u16, why: &'static str) {
        let Some(x) = self.exchanges.get(&id) else {
            return;
        };
        let mut fields = vec![x.who.field()];
        if let Phase::TunnelConnecting(t) | Phase::TunnelWaiting(t, _) = &x.phase {
            fields.push(("target", t.shown.clone()));
        }
        fields.extend([
            ("status", status.to_string()),
            ("reason", why.to_owned()),
            ("ms", cx.ms().saturating_sub(x.started).to_string()),
        ]);
        cx.print("tunnel-out", &fields);
        self.local(cx, id, status, why);
    }

    // ---- Answers of the out side's own, and the end of an exchange. ----

    /// A request that went out failed: `status`, journalled.
    fn fail_out(&mut self, cx: &mut Ctx<'_>, id: ClientId, status: u16, why: &'static str) {
        let Some(x) = self.exchanges.get(&id) else {
            return;
        };
        let (mut fields, kind) = match &x.phase {
            Phase::Waiting(out, _) | Phase::Connecting(out) | Phase::Body(out, _) => (
                out.noted(x.who),
                if out.socket.is_some() {
                    "ws-out"
                } else {
                    "http-out"
                },
            ),
            _ => (
                vec![
                    x.who.field(),
                    ("method", String::new()),
                    ("target", String::new()),
                ],
                "http-out",
            ),
        };
        fields.extend([
            ("status", status.to_string()),
            ("reason", why.to_owned()),
            ("ms", cx.ms().saturating_sub(x.started).to_string()),
        ]);
        cx.print(kind, &fields);
        self.local(cx, id, status, why);
    }

    /// The first of the owner's out rules that lets `out` from `requester` through, by its index.
    fn out_rule(&self, requester: Requester, out: &Out) -> Option<usize> {
        let host = out.target.host();
        let scheme = match out.target.scheme {
            Scheme::Http => rules::Scheme::Http,
            Scheme::Https => rules::Scheme::Https,
            _ => return None,
        };
        let asked = rules::Asked {
            requester,
            method: &out.method,
            scheme,
            host: &host,
            port: out.target.port(),
            path_and_query: &out.target.path_and_query,
        };
        self.setup.out_rules.iter().position(|r| r.matches(&asked))
    }

    /// A request refused under an out rule, by the box: `status` with `bramble-refused: <why>` and
    /// `more` fields, journalled with the rule's secret.
    fn refuse(
        &mut self,
        cx: &mut Ctx<'_>,
        id: ClientId,
        out: &Out,
        status: u16,
        why: &str,
        more: &[(String, Vec<u8>)],
    ) {
        let Some(x) = self.exchanges.get(&id) else {
            return;
        };
        let kind = if out.socket.is_some() {
            "ws-out"
        } else {
            "http-out"
        };
        let mut fields = out.noted(x.who);
        fields.push(("refused", why.to_owned()));
        cx.print(kind, &fields);
        self.answer(cx, id, status, Some(why), b"", more);
    }

    /// An answer of the out side's own, without a refusal: then the connection closes.
    fn local(&mut self, cx: &mut Ctx<'_>, id: ClientId, status: u16, why: &str) {
        let body = format!("{why}\n");
        self.answer(cx, id, status, None, body.as_bytes(), &[]);
    }

    /// An answer of the out side's own; `refused`: a refusal by the box's rules, which carries
    /// `bramble-refused`; `more`: fields beside it (`retry-after`).
    fn answer(
        &mut self,
        cx: &mut Ctx<'_>,
        id: ClientId,
        status: u16,
        refused: Option<&str>,
        body: &[u8],
        more: &[(String, Vec<u8>)],
    ) {
        let mut fields = vec![("Content-Type".to_owned(), b"text/plain".to_vec())];
        if let Some(why) = refused {
            fields.push((REFUSED.to_owned(), why.as_bytes().to_vec()));
        }
        fields.extend_from_slice(more);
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

/// Whether `ip` is in this box's app subnet `subnet`.
fn ours(subnet: Option<Prefix>, ip: IpAddr) -> bool {
    match (subnet, ip) {
        (Some(s), IpAddr::V6(v6)) => s.contains(v6),
        _ => false,
    }
}

/// The origin an app signs as its request's `host` (decision 0075, section 2): its scheme and
/// authority, the port only when it is not the scheme's own.
fn origin(target: &Target) -> String {
    let own = match target.scheme {
        Scheme::Http => 80,
        _ => 443,
    };
    let port = target.port();
    if port == own {
        format!("{}://{}", target.scheme.as_str(), target.host())
    } else {
        format!("{}://{}:{port}", target.scheme.as_str(), target.host())
    }
}

/// 64 hex digits as 32 bytes.
fn unhex32(text: &[u8]) -> Option<[u8; 32]> {
    let digit = |c: u8| (c as char).to_digit(16).and_then(|d| u8::try_from(d).ok());
    if text.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (o, pair) in out.iter_mut().zip(text.chunks(2)) {
        let (hi, lo) = (pair.first().copied()?, pair.get(1).copied()?);
        *o = digit(hi)? * 16 + digit(lo)?;
    }
    Some(out)
}

/// How long a `Prefer: wait=<seconds>` (RFC 7240, section 4.3) lets an answer wait, in ms: at most
/// [`HELD_WAIT`], 0 without one.
fn held_wait(prefer: Option<&str>) -> u64 {
    prefer
        .and_then(|p| {
            p.split([',', ';'])
                .find_map(|p| p.trim().strip_prefix("wait="))
        })
        .and_then(|s| s.parse::<u64>().ok())
        .map_or(0, |s| s.saturating_mul(1_000).min(HELD_WAIT))
}

/// When an exchange's phase runs out, if it can.
fn deadline(x: &Exchange) -> Option<u64> {
    let limit = match &x.phase {
        Phase::Head | Phase::Body(..) => HEAD_TIME,
        Phase::Connecting(out) | Phase::Waiting(out, _) => out.wait,
        Phase::Closing | Phase::TunnelConnecting(_) | Phase::TunnelWaiting(..) => ANSWER_TIME,
        Phase::Socket(_) => SOCKET_IDLE,
        Phase::Held(w) => w.wait,
        Phase::Tunnel(t) => {
            let lasts = (x.since + SOCKET_IDLE).min(t.opened + TUNNEL_LIFE);
            return Some(t.asked_until.unwrap_or(lasts));
        }
    };
    let from = match x.phase {
        Phase::Head | Phase::Body(..) => x.started,
        _ => x.since,
    };
    Some(from + limit)
}

/// The fields of an answer that are passed back: without its framing, its connection's and any
/// named `bramble-*` (the box's own, `bramble-refused` and the edge's `bramble-edge` among them).
fn passed_back(answer: &Answer) -> Vec<(String, Vec<u8>)> {
    answer
        .fields
        .iter()
        .filter(|(n, _)| {
            !ANSWER_OWN.iter().any(|o| n.eq_ignore_ascii_case(o))
                && !n
                    .get(..8)
                    .is_some_and(|p| p.eq_ignore_ascii_case("bramble-"))
        })
        .cloned()
        .collect()
}

/// A lease kind's words from the edge (`bramble-edge-words`), fit for `bramble-refused` and a
/// line: printable ASCII alone, at most 200 bytes.
fn edge_words(said: &str) -> String {
    said.chars()
        .filter(|c| matches!(c, ' '..='~'))
        .take(200)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests;
