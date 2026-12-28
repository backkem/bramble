//! The node's host loop: links, the consumers that use them, the state store and the owner's
//! commands, in one value that does no I/O itself.
//!
//! The component's glue feeds it what happened (a link came up, a frame arrived or was
//! written, a line on stdin, time passed) and carries out the [`Effect`]s it returns, in order.
//! Writes to the state store are not effects: the host makes them itself, through
//! [`StateStore`], during the call, so a write is durable before any effect after it is
//! carried out.
//!
//! # Consumers
//!
//! Gossip (channel 1), the shared map (channel 2), the object store (channel 3), the app
//! network (channel 4) and the apps (channel 5), each found by its channel, its store prefix and
//! its command words (`consumer.rs`). A command line goes to the consumer whose words include
//! its first word; `stats` is the host's own.
//!
//! # The app host
//!
//! The apps consumer asks for replicas to be started and stopped (`Request::StartReplica`,
//! `Request::StopReplica`); the host hands them to its app host (`apphost.rs`), which asks the
//! fabric ([`Effect::ReplicaStart`], [`Effect::ReplicaStop`], [`Effect::ReplicaPoll`]) and probes
//! the replicas over the client connections ([`apphost::PROBE_BIT`]). What becomes of a replica
//! the host tells every consumer as a note (`Note::Replica`), served like a consumer's.
//!
//! # Ways in from clients
//!
//! The store interface (`clients.rs`) and the layer 7 router (`ingress.rs`) share the glue's
//! client connections: the router's ids carry [`ingress::INGRESS_BIT`], and the host hands each
//! report to whichever owns it. The router also asks for connections of its own, to replicas
//! ([`Effect::ClientConnect`]).
//!
//! # Cross-consumer effects
//!
//! Consumers never call each other; one tells the others a note (`Request::Tell`) and the
//! host delivers it. Everything one call sets off is served from one queue, in this order:
//!
//! 1. **Requests in order.** The requests of the call are served first to last. Stores and
//!    forgets in a row are written together, durably, before the next request that is not a
//!    write: so a note (like a send) told after a write is delivered only once the write is
//!    durable.
//! 2. **A note goes to every other consumer, in channel order** (gossip, the shared map, the
//!    object store), when the queue reaches it. What each hearer returns is appended to the end
//!    of the queue, in that order: notes are delivered breadth first, never inside another
//!    consumer's call.
//! 3. **Link notices last.** When the queue is empty, the next link notice (a channel reset,
//!    a link down) is delivered to its consumer, and its requests are served the same way; the
//!    call ends when the queue and the notices are both empty.
//!
//! The rules depend only on the order of requests, so one call's effects come out the same on
//! every run (`host/tests.rs` checks a put's sequence, and that two runs give the same lines).
//! A put of an object, for example: the store keeps the bytes on its disk and asks for the
//! index write; the map writes its record, durably, then answers `Written` and tells the entry;
//! the store prints `stored`, and offers the object to its holders.
//!
//! # Queues
//!
//! Every link has one queue per channel, each of at most [`QUEUE_BYTES`], and the host hands
//! the glue at most [`WINDOW`] frames of a link that the glue has not yet reported taken by
//! karyon ([`Host::sent`]). When there is room it takes the control channel's next frame
//! first, and otherwise the next consumer channel in turn, one frame each: a consumer that
//! queues a great deal delays another's frame by at most one frame of its own per turn, and
//! never fills another's queue.
//!
//! A frame that does not fit its queue is dropped, and that consumer's channel on that link is
//! **reset**: the consumer hears at once that the link went down, the host queues a reset
//! message behind what is already queued (and drops whatever else the consumer sends to that
//! peer meanwhile), and once the reset message has gone the consumer hears that the link came
//! up. The far end's consumer hears the same when the reset message arrives. The machines never
//! block on a send and never see a full queue; they see a link that went down and came back,
//! which each already handles (the shared map repairs what was dropped; gossip sends its hello
//! again). The link itself stays up, and other channels never notice. A control queue that
//! overflows ends the link: only a peer that reads nothing for a long time fills it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::net::{IpAddr, SocketAddr};

use bramble_access::Reach;
use bramble_facts::Facts;
use bramble_gossip::Time;
use bramble_keys::NodeId;

use crate::apphost::{self, AppHost, ReplicaSpec};
use crate::apps::Apps;
use crate::clients::{self, ClientId, Clients};
use crate::config::NodeConfig;
use crate::consumer::{Consumer, Note, Request};
use crate::forward::{self, Forward};
use crate::front::FrontPlan;
use crate::gossip::{self, Gossip};
use crate::ingress::{self, Door, Ingress};
use crate::lan::{Advert, Change as LanChange, Lan};
use crate::lines::{event_line, words};
use crate::link::{self, Channel, Control};
use crate::net::{Net, RouterPlan};
use crate::objects::{self, Objects};
use crate::state::{self, State};
use crate::store::{self, Change, Entropy, ObjectDisk, StateStore, StoreError};
use crate::tunnels::{TunnelOp, TunnelPage, TunnelState};
use crate::workbench::{self, Workbench};

/// How long a dial may go unanswered before the host counts it failed, in ms: a safety net
/// only, since the transport reports every dial's end within karyon's handshake timeout.
pub const DIAL_TIMEOUT: u64 = 10_000;
/// The first wait before dialing an address again after a failure, in ms; it doubles on
/// every failure in a row.
pub const BACKOFF_MIN: u64 = 200;
/// The longest wait between dials of one address, in ms.
pub const BACKOFF_MAX: u64 = 5_000;
/// At boot each address is first dialed within this many ms, drawn at random, so that boxes
/// started together do not all dial each other at the same instant. The addresses known at
/// boot are dialed by karyon itself (`dial_peers`, [`Host::boot_dials`]); this spreads an
/// address added later.
pub const START_JITTER: u64 = 100;
/// The most bytes queued for one channel of one link. A frame always fits an empty queue; one
/// that would take a queue past this resets the channel on that link.
pub const QUEUE_BYTES: usize = 1 << 20;
/// The most frames of one link handed to the glue and not yet reported written.
pub const WINDOW: usize = 2;

/// The channels with a queue: control, then the consumers'.
const CHANNELS: [Channel; 6] = [
    Channel::CONTROL,
    Channel::GOSSIP,
    Channel::STATE,
    Channel::STORE,
    Channel::NET,
    Channel::APPS,
];
/// The consumers' channels, in the order they hear of links and notes.
const CONSUMERS: [Channel; 5] = [
    Channel::GOSSIP,
    Channel::STATE,
    Channel::STORE,
    Channel::NET,
    Channel::APPS,
];

/// Something for the glue to carry out, in the order given.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Effect {
    /// Have karyon dial `to` (through its discovery); report how the dial ended with
    /// [`Host::dialed`], and a link that comes of it with [`Host::link_up`].
    Dial {
        /// The address.
        to: SocketAddr,
    },
    /// Send one frame to `peer`, after the ones before it; report with [`Host::sent`] once
    /// karyon has taken it.
    Send {
        /// The peer.
        peer: NodeId,
        /// The frame: a channel byte and the payload ([`link::frame`]).
        frame: Vec<u8>,
    },
    /// End karyon's session with `peer`. Its consumers heard the link go down already; the
    /// session's end is reported with [`Host::link_down`] all the same.
    Close {
        /// The peer.
        peer: NodeId,
    },
    /// The node takes and dials no more links, and ends every session it has, karyon's own way: each
    /// peer is told. Every link's consumers heard it go down already.
    CloseLinks,
    /// Print this event line on stdout.
    Print(String),
    /// Read up to `max` bytes from the store interface's connection `client`; report them with
    /// [`Host::client_bytes`], or its end with [`Host::client_eof`]. At most one read per
    /// connection is asked at a time.
    ClientRead {
        /// The connection.
        client: ClientId,
        /// The most bytes to read.
        max: u32,
    },
    /// Write `bytes` on `client`, after the ones before; report with [`Host::client_written`],
    /// or [`Host::client_gone`] if the write fails.
    ClientWrite {
        /// The connection.
        client: ClientId,
        /// The bytes.
        bytes: Vec<u8>,
    },
    /// Close `client` once the writes handed before are written (a FIN). Nothing more is
    /// reported about it; what it still sends may be read and dropped for a moment, so that the
    /// client reads the answer rather than a reset.
    ClientClose {
        /// The connection.
        client: ClientId,
    },
    /// Drop `client` now, written or not. Nothing more is reported about it.
    ClientDrop {
        /// The connection.
        client: ClientId,
    },
    /// Open a TCP connection to `to` for the layer 7 router, named `client`; report it with
    /// [`Host::client_connected`] or [`Host::client_connect_failed`]. Once it is up it is read,
    /// written and closed as an accepted client is. A [`Effect::ClientDrop`] before it is up
    /// gives it up.
    ClientConnect {
        /// The node's name for it.
        client: ClientId,
        /// The replica's address.
        to: SocketAddr,
        /// The local address to connect from, if not the one the netstack picks: the node's
        /// system address, which every box routes back across sites (decision 0026).
        from: Option<SocketAddr>,
        /// Whether the netstack asks the far end, while it is quiet, if it is still there (a device beside the
        /// workbench, which may crash in the middle of an answer): the connection ends if it is not.
        watched: bool,
    },
    /// Make the box's router this, through `bramble:node/fabric` (decision 0015). A failure is
    /// no reason to stop: the glue reports it as a line.
    ProgramRouter(RouterPlan),
    /// Start this replica on the box's app segment, through `bramble:node/fabric` (decision
    /// 0017); report the fabric's answer with [`Host::replica_started`].
    ReplicaStart(ReplicaSpec),
    /// Stop the replica `name` after `grace` ms, and remove it. No answer; a failure is a line.
    ReplicaStop {
        /// Its name on this box.
        name: String,
        /// How long it keeps running first, in ms.
        grace: u32,
    },
    /// Ask the fabric which replicas it runs on this box; report with
    /// [`Host::replicas_polled`].
    ReplicaPoll,
    /// Hand the fabric the bytes of the image by reference `image` (`sha256:<hex>`), read from
    /// the store and checked against its name (decision 0070); report the fabric's answer with
    /// [`Host::image_supplied`].
    ImageSupply {
        /// The image reference.
        image: String,
        /// The component's bytes.
        bytes: Vec<u8>,
    },
    /// The fabric need no longer keep the image by reference `image`: no replica of this box
    /// names it. No answer; a failure is a line.
    ImageRelease(String),
    /// Add or remove a tunnel on the box's router, through `bramble:node/fabric` (decision
    /// 0019). From the first one on, the glue follows the router's tunnel events and reports
    /// them with [`Host::tunnel_events`]. A failure is a line.
    Tunnel(TunnelOp),
    /// Ask the fabric for the router's tunnels as they are now; report with
    /// [`Host::tunnels_listed`].
    ListTunnels,
    /// Make the box's front this, or remove it (`None`), through `bramble:node/fabric`
    /// (decision 0030). While the box has a front, the glue follows what it says it holds and
    /// reports it with [`Host::front_events`]. A failure is a line.
    Front(Option<FrontPlan>),
    /// Start the box's device of this role on its system segment, as its embedder declared it,
    /// through `bramble:node/fabric`'s `start-device` (decision 0067: `edge`, the box's HTTP
    /// edge device). No answer; a failure is a line.
    StartDevice(String),
    /// Make `call` of the box's sign-in device at `to`, from the node's own address on its system
    /// segment (decision 0091); report with [`Host::sign_in_answered`] and `id`.
    SignIn {
        /// The call's id, for its answer.
        id: u64,
        /// Where the device listens.
        to: SocketAddr,
        /// The call.
        call: bramble_sign_in_lease::Call,
    },
    /// The node cannot go on (its state store failed); the glue stops it with this reason.
    Stop(String),
}

/// Why the node could not boot.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BootError {
    /// The state store failed.
    Store(StoreError),
    /// Gossip's blob (`gossip/held`) does not decode. The node does not make a new key in its
    /// place: that is the owner's decision, by clearing the store.
    Stored(bramble_gossip::Error),
    /// The shared map's replica would not boot.
    State(bramble_state::Error),
    /// The object disk could not be listed.
    Disk(StoreError),
    /// The object store would not boot.
    Objects(bramble_store::Error),
}

impl fmt::Display for BootError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BootError::Store(e) => write!(f, "state store: {e}"),
            BootError::Stored(e) => write!(f, "gossip/held: {e}"),
            BootError::State(e) => write!(f, "shared map: {e}"),
            BootError::Disk(e) => write!(f, "object disk: {e}"),
            BootError::Objects(e) => write!(f, "object store: {e}"),
        }
    }
}

impl std::error::Error for BootError {}

/// A peer's link while karyon holds a session with it: its frames waiting to be handed over.
struct Link {
    outbox: Outbox,
}

/// How a link came up, as the glue saw karyon's session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkInfo {
    /// The peer dialed this node.
    pub inbound: bool,
    /// The peer's address, as the session knows it.
    pub remote: Option<SocketAddr>,
}

/// How a dial of the host's ended, as the transport saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Dialed {
    /// The node at the address proved its id.
    Proved(NodeId),
    /// The address is this node's own.
    Myself,
    /// No connection, or no proof.
    Failed,
}

/// A link's frames waiting to be handed to the glue, by channel.
#[derive(Default)]
struct Outbox {
    queues: [Queue; CHANNELS.len()],
    /// Frames handed to the glue and not yet reported written.
    in_flight: usize,
    /// The index of the consumer channel served last.
    turn: usize,
}

#[derive(Default)]
struct Queue {
    /// Frames, and whether each is the reset message that ends a reset.
    frames: VecDeque<(Vec<u8>, bool)>,
    bytes: usize,
    /// The channel is being reset: its consumer believes the link down.
    reset: bool,
}

/// What the host counts per channel, for `stats`.
#[derive(Clone, Copy, Default)]
struct Counters {
    sent_frames: u64,
    sent_bytes: u64,
    received_frames: u64,
    received_bytes: u64,
    /// Frames dropped: past a full queue, or during a reset.
    dropped: u64,
    resets: u64,
    remote_resets: u64,
    /// Frames from a peer that is not a member, on a channel only members may speak.
    refused: u64,
    /// The most bytes one queue of this channel held.
    queue_peak: usize,
}

/// Something a consumer must hear about a link, outside any request it made.
enum Notice {
    Down(Channel, NodeId),
    Up(Channel, NodeId),
}

/// An address to dial, and when.
struct Target {
    addr: SocketAddr,
    /// Since when a dial of it is under way, if one is.
    dialing: Option<Time>,
    /// When it may be dialed next.
    next: Time,
    /// The wait after the next failure.
    backoff: u64,
    /// The node last found there. While a link to it is up, the address is not dialed.
    known: Option<NodeId>,
    /// The address is this node's own; never dialed again.
    is_self: bool,
}

/// The node: links, consumers, the state store and the owner's commands.
///
/// See the crate docs for the rules it keeps.
pub struct Host<S, D, E> {
    store: S,
    entropy: E,
    now: Time,
    id: NodeId,
    gossip: Gossip,
    state: State,
    objects: Objects<D>,
    net: Net,
    apps: Apps,
    /// The box's replicas.
    apphost: AppHost,
    /// The store interface's connections, if the interface is on.
    clients: Option<Clients>,
    /// The layer 7 router's out side, if it is on (decision 0067).
    forward: Option<Forward>,
    /// The box's sign-in device, if it has one (decision 0091).
    sign_in: Option<crate::signin::Device>,
    /// The box's workbench (decision 0096): what the core is told of it.
    workbench: Option<Workbench>,
    /// The owner's sign-in calls the device has not answered yet, by id.
    sign_in_calls: BTreeMap<u64, bramble_sign_in_lease::Call>,
    next_sign_in: u64,
    /// This node's contact, if it has one: its id, system address and outer address.
    own_contact: Option<String>,
    /// The layer 7 router's connections, if it is on.
    ingress: Option<Ingress>,
    /// What the host served, in order, for the tests of cross-consumer order.
    #[cfg(test)]
    journal: Vec<String>,
    /// The link of each peer karyon holds a session with.
    links: BTreeMap<NodeId, Link>,
    /// The members, as gossip last told them from the access core: the LAN dials them. Who may
    /// speak on the channels other than gossip's is the core's to say, asked at each frame.
    members: BTreeSet<NodeId>,
    /// This box's own addresses: its interfaces', `listen`'s and its system address. A
    /// node never dials them (decision 7 in `PLAN.md`).
    own: BTreeSet<IpAddr>,
    targets: Vec<Target>,
    /// The boxes heard on the LAN, and this box's links' port as it says it there (decision 0054).
    lan: Lan,
    lan_port: u16,
    notices: VecDeque<Notice>,
    counters: [Counters; CHANNELS.len()],
    stopped: bool,
    /// The host said `close`: every link was closed, none is taken or dialed any more.
    closing: bool,
    /// The box's wall clock, in ms since the Unix epoch.
    wall: fn() -> u64,
}

impl<S: StateStore, D: ObjectDisk, E: Entropy> Host<S, D, E> {
    /// Boots the node at `now` from what `store` holds: gossip's stored state if there is any,
    /// or a new key from `entropy`, and the shared map's records; and the object store from
    /// what `disk` holds. `wall` reads the box's wall clock, in ms since the Unix epoch: the
    /// shared map dates each write by it (decision 0033).
    pub fn boot(
        config: NodeConfig,
        mut store: S,
        disk: D,
        mut entropy: E,
        wall: fn() -> u64,
        now: Time,
    ) -> Result<(Self, Vec<Effect>), BootError> {
        let blob = store.get(gossip::HELD).map_err(BootError::Store)?;
        let old = store.get(gossip::OLD).map_err(BootError::Store)?;
        let kept = store::scan_all(&mut store, gossip::RECORDS).map_err(BootError::Store)?;
        let mut key = [0; 32];
        entropy.fill(&mut key);
        let (gossip, gossip_requests) =
            Gossip::boot(blob.as_deref(), old.as_deref(), &kept, key, wall, now)
                .map_err(BootError::Stored)?;
        let id = gossip.node().node_id();
        let records = store::scan_all(&mut store, state::PREFIX).map_err(BootError::Store)?;
        let entries = records.len();
        let mut facts = Facts::new().with_name(config.name.clone());
        if let Some(site) = &config.site {
            facts = facts.with_site(site.clone());
        }
        if config.front.is_some() {
            facts = facts.with_front();
        }
        if config.low_power {
            facts = facts.with_low_power();
        }
        if config.ephemeral {
            facts = facts.with_ephemeral();
        }
        if config.runs_images {
            facts = facts.with_runs_images();
        }
        let (state, state_requests) =
            State::boot(id, records, facts, wall, now).map_err(BootError::State)?;
        let (objects, held) = Objects::boot(id, disk, now).map_err(|e| match e {
            objects::BootError::Disk(e) => BootError::Disk(e),
            objects::BootError::Store(e) => BootError::Objects(e),
        })?;
        let clients = config.http.map(|_| Clients::new(wall));
        let ingress = config.ingress.map(|_| Ingress::default());
        let apphost = AppHost::new(config.net_transit.is_some(), config.apps_store, id, now)
            .with_site(config.site.as_ref().map(ToString::to_string))
            .with_memory(config.memory)
            .with_out(config.out_for_apps())
            // The sign-in device (decision 0091): read from the store by its hash, then started.
            .with_device(
                config
                    .sign_in
                    .as_ref()
                    .map(|d| ("sign-in".to_owned(), d.image.clone())),
            );
        let mut own: BTreeSet<IpAddr> = config.own.iter().copied().collect();
        own.extend(config.system.map(|s| IpAddr::V6(*s.ip())));
        if !config.listen.ip().is_unspecified() {
            own.insert(config.listen.ip());
        }
        // A signed request names the address it was signed for: one of these, or the one the
        // box's replicas reach its store at (decision 0052).
        let mut addressed = own.clone();
        addressed.extend(config.apps_store.map(|s| s.ip()));
        addressed.extend(
            config
                .http
                .map(|s| s.ip())
                .filter(|ip| !ip.is_unspecified()),
        );
        let clients = clients.map(|c| c.addressed(addressed).granted(config.app_grant.clone()));
        let listen_port = config.listen.port();
        let out_for_apps = config.out_for_apps();
        let forward = config.http_out.map(|listen| {
            Forward::new(
                forward::Setup {
                    listen,
                    edge: config.http_edge,
                    rules: config.meeting.clone().into_iter().collect(),
                    // The sign-in device's tunnel after the owner's rules: the node's own (0091).
                    out_rules: config
                        .out_rules
                        .iter()
                        .chain(config.sign_in.as_ref().map(|d| &d.rule))
                        .cloned()
                        .collect(),
                    apps: out_for_apps,
                    workbench: config.workbench.clone(),
                },
                wall(),
            )
        });
        let own_contact = match (config.system, config.outer) {
            (Some(system), Some(outer)) => Some(
                crate::config::Contact {
                    node: id,
                    system,
                    outer,
                }
                .to_string(),
            ),
            _ => None,
        };
        let start_edge = config.http_edge.is_some();
        let meet = config.meet;
        let net = Net::new(id, config.net_transit)
            .between_sites(config.system, config.outer, config.contact)
            .with_front(config.front, config.site.as_ref().map(|s| s.as_str()))
            .with_way_out(start_edge || meet);
        let mut host = Host {
            store,
            entropy,
            now,
            id,
            gossip,
            state,
            objects,
            net,
            apps: Apps::new(id)
                .with_grant(config.app_grant.clone())
                .with_page_port(config.page_port),
            apphost,
            clients,
            ingress,
            forward,
            own_contact,
            sign_in: config.sign_in.clone(),
            workbench: config.workbench.clone(),
            sign_in_calls: BTreeMap::new(),
            next_sign_in: 0,
            #[cfg(test)]
            journal: Vec::new(),
            links: BTreeMap::new(),
            members: BTreeSet::new(),
            own,
            targets: Vec::new(),
            lan: Lan::default(),
            lan_port: listen_port,
            notices: VecDeque::new(),
            counters: [Counters::default(); CHANNELS.len()],
            stopped: false,
            closing: false,
            wall,
        };
        // The configured peers, then the contact at its system address (decision 0019): karyon
        // dials them at its start (`boot_dials`), so each counts as dialed from now.
        // A peer at one of the box's own addresses is left out (decision 7 in `PLAN.md`).
        let contact = config.contact.map(|c| SocketAddr::V6(c.system));
        let mut left_out = Vec::new();
        for addr in config.peers.into_iter().chain(contact) {
            if host.own.contains(&addr.ip()) {
                left_out.push(addr);
                continue;
            }
            host.add_target(addr);
            if let Some(t) = host.targets.iter_mut().find(|t| t.addr == addr) {
                t.dialing = Some(now);
            }
        }
        let mut out = vec![Effect::Print(event_line(
            "booted",
            &[
                ("node", id.to_string()),
                (
                    "stored",
                    if blob.is_some() { "yes" } else { "no" }.to_owned(),
                ),
                ("entries", entries.to_string()),
                ("objects", held.to_string()),
            ],
        ))];
        out.extend(left_out.into_iter().map(|addr| {
            Effect::Print(event_line(
                "peer-left-out",
                &[
                    ("address", addr.to_string()),
                    ("reason", "own-address".to_owned()),
                ],
            ))
        }));
        if start_edge {
            // The box's way out: its HTTP edge device, started through the fabric (decision 0067).
            out.push(Effect::StartDevice("edge".to_owned()));
        }
        // The workbench its owner brought, and the devices beside it (decision 0096).
        let brought = host.workbench.iter().flat_map(Workbench::at_boot);
        out.extend(brought.map(Effect::StartDevice));
        if meet {
            // The place's two outsides (decision 0067, section 12.2): its meeting device, then
            // its home router, whose port 1 is cabled to the meeting device's.
            out.push(Effect::StartDevice("meeting".to_owned()));
            out.push(Effect::StartDevice("home".to_owned()));
        }
        let mut requests = tag(Channel::GOSSIP, gossip_requests);
        requests.extend(tag(Channel::STATE, state_requests));
        host.serve(requests, &mut out);
        Ok((host, out))
    }

    /// This node's id.
    pub fn node_id(&self) -> NodeId {
        self.id
    }

    /// The node's secret key: karyon runs under it, and the transport proves it (decision D3).
    pub fn secret_key(&self) -> &bramble_keys::SecretKey {
        self.gossip.node().secret_key()
    }

    /// The addresses known at boot, which karyon dials itself when it starts (`dial_peers`):
    /// the configured peers, then the contact. Each counts as being dialed from the boot on.
    pub fn boot_dials(&self) -> Vec<SocketAddr> {
        self.targets.iter().map(|t| t.addr).collect()
    }

    /// A dial of `to` ended ([`Effect::Dial`], or one of [`boot_dials`](Self::boot_dials)).
    pub fn dialed(&mut self, now: Time, to: SocketAddr, outcome: Dialed) -> Vec<Effect> {
        self.advance(now);
        let out = Vec::new();
        if self.stopped {
            return out;
        }
        if let Some(i) = self.targets.iter().position(|t| t.addr == to) {
            self.targets[i].dialing = None;
            match outcome {
                Dialed::Myself => self.targets[i].is_self = true,
                Dialed::Proved(peer) => {
                    // If no session comes of it (refused, or a duplicate karyon closed), the
                    // address is dialed again after the least backoff.
                    let wait = self.jitter(BACKOFF_MIN);
                    let t = &mut self.targets[i];
                    t.known = Some(peer);
                    t.backoff = BACKOFF_MIN;
                    t.next = Time::from_millis(self.now.as_millis() + BACKOFF_MIN + wait);
                }
                Dialed::Failed => self.failed(i),
            }
        }
        out
    }

    /// Target `i`'s dial failed: dial it again after its backoff, halved and jittered.
    fn failed(&mut self, i: usize) {
        let backoff = self.targets[i].backoff;
        let wait = backoff / 2 + self.jitter(backoff / 2);
        let t = &mut self.targets[i];
        t.dialing = None;
        t.next = Time::from_millis(self.now.as_millis() + wait);
        t.backoff = (backoff * 2).min(BACKOFF_MAX);
    }

    /// karyon holds a session with `peer` now: a new one, or one that replaced the peer's
    /// earlier session. Either way every consumer hears the link come up.
    pub fn link_up(&mut self, now: Time, peer: NodeId, info: LinkInfo) -> Vec<Effect> {
        self.advance(now);
        let mut out = Vec::new();
        if self.stopped || peer == self.id {
            return out;
        }
        // One that came up as the node closed its links ends with them.
        if self.closing {
            return vec![Effect::Close { peer }];
        }
        let replaced = match self.links.get_mut(&peer) {
            Some(link) => {
                // What the earlier session was handed and did not take is gone with it.
                link.outbox.in_flight = 0;
                true
            }
            None => {
                self.links.insert(
                    peer,
                    Link {
                        outbox: Outbox::default(),
                    },
                );
                false
            }
        };
        for t in &mut self.targets {
            if t.known == Some(peer) {
                t.backoff = BACKOFF_MIN;
            }
        }
        let mut fields = vec![
            ("peer", peer.to_string()),
            ("dir", if info.inbound { "in" } else { "out" }.to_owned()),
            (
                "remote",
                info.remote
                    .map_or_else(|| "?".to_owned(), |r| r.to_string()),
            ),
        ];
        if replaced {
            fields.push(("replaced", "yes".to_owned()));
        }
        out.push(Effect::Print(event_line("link-up", &fields)));
        // Notices of the earlier session not yet heard are void.
        self.notices.retain(|n| match n {
            Notice::Down(_, p) | Notice::Up(_, p) => *p != peer,
        });
        let now = self.now;
        let mut requests = Vec::new();
        for channel in CONSUMERS {
            if let Some(consumer) = self.consumer(channel) {
                requests.extend(tag(channel, consumer.link_up(now, peer)));
            }
        }
        self.serve(requests, &mut out);
        self.pump(peer, &mut out);
        out
    }

    /// karyon's session with `peer` ended: `reason` says why, as far as the glue knows.
    pub fn link_down(&mut self, now: Time, peer: NodeId, reason: &str) -> Vec<Effect> {
        self.advance(now);
        let mut out = Vec::new();
        if self.stopped {
            return out;
        }
        self.drop_link(peer, reason, false, &mut out);
        self.serve(Vec::new(), &mut out);
        out
    }

    /// karyon took one frame for `peer` (the oldest it was handed and had not reported).
    pub fn sent(&mut self, now: Time, peer: NodeId) -> Vec<Effect> {
        self.advance(now);
        let mut out = Vec::new();
        if self.stopped {
            return out;
        }
        if let Some(link) = self.links.get_mut(&peer) {
            link.outbox.in_flight = link.outbox.in_flight.saturating_sub(1);
            self.pump(peer, &mut out);
            self.serve(Vec::new(), &mut out);
        }
        out
    }

    /// A frame arrived from `peer`, on its session.
    ///
    /// **Admission (decision D8).** A peer that is not a member, as the access core says (asked
    /// through gossip), may speak only on gossip's channel, which for a non-member carries the join
    /// exchange and nothing else (`bramble-gossip`, "Peers that are not members"): its frames
    /// on every other channel, resets of them included, are dropped here and counted
    /// (`refused` in `stats`), before any consumer sees them.
    pub fn frame(&mut self, now: Time, peer: NodeId, frame: &[u8]) -> Vec<Effect> {
        self.advance(now);
        let mut out = Vec::new();
        if self.stopped || !self.links.contains_key(&peer) {
            return out;
        }
        let Some((channel, payload)) = link::unframe(frame) else {
            self.drop_link(peer, "malformed frame", true, &mut out);
            self.serve(Vec::new(), &mut out);
            return out;
        };
        if let Some(counters) = self.counters.get_mut(usize::from(channel.byte())) {
            counters.received_frames += 1;
            counters.received_bytes += frame.len() as u64;
        }
        // Whether the peer is a member is the access core's to say.
        let member = self.gossip.is_member(&peer);
        let requests = if channel == Channel::CONTROL {
            match Control::decode(payload) {
                Some(Control::Reset(ch)) if member || ch == Channel::GOSSIP => {
                    self.remote_reset(peer, ch, &mut out);
                }
                Some(Control::Reset(ch)) => self.refuse(ch),
                None => self.drop_link(peer, "unexpected control message", true, &mut out),
            }
            Vec::new()
        } else if !member && channel != Channel::GOSSIP {
            self.refuse(channel);
            Vec::new()
        } else if self.in_reset(peer, channel) {
            // The consumer believes the link down: its messages until the reset are dropped.
            Vec::new()
        } else {
            let now = self.now;
            match self.consumer(channel) {
                Some(consumer) => tag(channel, consumer.message(now, peer, payload.to_vec())),
                // A channel no consumer of this node has: dropped, as a later version's
                // consumer would be by an older node.
                None => Vec::new(),
            }
        };
        self.serve(requests, &mut out);
        out
    }

    /// Counts a frame a non-member sent on a channel only members may speak.
    fn refuse(&mut self, channel: Channel) {
        if let Some(counters) = self.counters.get_mut(usize::from(channel.byte())) {
            counters.refused += 1;
        }
    }

    /// A command line from the owner (without its newline). It goes to the consumer that
    /// answers its first word; `stats` and `overview` are
    /// answered by the host.
    pub fn line(&mut self, now: Time, line: &str) -> Vec<Effect> {
        self.advance(now);
        let mut out = Vec::new();
        if self.stopped {
            return out;
        }
        let words = match words(line) {
            Ok(words) => words,
            Err(reason) => {
                out.push(command_error(reason));
                return out;
            }
        };
        // An owner secret is never taken from a console, and never repeated (decision 0064).
        if words.iter().any(|w| crate::lines::is_owner_secret(w)) {
            out.push(command_error(crate::lines::NEVER_TYPED.to_owned()));
            return out;
        }
        let first = words.first().copied().unwrap_or_default();
        if words == ["stats"] {
            self.stats(&mut out);
            return out;
        }
        if words == ["close"] {
            self.close(&mut out);
            return out;
        }
        if words == ["overview"] {
            let apps = &self.apps;
            let said = self.net.overview(self.now, &|app| apps.placed(app));
            self.serve(vec![(self.net.channel(), said)], &mut out);
            return out;
        }
        if first == "sign-in" {
            self.sign_in_command(&words, &mut out);
            return out;
        }
        if first == "workbench" {
            out.push(self.workbench_command(&words));
            return out;
        }
        if first == "making" {
            // The host's word of what it makes ready (decision 0119, section 5).
            let bench = self.workbench.as_mut();
            let said = bench.map(|bench| bench.making(&words, self.now.as_millis()));
            match said.unwrap_or_else(|| Err("making: this box has no workbench".to_owned())) {
                Ok(starts) => out.extend(starts.map(Effect::StartDevice)),
                Err(why) => out.push(command_error(why)),
            }
            return out;
        }
        let now = self.now;
        let Host {
            gossip,
            state,
            objects,
            net,
            apps,
            entropy,
            ..
        } = self;
        let mut random = |bytes: &mut [u8]| entropy.fill(bytes);
        let consumers: [&mut dyn Consumer; 5] = [gossip, state, objects, net, apps];
        let mut requests = Vec::new();
        let mut known: Vec<&str> = Vec::new();
        let mut found = false;
        for consumer in consumers {
            if consumer.words().contains(&first) {
                let channel = consumer.channel();
                requests = tag(channel, consumer.command(now, &words, &mut random));
                found = true;
                break;
            }
            known.extend(consumer.words());
        }
        if !found {
            known.extend(["close", "overview", "stats", "workbench"]);
            out.push(command_error(format!(
                "{first}: not a command; the commands are {}",
                known.join(", ")
            )));
        }
        self.serve(requests, &mut out);
        // A join just asked for dials the boxes heard of its mesh at once.
        self.lan_dial();
        out
    }

    /// The store interface accepted a connection from `remote`. Returns the node's name for it.
    /// A node whose interface is off, or that stopped, closes it at once.
    pub fn client_accepted(&mut self, now: Time, remote: SocketAddr) -> (ClientId, Vec<Effect>) {
        self.advance(now);
        let mut out = Vec::new();
        if self.clients.is_none() || self.stopped {
            out.push(Effect::ClientDrop { client: 0 });
            return (0, out);
        }
        // What the workbench or a device beside it opens to its node is asked of the core (decisions
        // 0096 and 0104).
        let bench = if (self.workbench.as_ref())
            .is_some_and(|w| w.service_at(remote.ip()).is_some())
        {
            self.state_workbench();
            let wall = (self.wall)();
            let core = self.gossip.core_mut();
            let said = workbench::may_connect(core, wall, remote.ip(), "service", workbench::STORE);
            out.extend(said.line.map(Effect::Print));
            said.yes.err().map(|(_, why)| why)
        } else {
            None
        };
        let Some(clients) = self.clients.as_mut() else {
            return (0, out);
        };
        let refused = bench.or_else(|| refuse_reach(&self.net, remote));
        let service = (self.workbench.as_ref()).and_then(|w| w.service_at(remote.ip()));
        let reach = (
            reach(&self.net, remote),
            service.map(str::to_owned),
            refused,
        );
        let mut o = clients::Out::default();
        let id = clients.accepted(self.now, remote, reach, &mut o);
        self.carry_out(o, &mut out);
        (id, out)
    }

    /// The fabric answered [`Effect::Tunnel`]'s follow: what the router said happened to its
    /// tunnels, or why it could not say.
    pub fn tunnel_events(&mut self, now: Time, page: Result<TunnelPage, String>) -> Vec<Effect> {
        self.advance(now);
        let mut out = Vec::new();
        if self.stopped {
            return out;
        }
        let requests = self.net.tunnel_events(self.now, page);
        self.serve(tag(Channel::NET, requests), &mut out);
        out
    }

    /// The fabric answered [`Effect::Front`]'s follow: the names the box's front said it holds,
    /// as `(LAN name, held name)`, or why it could not say.
    pub fn front_events(
        &mut self,
        now: Time,
        page: Result<Vec<(String, String)>, String>,
    ) -> Vec<Effect> {
        self.advance(now);
        let mut out = Vec::new();
        if self.stopped {
            return out;
        }
        let requests = self.net.front_events(self.now, page);
        self.serve(tag(Channel::NET, requests), &mut out);
        out
    }

    /// The boxes heard on the LAN changed (decision 0054): a line for each change, and a dial of
    /// each box heard that this node has a reason to link to ([`Lan::to_dial`]).
    pub fn lan_changes(&mut self, now: Time, changes: Vec<LanChange>) -> Vec<Effect> {
        self.advance(now);
        let out = self
            .lan
            .take(changes)
            .into_iter()
            .map(Effect::Print)
            .collect();
        if !self.stopped {
            self.lan_dial();
        }
        out
    }

    /// What this box says of itself on its LAN now: its node id, its links' port and its mesh.
    pub fn lan_advert(&self) -> Advert {
        Advert {
            node: self.id,
            port: self.lan_port,
            mesh: self.gossip.mesh(),
        }
    }

    /// Adds the boxes heard that this node has a reason to link to as addresses to dial.
    fn lan_dial(&mut self) {
        let mesh = self.gossip.mesh();
        // A box awaiting its owner's crossing dials the boxes of the mesh it awaits, as a box
        // joining with an invite dials those of the invite's (decision 0081, section 4).
        let joining = self.gossip.joining().or_else(|| self.gossip.awaiting());
        let links = &self.links;
        let to_dial = self
            .lan
            .to_dial(mesh, joining, &self.members, |n| links.contains_key(n));
        for addr in to_dial {
            self.add_target(addr);
        }
    }

    /// The fabric answered [`Effect::ListTunnels`]: the router's tunnels now, or why it could
    /// not say.
    pub fn tunnels_listed(
        &mut self,
        now: Time,
        list: Result<Vec<TunnelState>, String>,
    ) -> Vec<Effect> {
        self.advance(now);
        let mut out = Vec::new();
        if self.stopped {
            return out;
        }
        let requests = self.net.tunnels_listed(self.now, list);
        self.serve(tag(Channel::NET, requests), &mut out);
        out
    }

    /// `workbench`, `workbench shut` and `workbench open`: whether the workbench may connect to anything
    /// (decision 0096, section 7). What it has open ends within the ten seconds its yes lasts.
    fn workbench_command(&mut self, words: &[&str]) -> Effect {
        let Some(bench) = &mut self.workbench else {
            return command_error(
                "this box has no workbench: start it with brambled --workbench".to_owned(),
            );
        };
        match words {
            [_] => {}
            [_, "shut"] => bench.set_shut(true, self.gossip.core_mut()),
            [_, "open"] => bench.set_shut(false, self.gossip.core_mut()),
            _ => {
                return command_error(
                    "workbench: expected `workbench`, `workbench shut` or `workbench open`"
                        .to_owned(),
                );
            }
        }
        let out = if bench.is_shut() { "shut" } else { "open" };
        Effect::Print(event_line(
            "reply",
            &[("command", "workbench".to_owned()), ("out", out.to_owned())],
        ))
    }

    /// The owner's `sign-in` command (decision 0091): the call it makes of the box's sign-in
    /// device, or why not.
    fn sign_in_command(&mut self, words: &[&str], out: &mut Vec<Effect>) {
        let Some(device) = &self.sign_in else {
            out.push(command_error(
                "this box has no sign-in device: start it with brambled --sign-in".to_owned(),
            ));
            return;
        };
        let call = match crate::signin::command(words) {
            Ok(call) => call,
            Err(why) => {
                out.push(command_error(why));
                return;
            }
        };
        self.next_sign_in = self.next_sign_in.wrapping_add(1);
        let id = self.next_sign_in;
        self.sign_in_calls.insert(id, call.clone());
        out.push(Effect::SignIn {
            id,
            to: device.at(),
            call,
        });
    }

    /// The sign-in device answered [`Effect::SignIn`] `id`: its status and body, or why it did
    /// not. The owner's reply line says it.
    pub fn sign_in_answered(
        &mut self,
        now: Time,
        id: u64,
        answered: Result<(u16, Vec<u8>), String>,
    ) -> Vec<Effect> {
        self.advance(now);
        let Some(call) = self.sign_in_calls.remove(&id) else {
            return Vec::new();
        };
        let host = self.sign_in.as_ref().map_or("", |d| d.host.as_str());
        vec![Effect::Print(crate::signin::reply(&call, host, answered))]
    }

    /// The fabric answered [`Effect::ReplicaStart`] for the replica `name`.
    pub fn replica_started(
        &mut self,
        now: Time,
        name: &str,
        result: Result<(), String>,
    ) -> Vec<Effect> {
        self.with_apphost(now, |a, cx| a.started(cx, name, result))
    }

    /// The fabric answered [`Effect::ImageSupply`] for the image `image`.
    pub fn image_supplied(
        &mut self,
        now: Time,
        image: &str,
        result: Result<(), String>,
    ) -> Vec<Effect> {
        self.with_apphost(now, |a, cx| a.supplied(cx, image, result))
    }

    /// The fabric answered [`Effect::ReplicaPoll`]: the replicas it runs on this box, by name,
    /// and their phases; or why it could not say.
    pub fn replicas_polled(
        &mut self,
        now: Time,
        listed: Result<Vec<(String, apphost::Phase)>, String>,
    ) -> Vec<Effect> {
        self.with_apphost(now, |a, cx| a.polled(cx, listed))
    }

    /// Runs `f` on the app host, then carries out what it asked: its effects, then what became
    /// of replicas, told to the consumers.
    fn with_apphost(
        &mut self,
        now: Time,
        f: impl FnOnce(&mut AppHost, &mut apphost::Ctx),
    ) -> Vec<Effect> {
        self.advance(now);
        let mut out = Vec::new();
        if self.stopped {
            return out;
        }
        let mut cx = apphost::Ctx::new(self.now, self.net.subnet());
        f(&mut self.apphost, &mut cx);
        let requests = self.apphost_requests(cx, &mut out);
        self.serve(requests, &mut out);
        out
    }

    /// What the app host asked in `cx`: its effects, put in `out`; then, as requests to serve,
    /// what became of replicas (told to the consumers) and its reads of the store.
    fn apphost_requests(
        &mut self,
        cx: apphost::Ctx,
        out: &mut Vec<Effect>,
    ) -> Vec<(Channel, Request)> {
        out.extend(cx.effects);
        for (app, why) in cx.whys {
            self.apps.failed(app, why);
        }
        let mut requests = replica_notes(cx.reports);
        let now = self.now;
        for (token, op) in cx.reads {
            requests.extend(tag(Channel::STORE, self.objects.client(now, token, op)));
        }
        requests
    }

    /// The layer 7 router accepted a connection from `remote`. Returns the node's name for it.
    /// A node whose router is off, or that stopped, drops it at once.
    pub fn ingress_accepted(
        &mut self,
        now: Time,
        door: Door,
        remote: SocketAddr,
    ) -> (ClientId, Vec<Effect>) {
        let mut id = ingress::INGRESS_BIT;
        let out = self.with_ingress(now, |i, cx| id = i.accepted(cx, door, remote));
        if id == ingress::INGRESS_BIT {
            return (id, vec![Effect::ClientDrop { client: id }]);
        }
        (id, out)
    }

    /// The layer 7 router's out side accepted a connection from `remote`, a device of the box's
    /// own (decision 0067). Returns the node's name for it. A node whose out side is off, or
    /// that stopped, drops it at once.
    pub fn forward_accepted(&mut self, now: Time, remote: SocketAddr) -> (ClientId, Vec<Effect>) {
        self.out_accepted(now, remote, forward::Listener::System)
    }

    /// The out side's listener for this box's apps accepted a connection from `remote`, a
    /// replica's, it may be (decision 0075). As [`forward_accepted`](Self::forward_accepted).
    pub fn forward_app_accepted(
        &mut self,
        now: Time,
        remote: SocketAddr,
    ) -> (ClientId, Vec<Effect>) {
        self.out_accepted(now, remote, forward::Listener::Apps)
    }

    fn out_accepted(
        &mut self,
        now: Time,
        remote: SocketAddr,
        listener: forward::Listener,
    ) -> (ClientId, Vec<Effect>) {
        let mut id = forward::FORWARD_BIT;
        let out = self.with_forward(now, |f, cx| id = f.accepted(cx, remote, listener));
        if id == forward::FORWARD_BIT {
            return (id, vec![Effect::ClientDrop { client: id }]);
        }
        (id, out)
    }

    /// The connection [`Effect::ClientConnect`] asked for is up.
    pub fn client_connected(&mut self, now: Time, client: ClientId) -> Vec<Effect> {
        if AppHost::owns(client) {
            return self.with_apphost(now, |a, cx| a.connected(cx, client));
        }
        if Forward::owns(client) {
            return self.with_forward(now, |f, cx| f.connected(cx, client));
        }
        self.with_ingress(now, |i, cx| i.connected(cx, client))
    }

    /// The connection [`Effect::ClientConnect`] asked for could not be made.
    pub fn client_connect_failed(&mut self, now: Time, client: ClientId) -> Vec<Effect> {
        if AppHost::owns(client) {
            return self.with_apphost(now, |a, cx| a.connect_failed(cx, client));
        }
        if Forward::owns(client) {
            return self.with_forward(now, |f, cx| f.connect_failed(cx, client));
        }
        self.with_ingress(now, |i, cx| i.connect_failed(cx, client))
    }

    /// The glue read `bytes` from `client`, as an [`Effect::ClientRead`] asked.
    pub fn client_bytes(&mut self, now: Time, client: ClientId, bytes: &[u8]) -> Vec<Effect> {
        if Ingress::owns(client) {
            return self.with_ingress(now, |i, cx| i.bytes(cx, client, bytes));
        }
        if Forward::owns(client) {
            return self.with_forward(now, |f, cx| f.bytes(cx, client, bytes));
        }
        self.with_clients(now, |c, now, o| c.bytes(now, client, bytes, o))
    }

    /// `client` sent its FIN, or reading it failed.
    pub fn client_eof(&mut self, now: Time, client: ClientId) -> Vec<Effect> {
        if Ingress::owns(client) {
            return self.with_ingress(now, |i, cx| i.eof(cx, client));
        }
        if Forward::owns(client) {
            return self.with_forward(now, |f, cx| f.eof(cx, client));
        }
        self.with_clients(now, |c, now, o| c.eof(now, client, o))
    }

    /// The glue wrote the oldest [`Effect::ClientWrite`] of `client` not yet reported.
    pub fn client_written(&mut self, now: Time, client: ClientId) -> Vec<Effect> {
        if Ingress::owns(client) {
            return self.with_ingress(now, |i, cx| i.written(cx, client));
        }
        if Forward::owns(client) {
            return self.with_forward(now, |f, cx| f.written(cx, client));
        }
        self.with_clients(now, |c, now, o| c.written(now, client, o))
    }

    /// Writing to `client` failed: the connection is gone.
    pub fn client_gone(&mut self, now: Time, client: ClientId) -> Vec<Effect> {
        if Ingress::owns(client) {
            return self.with_ingress(now, |i, cx| i.gone(cx, client));
        }
        if Forward::owns(client) {
            return self.with_forward(now, |f, cx| f.gone(cx, client));
        }
        self.with_clients(now, |c, now, o| c.gone(now, client, o))
    }

    /// Tells the core of the box's workbench, if it has both and the core has not been told
    /// (decision 0096): each mesh the box enters has a core of its own.
    fn state_workbench(&mut self) {
        if let (Some(bench), Some(core)) = (&self.workbench, self.gossip.core_mut()) {
            let entropy = &mut self.entropy;
            bench.state(core, &mut |bytes| entropy.fill(bytes));
        }
    }

    /// Runs `f` on the out side, then carries out what it asked: its effects, then the one
    /// command it may give, `contact <text>`, as the owner's line.
    fn with_forward(
        &mut self,
        now: Time,
        f: impl FnOnce(&mut Forward, &mut forward::Ctx<'_>),
    ) -> Vec<Effect> {
        self.advance(now);
        let mut out = Vec::new();
        if self.stopped {
            return out;
        }
        self.state_workbench();
        let (at, contact, wall) = (self.now, self.own_contact.clone(), (self.wall)());
        let subnet = self.net.subnet();
        let takes_apps = self.forward.as_ref().is_some_and(Forward::takes_apps);
        let keys = if takes_apps {
            self.apphost.keys()
        } else {
            BTreeMap::new()
        };
        let Host {
            forward,
            entropy,
            objects,
            gossip,
            ..
        } = self;
        let Some(forward) = forward.as_mut() else {
            return out;
        };
        let mut random = |bytes: &mut [u8]| entropy.fill(bytes);
        let held = || objects.held_hashes(forward::MAX_HELD);
        let mut cx = forward::Ctx {
            now: at,
            contact,
            held: &held,
            held_changes: objects.held_changes(),
            random: &mut random,
            effects: Vec::new(),
            commands: Vec::new(),
            wall,
            subnet,
            keys: &keys,
            core: gossip.core_mut(),
        };
        f(forward, &mut cx);
        let forward::Ctx {
            effects, commands, ..
        } = cx;
        out.extend(effects);
        for line in commands {
            out.extend(self.line(now, &line));
        }
        out
    }

    /// Runs `f` on the layer 7 router, then carries out what it asked: its effects, then its
    /// requests, served as the app network's.
    fn with_ingress(
        &mut self,
        now: Time,
        f: impl FnOnce(&mut Ingress, &mut ingress::Ctx<'_>),
    ) -> Vec<Effect> {
        self.advance(now);
        let mut out = Vec::new();
        if self.stopped {
            return out;
        }
        self.state_workbench();
        let Some(ingress) = self.ingress.as_mut() else {
            return out;
        };
        let mut cx = ingress::Ctx {
            now: self.now,
            wall: (self.wall)(),
            core: self.gossip.core_mut(),
            net: &mut self.net,
            workbench: self.workbench.as_ref(),
            effects: Vec::new(),
            requests: Vec::new(),
        };
        f(ingress, &mut cx);
        let ingress::Ctx {
            effects, requests, ..
        } = cx;
        out.extend(effects);
        self.serve(tag(Channel::NET, requests), &mut out);
        out
    }

    fn with_clients(
        &mut self,
        now: Time,
        f: impl FnOnce(&mut Clients, Time, &mut clients::Out),
    ) -> Vec<Effect> {
        self.advance(now);
        let mut out = Vec::new();
        if self.stopped {
            return out;
        }
        let now = self.now;
        let owner = self.gossip.owner_key();
        let keys = self.apphost.keys();
        let Some(clients) = self.clients.as_mut() else {
            return out;
        };
        clients.set_keys(owner, keys, self.apps.made());
        let mut o = clients::Out::default();
        f(clients, now, &mut o);
        self.carry_out(o, &mut out);
        out
    }

    /// Carries out what the store interface asked: its effects, then its requests of the store,
    /// served as any consumer's requests are.
    fn carry_out(&mut self, o: clients::Out, out: &mut Vec<Effect>) {
        out.extend(o.effects);
        let now = self.now;
        let mut requests = Vec::new();
        for (token, op) in o.asks {
            requests.extend(tag(Channel::STORE, self.objects.client(now, token, op)));
        }
        for (token, desire, by) in o.desires {
            requests.extend(tag(Channel::APPS, self.apps.desire(now, token, desire, by)));
        }
        self.serve(requests, out);
    }

    /// Time passed. Call at [`next_deadline`](Self::next_deadline), or later.
    pub fn tick(&mut self, now: Time) -> Vec<Effect> {
        self.advance(now);
        let mut out = Vec::new();
        if self.stopped {
            return out;
        }
        let now = self.now.as_millis();
        for i in 0..self.targets.len() {
            if let Some(since) = self.targets[i].dialing
                && now >= since.as_millis() + DIAL_TIMEOUT
            {
                self.failed(i);
            }
            if self.dial_due(i).is_some_and(|at| at <= now) {
                let addr = self.targets[i].addr;
                self.targets[i].dialing = Some(self.now);
                out.push(Effect::Dial { to: addr });
            }
        }
        let mut requests = Vec::new();
        for channel in CONSUMERS {
            let now = self.now;
            if let Some(consumer) = self.consumer(channel)
                && consumer.next_deadline().is_some_and(|at| at <= now)
            {
                requests.extend(tag(channel, consumer.tick(now)));
            }
        }
        self.serve(requests, &mut out);
        let now = self.now;
        if !self.stopped
            && let Some(clients) = self.clients.as_mut()
            && clients.next_deadline().is_some_and(|at| at <= now)
        {
            let mut o = clients::Out::default();
            clients.tick(now, &mut o);
            self.carry_out(o, &mut out);
        }
        if self
            .ingress
            .as_ref()
            .and_then(Ingress::next_deadline)
            .is_some_and(|at| at <= now)
        {
            out.extend(self.with_ingress(now, |i, cx| i.tick(cx)));
        }
        if self.forward.as_ref().is_some_and(|f| {
            f.next_deadline().is_some_and(|at| at <= now)
                || f.held_moved(self.objects.held_changes())
        }) {
            out.extend(self.with_forward(now, |f, cx| f.tick(cx)));
        }
        if self.apphost.next_deadline().is_some_and(|at| at <= now) {
            out.extend(self.with_apphost(now, |a, cx| a.tick(cx)));
        }
        out
    }

    /// When to call [`tick`](Self::tick) if nothing else happens.
    pub fn next_deadline(&self) -> Option<Time> {
        if self.stopped {
            return None;
        }
        let mut next: Option<u64> = None;
        let mut at = |t: u64| next = Some(next.map_or(t, |n| n.min(t)));
        if let Some(t) = self.gossip.next_deadline() {
            at(t.as_millis());
        }
        if let Some(t) = self.state.next_deadline() {
            at(t.as_millis());
        }
        if let Some(t) = self.objects.next_deadline() {
            at(t.as_millis());
        }
        if let Some(t) = self.clients.as_ref().and_then(Clients::next_deadline) {
            at(t.as_millis());
        }
        if let Some(t) = self.net.next_deadline() {
            at(t.as_millis());
        }
        if let Some(t) = self.ingress.as_ref().and_then(Ingress::next_deadline) {
            at(t.as_millis());
        }
        if let Some(forward) = &self.forward {
            if let Some(t) = forward.next_deadline() {
                at(t.as_millis());
            }
            if forward.held_moved(self.objects.held_changes()) {
                at(self.now.as_millis());
            }
        }
        if let Some(t) = self.apps.next_deadline() {
            at(t.as_millis());
        }
        if let Some(t) = self.apphost.next_deadline() {
            at(t.as_millis());
        }
        for i in 0..self.targets.len() {
            if let Some(t) = self.dial_due(i) {
                at(t);
            }
            if let Some(since) = self.targets[i].dialing {
                at(since.as_millis() + DIAL_TIMEOUT);
            }
        }
        next.map(Time::from_millis)
    }

    // ---- Links. ----

    /// `close`: the host is about to end (decision 0063). Every link is closed, so that the other
    /// boxes hear its end now and not from their keep-alive, and a box that starts again soon is
    /// not held up by a link of its last run.
    fn close(&mut self, out: &mut Vec<Effect>) {
        self.closing = true;
        let peers: Vec<NodeId> = self.links.keys().copied().collect();
        for peer in &peers {
            self.drop_link(*peer, "closed", false, out);
        }
        out.push(Effect::CloseLinks);
        self.serve(Vec::new(), out);
        out.push(Effect::Print(event_line(
            "reply",
            &[
                ("command", "close".to_owned()),
                ("links", peers.len().to_string()),
            ],
        )));
    }

    fn advance(&mut self, now: Time) {
        self.now = self.now.max(now);
    }

    /// When target `i` should be dialed: `None` while a dial of it is under way, if it is this
    /// node, while the node last found there has a link, or once the node closed its links.
    fn dial_due(&self, i: usize) -> Option<u64> {
        let t = self.targets.get(i)?;
        let linked = t.known.is_some_and(|k| self.links.contains_key(&k));
        (t.dialing.is_none() && !t.is_self && !linked && !self.closing)
            .then_some(t.next.as_millis())
    }

    /// Queues `frame` on `channel`'s queue of `peer`'s link, and hands the glue what it has
    /// room for.
    fn send(&mut self, peer: NodeId, channel: Channel, frame: Vec<u8>, out: &mut Vec<Effect>) {
        let i = usize::from(channel.byte());
        let Some(link) = self.links.get_mut(&peer) else {
            return;
        };
        let Some(q) = link.outbox.queues.get_mut(i) else {
            return;
        };
        let counters = &mut self.counters[i];
        if q.reset {
            counters.dropped += 1;
            return;
        }
        if !q.frames.is_empty() && q.bytes + frame.len() > QUEUE_BYTES {
            counters.dropped += 1;
            if channel == Channel::CONTROL {
                self.drop_link(peer, "stuck", true, out);
                return;
            }
            // The consumer hears the link go down now, and come up once the reset message,
            // queued behind everything before it, has gone.
            counters.resets += 1;
            q.reset = true;
            let marker = link::frame(Channel::CONTROL, &Control::Reset(channel).encode())
                .unwrap_or_default();
            q.bytes += marker.len();
            q.frames.push_back((marker, true));
            self.notices.push_back(Notice::Down(channel, peer));
            out.push(Effect::Print(event_line(
                "channel-reset",
                &[
                    ("peer", peer.to_string()),
                    ("channel", channel_name(channel).to_owned()),
                    ("side", "local".to_owned()),
                ],
            )));
            return;
        }
        q.bytes += frame.len();
        counters.queue_peak = counters.queue_peak.max(q.bytes);
        q.frames.push_back((frame, false));
        self.pump(peer, out);
    }

    /// Hands the glue `peer`'s next frames while it has room: control first, then each
    /// consumer channel in turn.
    fn pump(&mut self, peer: NodeId, out: &mut Vec<Effect>) {
        let Some(link) = self.links.get_mut(&peer) else {
            return;
        };
        let outbox = &mut link.outbox;
        while outbox.in_flight < WINDOW {
            let n = CHANNELS.len();
            let next = if !outbox.queues[0].frames.is_empty() {
                Some(0)
            } else {
                (1..n)
                    .map(|k| 1 + (outbox.turn + k - 1) % (n - 1))
                    .find(|&i| !outbox.queues[i].frames.is_empty())
            };
            let Some(i) = next else {
                break;
            };
            if i != 0 {
                outbox.turn = i;
            }
            let q = &mut outbox.queues[i];
            let Some((frame, marker)) = q.frames.pop_front() else {
                break;
            };
            q.bytes -= frame.len();
            if marker {
                q.reset = false;
                self.notices.push_back(Notice::Up(CHANNELS[i], peer));
            }
            let counters = &mut self.counters[i];
            counters.sent_frames += 1;
            counters.sent_bytes += frame.len() as u64;
            outbox.in_flight += 1;
            out.push(Effect::Send { peer, frame });
        }
    }

    /// Whether `channel` of `peer`'s link is being reset.
    fn in_reset(&self, peer: NodeId, channel: Channel) -> bool {
        self.links
            .get(&peer)
            .and_then(|l| l.outbox.queues.get(usize::from(channel.byte())))
            .is_some_and(|q| q.reset)
    }

    /// The peer reset its side of `channel`: this consumer starts its view of the link afresh
    /// too, unless it is being reset here already (it then hears the link come up when this
    /// side's reset ends).
    fn remote_reset(&mut self, peer: NodeId, channel: Channel, out: &mut Vec<Effect>) {
        let Some(counters) = self.counters.get_mut(usize::from(channel.byte())) else {
            return;
        };
        counters.remote_resets += 1;
        out.push(Effect::Print(event_line(
            "channel-reset",
            &[
                ("peer", peer.to_string()),
                ("channel", channel_name(channel).to_owned()),
                ("side", "remote".to_owned()),
            ],
        )));
        if CONSUMERS.contains(&channel) && !self.in_reset(peer, channel) {
            self.notices.push_back(Notice::Down(channel, peer));
            self.notices.push_back(Notice::Up(channel, peer));
        }
    }

    /// Forgets `peer`'s link (and ends karyon's session, with `close`). The consumers that
    /// believe it up hear that it went down; their requests are served next.
    fn drop_link(&mut self, peer: NodeId, reason: &str, close: bool, out: &mut Vec<Effect>) {
        let Some(link) = self.links.remove(&peer) else {
            return;
        };
        if close {
            out.push(Effect::Close { peer });
        }
        out.push(Effect::Print(event_line(
            "link-down",
            &[("peer", peer.to_string()), ("reason", reason.to_owned())],
        )));
        // Notices about this link not yet heard are void: it is gone.
        self.notices.retain(|n| match n {
            Notice::Down(_, p) | Notice::Up(_, p) => *p != peer,
        });
        for channel in CONSUMERS {
            // A consumer whose channel was being reset believes the link down already.
            let resetting = link
                .outbox
                .queues
                .get(usize::from(channel.byte()))
                .is_some_and(|q| q.reset);
            if !resetting {
                self.notices.push_back(Notice::Down(channel, peer));
            }
        }
        // Its addresses may be dialed again soon: the peer may still be there.
        for i in 0..self.targets.len() {
            if self.targets[i].known == Some(peer) {
                let wait = self.jitter(BACKOFF_MIN);
                self.targets[i].next = Time::from_millis(self.now.as_millis() + wait);
            }
        }
    }

    // ---- Consumers. ----

    /// The consumer of `channel`.
    fn consumer(&mut self, channel: Channel) -> Option<&mut dyn Consumer> {
        let consumers: [&mut dyn Consumer; 5] = [
            &mut self.gossip,
            &mut self.state,
            &mut self.objects,
            &mut self.net,
            &mut self.apps,
        ];
        consumers.into_iter().find(|c| c.channel() == channel)
    }

    /// Carries out consumers' requests in order, and everything that follows from them: the
    /// notes they tell each other, and the notices of links that went down or came back. Stores
    /// and forgets in a row are written together, before anything after them. The order is
    /// the module docs' "Cross-consumer effects".
    fn serve(&mut self, requests: Vec<(Channel, Request)>, out: &mut Vec<Effect>) {
        let mut queue = VecDeque::from(requests);
        let mut writes: Vec<Change> = Vec::new();
        loop {
            if self.stopped {
                return;
            }
            let Some((channel, request)) = queue.pop_front() else {
                if !self.flush(&mut writes, out) {
                    return;
                }
                let Some(notice) = self.notices.pop_front() else {
                    return;
                };
                let now = self.now;
                let (channel, more) = match notice {
                    Notice::Down(ch, peer) => {
                        (ch, self.consumer(ch).map(|c| c.link_down(now, peer)))
                    }
                    Notice::Up(ch, peer) => (ch, self.consumer(ch).map(|c| c.link_up(now, peer))),
                };
                queue.extend(tag(channel, more.unwrap_or_default()));
                continue;
            };
            let prefix = self.consumer(channel).map_or(&[][..], |c| c.prefix());
            match request {
                Request::Store { key, value } => {
                    writes.push(Change::Set([prefix, &key].concat(), value));
                    continue;
                }
                Request::Forget(key) => {
                    writes.push(Change::Delete([prefix, &key].concat()));
                    continue;
                }
                _ => {}
            }
            if !self.flush(&mut writes, out) {
                return;
            }
            match request {
                Request::Send { peer, bytes } => {
                    if let Some(frame) = link::frame(channel, &bytes) {
                        self.send(peer, channel, frame, out);
                    }
                }
                Request::Close(peer) => {
                    self.drop_link(peer, "closed by a consumer", true, out);
                }
                Request::Print(line) => {
                    #[cfg(test)]
                    self.journal.push(format!(
                        "{} print {}",
                        channel_name(channel),
                        line.split(' ').next().unwrap_or_default().trim_end()
                    ));
                    out.push(Effect::Print(line));
                }
                Request::Tell(note) => {
                    // The LAN dials the members as the consumers hear them.
                    if let Note::Members(members) = &note {
                        self.members = members.iter().copied().collect();
                    }
                    #[cfg(test)]
                    self.journal.push(format!(
                        "{} tell {}",
                        channel_name(channel),
                        note_name(&note)
                    ));
                    let now = self.now;
                    for hearer in CONSUMERS.into_iter().filter(|&c| c != channel) {
                        if let Some(consumer) = self.consumer(hearer) {
                            queue.extend(tag(hearer, consumer.hear(now, &note)));
                        }
                    }
                }
                Request::Answer { token, answer } if AppHost::reads(token) => {
                    let mut cx = apphost::Ctx::new(self.now, self.net.subnet());
                    self.apphost.read(&mut cx, token, answer);
                    queue.extend(self.apphost_requests(cx, out));
                }
                Request::Answer { token, answer } => {
                    let now = self.now;
                    if let Some(clients) = self.clients.as_mut() {
                        let mut o = clients::Out::default();
                        clients.answered(now, token, answer, &mut o);
                        out.extend(o.effects);
                        for (token, op) in o.asks {
                            let more = self.objects.client(now, token, op);
                            queue.extend(tag(Channel::STORE, more));
                        }
                    }
                }
                Request::Program(plan) => out.push(Effect::ProgramRouter(plan)),
                Request::Tunnel(op) => out.push(Effect::Tunnel(op)),
                Request::ListTunnels => out.push(Effect::ListTunnels),
                Request::Front(plan) => out.push(Effect::Front(plan)),
                Request::Reach(addr) => self.add_target(addr),
                Request::StartReplica {
                    replica,
                    app,
                    template,
                    incarnation,
                } => {
                    // The secret of the key the replica is issued for its app's bucket
                    // (decision 0052), from the box's random source.
                    let mut secret = [0u8; 32];
                    self.entropy.fill(&mut secret);
                    let mut cx = apphost::Ctx::new(self.now, self.net.subnet());
                    self.apphost
                        .start(&mut cx, replica, &app, *template, (incarnation, secret));
                    queue.extend(self.apphost_requests(cx, out));
                }
                Request::StopReplica { replica } => {
                    let mut cx = apphost::Ctx::new(self.now, self.net.subnet());
                    self.apphost.stop(&mut cx, replica);
                    queue.extend(self.apphost_requests(cx, out));
                }
                Request::Store { .. } | Request::Forget(_) => {}
            }
        }
    }

    /// Writes what is waiting, durably. Returns `false` if the store failed and the node
    /// stopped.
    fn flush(&mut self, writes: &mut Vec<Change>, out: &mut Vec<Effect>) -> bool {
        for batch in store::batches(std::mem::take(writes)) {
            #[cfg(test)]
            for change in &batch {
                let key = match change {
                    Change::Set(k, _) | Change::Delete(k) => k,
                };
                self.journal
                    .push(format!("write {}", String::from_utf8_lossy(key)));
            }
            if let Err(e) = self.store.write(batch) {
                self.stop(format!("state store: write: {e}"), out);
                return false;
            }
        }
        true
    }

    /// One `stats` line per channel: what was sent and received, resets, the deepest queue.
    fn stats(&self, out: &mut Vec<Effect>) {
        for (channel, c) in CHANNELS.iter().zip(&self.counters) {
            out.push(Effect::Print(event_line(
                "stats",
                &[
                    ("channel", channel_name(*channel).to_owned()),
                    ("sent-frames", c.sent_frames.to_string()),
                    ("sent-bytes", c.sent_bytes.to_string()),
                    ("received-frames", c.received_frames.to_string()),
                    ("received-bytes", c.received_bytes.to_string()),
                    ("dropped", c.dropped.to_string()),
                    ("resets", c.resets.to_string()),
                    ("remote-resets", c.remote_resets.to_string()),
                    ("refused", c.refused.to_string()),
                    ("queue-peak", c.queue_peak.to_string()),
                ],
            )));
        }
    }

    /// The state store failed: nothing more may be sent, since what was sent might not match
    /// what a restart finds.
    fn stop(&mut self, reason: String, out: &mut Vec<Effect>) {
        self.stopped = true;
        out.retain(|e| matches!(e, Effect::Print(_)));
        for peer in std::mem::take(&mut self.links).into_keys() {
            out.push(Effect::Close { peer });
        }
        self.notices.clear();
        if let Some(clients) = self.clients.as_mut() {
            let mut o = clients::Out::default();
            clients.stop(self.now, &mut o);
            out.extend(o.effects);
        }
        if let Some(ingress) = self.ingress.as_mut() {
            let mut cx = ingress::Ctx {
                now: self.now,
                wall: (self.wall)(),
                core: None,
                net: &mut self.net,
                workbench: None,
                effects: Vec::new(),
                requests: Vec::new(),
            };
            ingress.stop(&mut cx);
            out.extend(cx.effects);
        }
        if let Some(forward) = self.forward.as_mut() {
            let entropy = &mut self.entropy;
            let mut random = |bytes: &mut [u8]| entropy.fill(bytes);
            let mut cx = forward::Ctx {
                now: self.now,
                contact: None,
                held: &Vec::new,
                held_changes: 0,
                random: &mut random,
                effects: Vec::new(),
                commands: Vec::new(),
                wall: 0,
                subnet: None,
                keys: &BTreeMap::new(),
                core: None,
            };
            forward.stop(&mut cx);
            out.extend(cx.effects);
        }
        out.push(Effect::Stop(reason));
    }

    /// Dials `addr` from now on, within the start jitter, unless it is dialed already or the
    /// node has [`config::MAX_PEERS`] addresses to dial.
    ///
    /// [`config::MAX_PEERS`]: crate::config::MAX_PEERS
    /// Dials `addr` from now on. An address already dialed is dialed again soon if it is not
    /// being dialed and its node is not linked: a way to it just opened (decision 0025), so its
    /// backoff starts over.
    fn add_target(&mut self, addr: SocketAddr) {
        if self.own.contains(&addr.ip()) {
            return;
        }
        if let Some(i) = self.targets.iter().position(|t| t.addr == addr) {
            let linked = self.targets[i]
                .known
                .is_some_and(|peer| self.links.contains_key(&peer));
            let t = &self.targets[i];
            if t.is_self || t.dialing.is_some() || linked {
                return;
            }
            let next = self.now.as_millis() + self.jitter(START_JITTER);
            let t = &mut self.targets[i];
            t.backoff = BACKOFF_MIN;
            t.next = Time::from_millis(next.min(t.next.as_millis()));
            return;
        }
        if self.targets.len() >= crate::config::MAX_PEERS {
            return;
        }
        let next = self.now.as_millis() + self.jitter(START_JITTER);
        self.targets.push(Target {
            addr,
            dialing: None,
            next: Time::from_millis(next),
            backoff: BACKOFF_MIN,
            known: None,
            is_self: false,
        });
    }

    /// A random number of ms in `0..=span`.
    fn jitter(&mut self, span: u64) -> u64 {
        let mut bytes = [0; 8];
        self.entropy.fill(&mut bytes);
        u64::from_be_bytes(bytes) % (span + 1)
    }
}

fn tag(channel: Channel, requests: Vec<Request>) -> Vec<(Channel, Request)> {
    requests.into_iter().map(|r| (channel, r)).collect()
}

/// What the app host said of replicas, as notes the host tells every consumer (from the control
/// channel, which no consumer has).
fn replica_notes(reports: Vec<(u64, bramble_apps::ReplicaEvent)>) -> Vec<(Channel, Request)> {
    reports
        .into_iter()
        .map(|(replica, event)| {
            (
                Channel::CONTROL,
                Request::Tell(Note::Replica { replica, event }),
            )
        })
        .collect()
}

/// Why the store interface refuses a client at `remote`, if it does: one on the app network
/// (an address in the mesh's prefix) outside this box's own subnet. Clients on the LAN, and
/// this box's own replicas, are let in (decision 0017, "Who may reach the store").
/// Where a client of the store interface came from: the app network (the mesh's prefix), or the
/// LAN (anything else, IPv4 included).
fn reach(net: &Net, remote: SocketAddr) -> Reach {
    match (remote.ip(), net.mesh_prefix()) {
        (std::net::IpAddr::V6(address), Some(mesh)) if mesh.contains(address) => Reach::Apps,
        _ => Reach::Lan,
    }
}

fn refuse_reach(net: &Net, remote: SocketAddr) -> Option<String> {
    let std::net::IpAddr::V6(address) = remote.ip() else {
        return None;
    };
    let mesh = net.mesh_prefix()?;
    let own = net.subnet()?;
    (mesh.contains(address) && !own.contains(address))
        .then(|| format!("{address} is on the app network outside this box's subnet {own}"))
}

fn command_error(reason: String) -> Effect {
    Effect::Print(event_line("command-error", &[("reason", reason)]))
}

fn channel_name(channel: Channel) -> &'static str {
    match channel {
        Channel::CONTROL => "control",
        Channel::GOSSIP => "gossip",
        Channel::STATE => "state",
        Channel::STORE => "store",
        Channel::NET => "net",
        Channel::APPS => "apps",
        _ => "other",
    }
}

/// A note's kind, for the tests' journal.
#[cfg(test)]
fn note_name(note: &Note) -> &'static str {
    match note {
        Note::Mesh(_) => "mesh",
        Note::Members(_) => "members",
        Note::Health(..) => "health",
        Note::Entries(_) => "entries",
        Note::Write { .. } => "write",
        Note::Written { .. } => "written",
        Note::Incarnation(..) => "incarnation",
        Note::Replica { .. } => "replica",
        Note::LanHeld(_) => "lan-held",
    }
}

#[cfg(test)]
mod tests;
