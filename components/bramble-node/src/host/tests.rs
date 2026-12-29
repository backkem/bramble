//! The host loop natively: several hosts on an in-memory network, a clock the test moves,
//! memory stores and counting entropy. A connection delivers each frame, and reports it
//! written, after its bytes have crossed at the network's bandwidth (at once when there is
//! none); latency is zero.

use std::collections::{BTreeMap, BTreeSet};

use super::*;

use crate::store::{MemoryDisk, MemoryStore as Memory};

/// SplitMix64 from a seed: every byte the hosts draw, reproducible.
struct Counter(u64);

impl Entropy for Counter {
    fn fill(&mut self, bytes: &mut [u8]) {
        for b in bytes {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            *b = (z ^ (z >> 31)) as u8;
        }
    }
}

type TestHost = Host<Memory, MemoryDisk, Counter>;

enum Happening {
    /// Box `.0` gets a frame from box `.1`.
    Frame(usize, usize, Vec<u8>),
    /// Box `.0`'s frame to box `.1` was taken.
    Sent(usize, usize),
    /// Box `.0` holds a session with box `.1` now; `.2`: it was dialed by `.1`.
    LinkUp(usize, usize, bool),
    /// Box `.0`'s session with box `.1` ended, for this reason.
    LinkDown(usize, usize, &'static str),
    /// Box `.0`'s dial of an address ended.
    Dialed(usize, SocketAddr, Dialed),
    Written(usize, ClientId),
    /// A connection the router asked for: up, or failed.
    Upstream(usize, ClientId, bool),
    /// The fake fabric answers a start.
    Started(usize, String, Result<(), String>),
    /// The fake fabric lists what it runs.
    Polled(usize, Vec<(String, apphost::Phase)>),
    /// The fake fabric answers an image's hand-over.
    Supplied(usize, String, Result<(), String>),
}

/// One client connection of a box's store interface, as the test's client sees it.
#[derive(Default)]
struct Wire {
    /// The read the box asked for, not yet given.
    asked: Option<u32>,
    /// What the client sent that the box has not read yet.
    unread: Vec<u8>,
    /// What the box wrote, in order.
    written: Vec<u8>,
    /// The box closed it (`Close`) or dropped it (`Drop`).
    closed: Option<&'static str>,
    /// Writes the client does not report written (a client that reads nothing).
    stalled: bool,
    /// The other end closes once `unread` is read.
    ends: bool,
    /// A fake replica answered on it already.
    answered: bool,
}

/// Hosts at `10.0.0.<i+1>:7000`, every one configured with every address (its own included).
///
/// It plays karyon for them: a dial of a box that is on and not cut off links both ends at
/// once, and is reported proved; a dial of an address that answers nothing fails after
/// [`DIAL_FAILS`]; one session per pair; a session whose frames are lost (a cut, or a far end
/// that is off) ends after [`KEEPALIVE_DEAD`], as karyon's ping ends it.
struct Net {
    /// The boxes that are on. A box that is off answers nothing and sends no close.
    hosts: Vec<Option<TestHost>>,
    /// Each box's store while it is off (a box that is on holds its own).
    stores: Vec<Memory>,
    /// Each box's object disk, shared with the box while it is on.
    disks: Vec<MemoryDisk>,
    now: u64,
    /// Each box's node id, as of its last start.
    ids: Vec<Option<NodeId>>,
    /// The sessions karyon holds: (box, peer box), both ways.
    links: BTreeSet<(usize, usize)>,
    /// Sessions whose frames are lost, (lower, higher) box, since when (ms).
    dead: BTreeMap<(usize, usize), u64>,
    /// What happens when, in order: (ms, sequence).
    queue: BTreeMap<(u64, u64), Happening>,
    seq: u64,
    /// Bytes a connection carries per ms, each way; `None`: at once.
    bandwidth: Option<u64>,
    /// When each direction of a session is free again: (from, to).
    busy: BTreeMap<(usize, usize), u64>,
    lines: Vec<Vec<(u64, String)>>,
    /// Pairs of boxes whose frames are lost (a cut on the path).
    cut: BTreeSet<(usize, usize)>,
    /// The boxes that state the low power label.
    low_power: Vec<bool>,
    sites: Vec<Option<bramble_facts::Site>>,
    /// The store interfaces' connections, by box and client id.
    clients: BTreeMap<(usize, ClientId), Wire>,
    /// Every box runs the app network: a layer 7 router at port 80, and its router's transit
    /// address `fd00:1a::1:<i+1>/64`.
    appnet: bool,
    /// Fake replicas by address: their instance name, and whether they answer.
    replicas: BTreeMap<SocketAddr, (String, bool)>,
    /// The router's connections to replicas, by box and id: where they go.
    upstreams: BTreeMap<(usize, ClientId), SocketAddr>,
    /// Each box's router as it last asked for it.
    routers: Vec<Option<crate::net::RouterPlan>>,
    /// The fake fabric: each box's replicas, by name, with their address and image. A replica
    /// answers at its address like a fake replica placed by hand, its name as its instance.
    fabric: Vec<BTreeMap<String, (SocketAddr, String)>>,
    /// The key each box issued each replica it started (decision 0052): by box and key id, the
    /// secret and the app.
    keys: BTreeMap<(usize, String), (String, String)>,
    /// Whether each box's fabric may supply images by reference (decision 0070).
    supply: Vec<bool>,
    /// The images by reference the fake fabric keeps for each box.
    images: Vec<BTreeSet<String>>,
    /// The boxes that closed their links: karyon listens there no more.
    closed: BTreeSet<usize>,
    /// The app grant every box is started with (decision 0077).
    grant: Option<bramble_access::AppGrant>,
    /// Every box started from now on has a workbench (decision 0096).
    bench: bool,
    /// Every box started from now on goes out through its router's uplink and meets there
    /// (`meet`, decision 0067).
    meet: bool,
}

/// How long a dial of an address that answers nothing takes to fail, in ms: karyon's handshake
/// timeout.
const DIAL_FAILS: u64 = 3_000;
/// How long a session whose frames are lost lasts, in ms: karyon's ping, at most three failed
/// rounds of a second's wait and a second's timeout.
const KEEPALIVE_DEAD: u64 = 6_000;

fn addr(i: usize) -> SocketAddr {
    SocketAddr::from(([10, 0, 0, u8::try_from(i + 1).unwrap()], 7000))
}

impl Net {
    fn new(n: usize) -> Net {
        Net::with(n, None, vec![false; n])
    }

    fn with(n: usize, bandwidth: Option<u64>, low_power: Vec<bool>) -> Net {
        Net::build(n, bandwidth, low_power, false)
    }

    fn build(n: usize, bandwidth: Option<u64>, low_power: Vec<bool>, appnet: bool) -> Net {
        Net::build_at(n, bandwidth, low_power, appnet, vec![None; n])
    }

    fn build_at(
        n: usize,
        bandwidth: Option<u64>,
        low_power: Vec<bool>,
        appnet: bool,
        sites: Vec<Option<bramble_facts::Site>>,
    ) -> Net {
        let mut net = Net {
            hosts: (0..n).map(|_| None).collect(),
            stores: vec![Memory::default(); n],
            disks: (0..n).map(|_| MemoryDisk::default()).collect(),
            now: 0,
            ids: vec![None; n],
            links: BTreeSet::new(),
            dead: BTreeMap::new(),
            queue: BTreeMap::new(),
            seq: 0,
            bandwidth,
            busy: BTreeMap::new(),
            lines: vec![Vec::new(); n],
            cut: BTreeSet::new(),
            closed: BTreeSet::new(),
            low_power,
            sites,
            clients: BTreeMap::new(),
            appnet,
            replicas: BTreeMap::new(),
            upstreams: BTreeMap::new(),
            routers: vec![None; n],
            fabric: vec![BTreeMap::new(); n],
            keys: BTreeMap::new(),
            supply: vec![true; n],
            images: vec![BTreeSet::new(); n],
            bench: false,
            grant: None,
            meet: false,
        };
        for i in 0..n {
            net.start(i);
        }
        net
    }

    fn start(&mut self, i: usize) {
        let config = NodeConfig {
            listen: addr(i),
            peers: (0..self.hosts.len()).map(addr).collect(),
            low_power: self.low_power[i],
            ephemeral: false,
            runs_images: self.appnet && self.supply[i],
            site: self.sites[i].clone(),
            name: None,
            http: Some(SocketAddr::new(addr(i).ip(), 8080)),
            ingress: self.appnet.then(|| SocketAddr::new(addr(i).ip(), 80)),
            front: None,
            net_transit: self
                .appnet
                .then(|| (format!("fd00:1a::1:{}", i + 1).parse().unwrap(), 64)),
            apps_store: self.appnet.then(|| SocketAddr::new(addr(i).ip(), 8080)),
            system: None,
            outer: None,
            contact: None,
            own: Vec::new(),
            discovery: false,
            memory: None,
            ingress_loopback: None,
            page_port: Some(8023),
            http_out: None,
            http_edge: None,
            meeting: None,
            sign_in: None,
            workbench: (self.bench).then(|| {
                let key = bramble_access::hook::PageKey::new([0x4b; 32]);
                let by = bramble_access::hook::Opener::Command;
                crate::workbench::Workbench::new(None, None, key, by).unwrap()
            }),
            out_rules: vec![],
            app_grant: self.grant.clone(),
            meet: self.meet,
        };
        let entropy = Counter(1000 * (i as u64 + 1) + self.now);
        let (host, effects) = Host::boot(
            config,
            self.stores[i].clone(),
            self.disks[i].clone(),
            entropy,
            // No wall clock: the map orders these tests' writes by its logical clock alone.
            || 0,
            Time::from_millis(self.now),
        )
        .unwrap();
        let dials = host.boot_dials();
        // What it asks its fabric for within its boot: one router, or none (decision 0015).
        let routers = |e: &&Effect| matches!(e, Effect::ProgramRouter(_));
        assert!(effects.iter().filter(routers).count() <= 1);
        self.ids[i] = Some(host.node_id());
        self.hosts[i] = Some(host);
        // A box that comes back: the far ends' stale sessions with it end, as its new
        // connections meet them (a reset, on wasmnet).
        for j in 0..self.hosts.len() {
            if self.links.remove(&(j, i)) {
                self.links.remove(&(i, j));
                self.dead.remove(&(i.min(j), i.max(j)));
                self.at(self.now, Happening::LinkDown(j, i, "reset"));
            }
        }
        self.apply(i, effects);
        for to in dials {
            self.dial(i, to);
        }
    }

    /// Every box started again, at once, with the app grant `grant` (decision 0077).
    fn granted(mut self, grant: &str) -> Net {
        self.grant = Some(bramble_access::AppGrant::decode(grant).unwrap());
        for i in 0..self.hosts.len() {
            self.stop(i);
            self.start(i);
        }
        self
    }

    /// Powers box `i` off: its memory is gone, its store stays, nobody is told.
    fn stop(&mut self, i: usize) {
        if let Some(host) = self.hosts[i].take() {
            self.stores[i] = host.store;
        }
        self.closed.remove(&i);
        // What its fabric kept is gone with it.
        self.images[i].clear();
        // Its replicas are gone with it.
        for (_, (at, _)) in std::mem::take(&mut self.fabric[i]) {
            self.replicas.remove(&at);
        }
        // Its sessions are gone with it; the far ends keep theirs, leading nowhere, until
        // karyon's ping ends them.
        self.links.retain(|&(a, _)| a != i);
        for &(a, b) in &self.links {
            if b == i {
                self.dead.entry((a.min(b), a.max(b))).or_insert(self.now);
            }
        }
    }

    fn host(&mut self, i: usize) -> &mut TestHost {
        self.hosts[i].as_mut().unwrap()
    }

    fn now(&self) -> Time {
        Time::from_millis(self.now)
    }

    fn at(&mut self, ms: u64, h: Happening) {
        self.seq += 1;
        self.queue.insert((ms, self.seq), h);
    }

    /// Box `i` dials `to`, as karyon would through the transport.
    fn dial(&mut self, i: usize, to: SocketAddr) {
        let Some(j) = (0..self.hosts.len()).find(|&j| addr(j) == to) else {
            self.at(
                self.now + DIAL_FAILS,
                Happening::Dialed(i, to, Dialed::Failed),
            );
            return;
        };
        if j == i {
            self.at(self.now, Happening::Dialed(i, to, Dialed::Myself));
            return;
        }
        let id = self.ids[j];
        let (Some(id), true) = (id, self.hosts[j].is_some()) else {
            self.at(
                self.now + DIAL_FAILS,
                Happening::Dialed(i, to, Dialed::Failed),
            );
            return;
        };
        if self.closed.contains(&j) {
            self.at(self.now, Happening::Dialed(i, to, Dialed::Failed));
            return;
        }
        if self.cut.contains(&(i.min(j), i.max(j))) {
            self.at(
                self.now + DIAL_FAILS,
                Happening::Dialed(i, to, Dialed::Failed),
            );
            return;
        }
        self.at(self.now, Happening::Dialed(i, to, Dialed::Proved(id)));
        // One session per pair: a second dial is the duplicate karyon closes.
        if !self.links.contains(&(i, j)) && !self.links.contains(&(j, i)) {
            self.links.insert((i, j));
            self.links.insert((j, i));
            self.at(self.now, Happening::LinkUp(i, j, false));
            self.at(self.now, Happening::LinkUp(j, i, true));
        }
    }

    /// Box `i` ends its session with box `j`, if it has one.
    fn close(&mut self, i: usize, j: usize) {
        if self.links.remove(&(i, j)) {
            self.at(self.now, Happening::LinkDown(i, j, "closed"));
            if self.links.remove(&(j, i)) {
                self.at(self.now, Happening::LinkDown(j, i, "closed by the peer"));
            }
            self.dead.remove(&(i.min(j), i.max(j)));
        }
    }

    /// The box whose node id is `peer`.
    fn index(&self, peer: NodeId) -> Option<usize> {
        self.ids.iter().position(|id| *id == Some(peer))
    }

    /// Notes which sessions lose their frames from now (a cut, or a far end that is off), and
    /// ends those that have lost them for [`KEEPALIVE_DEAD`]. Returns when the next ends.
    fn keepalive(&mut self) -> Option<u64> {
        let pairs: BTreeSet<(usize, usize)> = self
            .links
            .iter()
            .map(|&(a, b)| (a.min(b), a.max(b)))
            .collect();
        self.dead.retain(|p, _| pairs.contains(p));
        for &(a, b) in &pairs {
            let lost =
                self.cut.contains(&(a, b)) || self.hosts[a].is_none() || self.hosts[b].is_none();
            if lost {
                self.dead.entry((a, b)).or_insert(self.now);
            } else {
                self.dead.remove(&(a, b));
            }
        }
        let ended: Vec<(usize, usize)> = self
            .dead
            .iter()
            .filter(|(_, since)| **since + KEEPALIVE_DEAD <= self.now)
            .map(|(p, _)| *p)
            .collect();
        for (a, b) in ended {
            self.dead.remove(&(a, b));
            for (x, y) in [(a, b), (b, a)] {
                if self.links.remove(&(x, y)) && self.hosts[x].is_some() {
                    self.at(self.now, Happening::LinkDown(x, y, "keep-alive"));
                }
            }
        }
        self.dead.values().map(|since| since + KEEPALIVE_DEAD).min()
    }

    fn apply(&mut self, i: usize, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Dial { to } => self.dial(i, to),
                Effect::Send { peer, frame } => {
                    let Some(j) = self.index(peer) else { continue };
                    let done = match self.bandwidth {
                        None => self.now,
                        Some(bw) => {
                            let free = self.busy.get(&(i, j)).copied().unwrap_or(0);
                            let done = self.now.max(free) + (frame.len() as u64).div_ceil(bw);
                            self.busy.insert((i, j), done);
                            done
                        }
                    };
                    // Taken once its bytes have crossed, whether or not they arrive.
                    self.at(done, Happening::Sent(i, j));
                    if self.links.contains(&(i, j))
                        && self.links.contains(&(j, i))
                        && !self.cut.contains(&(i.min(j), i.max(j)))
                    {
                        self.at(done, Happening::Frame(j, i, frame));
                    }
                }
                Effect::Close { peer } => {
                    let Some(j) = self.index(peer) else { continue };
                    self.close(i, j);
                }
                Effect::CloseLinks => {
                    self.closed.insert(i);
                    for j in 0..self.hosts.len() {
                        self.close(i, j);
                    }
                }
                Effect::Print(line) => self.lines[i].push((self.now, line)),
                Effect::Stop(reason) => panic!("box {i} stopped: {reason}"),
                Effect::ClientRead { client, max } => {
                    let wire = self.clients.entry((i, client)).or_default();
                    assert!(wire.asked.is_none(), "two reads at once");
                    assert!(max > 0);
                    wire.asked = Some(max);
                    self.feed(i, client);
                }
                Effect::ClientWrite { client, bytes } => {
                    let replica = self
                        .upstreams
                        .get(&(i, client))
                        .map(|to| self.replicas[to].0.clone());
                    let wire = self.clients.entry((i, client)).or_default();
                    assert!(wire.closed.is_none(), "a write after the close");
                    wire.written.extend(bytes);
                    let stalled = wire.stalled;
                    // A fake replica answers a whole request head with its instance name.
                    let mut answered = false;
                    if let Some(name) = replica
                        && let Some(end) = crate::http::end_of_head(&wire.written, 0)
                        && !wire.answered
                    {
                        answered = true;
                        assert!(
                            wire.written[..end].ends_with(b"connection: close\r\n\r\n"),
                            "{}",
                            String::from_utf8_lossy(&wire.written)
                        );
                        wire.answered = true;
                        wire.ends = true;
                        // One named `busy…` cannot serve now: `503`.
                        let status = if name.starts_with("busy") {
                            "503 Service Unavailable\r\nRetry-After: 2"
                        } else {
                            "200 OK"
                        };
                        wire.unread.extend_from_slice(
                            format!(
                                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nX-Instance: {name}\r\nConnection: keep-alive\r\n\r\n{name}\n",
                                name.len() + 1
                            )
                            .as_bytes(),
                        );
                    }
                    if !stalled {
                        self.at(self.now, Happening::Written(i, client));
                    }
                    if answered {
                        self.feed(i, client);
                    }
                }
                Effect::ClientConnect { client, to, .. } => {
                    self.clients.entry((i, client)).or_default();
                    // A replica that is gone answers nothing: the dial hangs.
                    if let Some((_, true)) = self.replicas.get(&to) {
                        self.upstreams.insert((i, client), to);
                        self.at(self.now, Happening::Upstream(i, client, true));
                    }
                }
                Effect::ProgramRouter(plan) => self.routers[i] = Some(plan),
                Effect::Tunnel(_)
                | Effect::ListTunnels
                | Effect::Front(_)
                | Effect::StartDevice(_)
                | Effect::SignIn { .. } => {}
                Effect::ReplicaStart(spec) => {
                    // An image called `broken` does not resolve; every other one runs, and
                    // answers at its address once started.
                    // The host tells every replica its facts, after the template's environment.
                    let fact = |k: &str| {
                        spec.env
                            .iter()
                            .find(|(n, _)| n == k)
                            .map(|(_, v)| v.clone())
                    };
                    assert_eq!(fact("app.bramble.replica"), Some(spec.name.clone()));
                    assert_eq!(
                        fact("app.bramble.store"),
                        Some(format!("{}:8080", addr(i).ip()))
                    );
                    assert!(fact("app.bramble.node").is_some_and(|n| n.len() == 64));
                    assert!(fact("app.bramble.app").is_some());
                    // The site label, exactly when the box states one.
                    assert_eq!(
                        fact("app.bramble.site"),
                        self.sites[i].as_ref().map(ToString::to_string)
                    );
                    // Its key: named as the replica, a secret of 64 hex digits (decision 0052).
                    assert_eq!(fact("app.bramble.access-key-id"), Some(spec.name.clone()));
                    let secret = fact("app.bramble.secret-access-key").unwrap();
                    assert!(secret.len() == 64 && secret.bytes().all(|b| b.is_ascii_hexdigit()));
                    let app = fact("app.bramble.app").unwrap();
                    self.keys.insert((i, spec.name.clone()), (secret, app));
                    if spec.image.starts_with("sha256:") {
                        assert!(
                            self.images[i].contains(&spec.image),
                            "an image not supplied"
                        );
                    }
                    let result = if spec.image == "broken" {
                        Err(format!("no image {}", spec.image))
                    } else {
                        let at = SocketAddr::new(spec.address.0.into(), spec.port);
                        assert!(spec.address.0.segments()[6] >= 1, "outside the range");
                        // Its device's name, as the fabric makes it: the box's segment first.
                        self.replicas
                            .insert(at, (format!("a{i}-{}", spec.name), true));
                        self.fabric[i].insert(spec.name.clone(), (at, spec.image.clone()));
                        Ok(())
                    };
                    self.at(self.now, Happening::Started(i, spec.name, result));
                }
                Effect::ImageSupply { image, bytes } => {
                    // The fake host checks the bytes against the name, and refuses an image
                    // that starts with `ext:` as one that imports what it does not admit.
                    let result = if !self.supply[i] {
                        Err("denied: no grant".to_owned())
                    } else if bramble_apps::ImageRef::of(&bytes).as_str() != image {
                        Err("invalid: digest mismatch".to_owned())
                    } else if bytes.starts_with(b"ext:") {
                        Err("denied: imports wasi:keyvalue/store, which is not admitted".to_owned())
                    } else {
                        self.images[i].insert(image.clone());
                        Ok(())
                    };
                    self.at(self.now, Happening::Supplied(i, image, result));
                }
                Effect::ImageRelease(image) => {
                    self.images[i].remove(&image);
                }
                Effect::ReplicaStop { name, .. } => {
                    if let Some((at, _)) = self.fabric[i].remove(&name) {
                        self.replicas.remove(&at);
                    }
                }
                Effect::ReplicaPoll => {
                    let listed = self.fabric[i]
                        .keys()
                        .map(|n| (n.clone(), apphost::Phase::Running))
                        .collect();
                    self.at(self.now, Happening::Polled(i, listed));
                }
                Effect::ClientClose { client } => {
                    self.clients.entry((i, client)).or_default().closed = Some("close");
                }
                Effect::ClientDrop { client } => {
                    self.clients.entry((i, client)).or_default().closed = Some("drop");
                }
            }
        }
    }

    /// Opens a connection to box `i`'s store interface.
    fn connect(&mut self, i: usize) -> ClientId {
        let now = self.now();
        let remote = SocketAddr::from(([10, 0, 1, 1], 40_000));
        let (client, fx) = self.host(i).client_accepted(now, remote);
        self.clients.entry((i, client)).or_default();
        self.apply(i, fx);
        client
    }

    /// The client sends `bytes`; the box reads them as it asks.
    fn send(&mut self, i: usize, client: ClientId, bytes: &[u8]) {
        if let Some(wire) = self.clients.get_mut(&(i, client)) {
            wire.unread.extend_from_slice(bytes);
        }
        self.feed(i, client);
        self.settle();
    }

    /// Hands the box what the client sent, as far as the box asked.
    fn feed(&mut self, i: usize, client: ClientId) {
        let Some(wire) = self.clients.get_mut(&(i, client)) else {
            return;
        };
        if wire.closed.is_some() {
            return;
        }
        if wire.unread.is_empty() {
            if wire.ends && wire.asked.take().is_some() {
                wire.ends = false;
                let now = self.now();
                let fx = self.host(i).client_eof(now, client);
                self.apply(i, fx);
            }
            return;
        }
        let Some(max) = wire.asked.take() else {
            return;
        };
        let n = (max as usize).min(wire.unread.len());
        let chunk: Vec<u8> = wire.unread.drain(..n).collect();
        let now = self.now();
        let fx = self.host(i).client_bytes(now, client, &chunk);
        self.apply(i, fx);
    }

    /// The responses box `i` wrote on `client` so far; `heads` says which answer a `HEAD` (no
    /// body).
    fn responses(&self, i: usize, client: ClientId, heads: &[bool]) -> Vec<Got> {
        let mut bytes = &self.clients[&(i, client)].written[..];
        let mut out = Vec::new();
        let mut n = 0;
        while !bytes.is_empty() {
            let mut fields = [httparse::EMPTY_HEADER; 32];
            let mut r = httparse::Response::new(&mut fields);
            let httparse::Status::Complete(len) = r.parse(bytes).unwrap() else {
                panic!("a partial response");
            };
            let status = r.code.unwrap();
            let fields: BTreeMap<String, String> = r
                .headers
                .iter()
                .map(|h| {
                    let value = String::from_utf8(h.value.to_vec()).unwrap();
                    (h.name.to_ascii_lowercase(), value)
                })
                .collect();
            bytes = &bytes[len..];
            if status == 100 {
                out.push(Got {
                    status,
                    fields,
                    body: Vec::new(),
                });
                continue;
            }
            let head = heads.get(n).copied().unwrap_or(false);
            n += 1;
            let length: usize = match fields.get("content-length") {
                Some(l) if !head => l.parse().unwrap(),
                _ => 0,
            };
            out.push(Got {
                status,
                fields,
                body: bytes[..length].to_vec(),
            });
            bytes = &bytes[length..];
        }
        out
    }

    /// The last response on `client`, which answered no `HEAD`.
    fn answer(&self, i: usize, client: ClientId) -> Got {
        self.responses(i, client, &[]).pop().expect("an answer")
    }

    /// One request on a new connection to box `i`, run for `ms`; its answer.
    fn request(&mut self, i: usize, bytes: &[u8], ms: u64) -> (ClientId, Got) {
        let client = self.connect(i);
        self.send(i, client, bytes);
        let until = self.now + ms;
        self.run_until(until);
        let heads = [bytes.starts_with(b"HEAD ")];
        let answer = self.responses(i, client, &heads).pop().expect("an answer");
        (client, answer)
    }

    /// Delivers everything due by now.
    fn settle(&mut self) {
        let mut steps = 0;
        while let Some(entry) = self.queue.first_entry() {
            if entry.key().0 > self.now {
                break;
            }
            let h = entry.remove();
            steps += 1;
            assert!(steps < 1_000_000, "no end at {} ms", self.now);
            self.happen(h);
        }
    }

    fn happen(&mut self, h: Happening) {
        let now = self.now();
        let i = match &h {
            Happening::Frame(i, ..)
            | Happening::Sent(i, _)
            | Happening::LinkUp(i, ..)
            | Happening::LinkDown(i, ..)
            | Happening::Dialed(i, ..)
            | Happening::Written(i, _)
            | Happening::Upstream(i, ..)
            | Happening::Started(i, ..)
            | Happening::Supplied(i, ..)
            | Happening::Polled(i, _) => *i,
        };
        let id = |j: usize| self.ids[j].expect("a box that started");
        let fx = match h {
            Happening::Frame(_, j, frame) => {
                let peer = id(j);
                self.hosts[i].as_mut().map(|h| h.frame(now, peer, &frame))
            }
            Happening::Sent(_, j) => {
                let peer = id(j);
                self.hosts[i].as_mut().map(|h| h.sent(now, peer))
            }
            Happening::LinkUp(_, j, inbound) => {
                let peer = id(j);
                let info = LinkInfo {
                    inbound,
                    remote: Some(addr(j)),
                };
                let live = self.links.contains(&(i, j));
                self.hosts[i]
                    .as_mut()
                    .filter(|_| live)
                    .map(|h| h.link_up(now, peer, info))
            }
            Happening::LinkDown(_, j, reason) => {
                let peer = id(j);
                self.hosts[i]
                    .as_mut()
                    .map(|h| h.link_down(now, peer, reason))
            }
            Happening::Dialed(_, to, outcome) => {
                self.hosts[i].as_mut().map(|h| h.dialed(now, to, outcome))
            }
            Happening::Written(_, client) => self.hosts[i]
                .as_mut()
                .map(|h| h.client_written(now, client)),
            Happening::Upstream(_, client, true) => self.hosts[i]
                .as_mut()
                .map(|h| h.client_connected(now, client)),
            Happening::Upstream(_, client, false) => self.hosts[i]
                .as_mut()
                .map(|h| h.client_connect_failed(now, client)),
            Happening::Started(_, name, result) => self.hosts[i]
                .as_mut()
                .map(|h| h.replica_started(now, &name, result)),
            Happening::Polled(_, listed) => self.hosts[i]
                .as_mut()
                .map(|h| h.replicas_polled(now, Ok(listed))),
            Happening::Supplied(_, image, result) => self.hosts[i]
                .as_mut()
                .map(|h| h.image_supplied(now, &image, result)),
        };
        if let Some(fx) = fx {
            self.apply(i, fx);
        }
    }

    /// Runs deliveries, every host's timers and karyon's keep-alive up to `until` ms.
    fn run_until(&mut self, until: u64) {
        self.settle();
        loop {
            let ended = self.keepalive();
            self.settle();
            let deadline = (0..self.hosts.len())
                .filter_map(|i| Some((self.hosts[i].as_ref()?.next_deadline()?.as_millis(), i)))
                .min();
            let delivery = self.queue.keys().next().map(|k| k.0);
            let next = [deadline.map(|d| d.0), delivery, ended]
                .into_iter()
                .flatten()
                .min();
            match next {
                Some(at) if at <= until => {
                    self.now = self.now.max(at);
                    if let Some((d, i)) = deadline
                        && d <= self.now
                        && delivery.is_none_or(|q| d < q)
                    {
                        let now = self.now();
                        let fx = self.host(i).tick(now);
                        self.apply(i, fx);
                    }
                    self.settle();
                }
                _ => break,
            }
        }
        self.now = until;
    }

    fn command(&mut self, i: usize, line: &str) {
        let now = self.now();
        let fx = self.host(i).line(now, line);
        self.apply(i, fx);
        self.settle();
    }

    /// The last line of `kind` box `i` printed, as its fields.
    fn last(&self, i: usize, kind: &str) -> Option<BTreeMap<String, String>> {
        self.all(i, kind).pop()
    }

    /// Every line of `kind` box `i` printed, as its fields, values unescaped.
    fn all(&self, i: usize, kind: &str) -> Vec<BTreeMap<String, String>> {
        self.lines[i]
            .iter()
            .filter_map(|(_, line)| fields(line, kind))
            .collect()
    }

    /// Box `i`'s node id, as it last booted.
    fn id(&self, i: usize) -> String {
        self.last(i, "booted").unwrap()["node"].clone()
    }

    /// The health each box last printed for every other member.
    fn health(&self, i: usize, of: usize) -> Option<String> {
        let id = self.id(of);
        self.all(i, "health")
            .into_iter()
            .rev()
            .find(|f| f.get("node") == Some(&id))
            .and_then(|f| f.get("state").cloned())
    }

    fn invite(&mut self, by: usize) -> String {
        self.command(by, "invite");
        self.last(by, "reply").unwrap()["invite"].clone()
    }

    /// What `command` answered on box `i`: its `reply` line's fields.
    fn ask(&mut self, i: usize, command: &str) -> BTreeMap<String, String> {
        self.command(i, command);
        self.last(i, "reply").unwrap()
    }

    /// One `GET /` for app host `host` through box `i`'s layer 7 router, run for 1 s; its answer.
    fn via_ingress(&mut self, i: usize, host: &str) -> Got {
        let head = format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: keep-alive\r\n\r\n");
        self.at_door(i, Door::Lan, &head)
    }

    /// One request at one of box `i`'s layer 7 router's listeners, run for 1 s; its answer.
    fn at_door(&mut self, i: usize, door: Door, head: &str) -> Got {
        let now = self.now();
        let remote = SocketAddr::from(([10, 0, 1, 1], 40_001));
        let (client, fx) = self.host(i).ingress_accepted(now, door, remote);
        self.clients.entry((i, client)).or_default();
        self.apply(i, fx);
        self.send(i, client, head.as_bytes());
        let until = self.now + 1_000;
        self.run_until(until);
        assert_eq!(
            self.clients[&(i, client)].closed,
            Some("close"),
            "closed after its answer"
        );
        self.answer(i, client)
    }

    /// Box `i`'s map: digest and count.
    fn map(&mut self, i: usize) -> (String, u64) {
        let reply = self.ask(i, "map");
        (reply["digest"].clone(), reply["count"].parse().unwrap())
    }
}

/// A line's fields if it is of `kind`, values unescaped.
fn fields(line: &str, kind: &str) -> Option<BTreeMap<String, String>> {
    let mut words = line.trim_end().split(' ');
    (words.next() == Some(kind)).then(|| {
        words
            .filter_map(|w| w.split_once('='))
            .map(|(k, v)| (k.to_owned(), unescape(v)))
            .collect()
    })
}

/// An event line's value as it was before escaping (`\xNN` back to its byte).
fn unescape(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && let Some(b) = value
                .get(i + 2..i + 4)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 4;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn form_on(mut net: Net, n: usize) -> Net {
    net.run_until(500);
    let enter = enter_owned(&net.id(0));
    net.command(0, &enter);
    let replies = net.all(0, "reply");
    assert!(
        replies
            .iter()
            .any(|r| r["command"] == "enter" && r.contains_key("mesh")),
        "{replies:?}"
    );
    for i in 1..n {
        let invite = net.invite(0);
        net.command(i, &format!("join {invite}"));
    }
    net.run_until(5_000);
    net
}

fn form(n: usize) -> Net {
    form_on(Net::new(n), n)
}

fn assert_one_mesh(net: &Net, live: &[usize]) {
    let digest = net.last(live[0], "digest").unwrap()["value"].clone();
    for &i in live {
        assert_eq!(net.last(i, "digest").unwrap()["value"], digest, "box {i}");
        let members: BTreeSet<String> = net
            .all(i, "member-added")
            .into_iter()
            .map(|f| f["node"].clone())
            .collect();
        assert_eq!(members.len(), net.hosts.len(), "box {i}: {members:?}");
    }
}

/// Every box in `live` holds the same map, of `count` keys.
fn assert_one_map(net: &mut Net, live: &[usize], count: u64) {
    let first = net.map(live[0]);
    assert_eq!(first.1, count, "box {}'s map", live[0]);
    for &i in &live[1..] {
        assert_eq!(net.map(i), first, "box {i}'s map");
    }
}

#[test]
fn three_boxes_link_once_each_and_form_one_mesh() {
    let mut net = form(3);
    assert_one_mesh(&net, &[0, 1, 2]);
    net.run_until(8_000);
    for i in 0..3 {
        for j in (0..3).filter(|&j| j != i) {
            assert_eq!(net.health(i, j).as_deref(), Some("up"), "{i} sees {j}");
        }
        // Each box dialed every address and was dialed by every other: one link per pair,
        // and no link went down.
        assert_eq!(net.all(i, "link-down"), Vec::new(), "box {i}");
        let ups = net.all(i, "link-up");
        let peers: BTreeSet<&String> = ups.iter().map(|f| &f["peer"]).collect();
        assert_eq!(peers.len(), 2, "box {i}: {ups:?}");
        // Its own address, among its configured peers, was left out and never dialed
        // (decision 7 in `PLAN.md`): no dial found itself.
        let host = net.hosts[i].as_ref().unwrap();
        let left = net.all(i, "peer-left-out");
        assert_eq!(left.len(), 1, "box {i}: {left:?}");
        assert_eq!(left[0]["address"], addr(i).to_string(), "box {i}");
        assert!(host.targets.iter().all(|t| t.addr != addr(i) && !t.is_self));
        assert_eq!(host.targets.len(), 2, "box {i}");
        assert_eq!(host.links.len(), 2, "box {i}");
    }
}

#[test]
fn a_box_that_closes_leaves_no_link_behind_and_takes_none() {
    let mut net = form(3);
    net.run_until(6_000);
    let id2 = net.id(2);
    // `leave` closes nothing: the box still serves the copies the others take (decision 0063).
    net.command(2, "leave");
    net.run_until(6_500);
    assert_eq!(net.host(2).links.len(), 2);
    let seen = [0, 1].map(|i| net.all(i, "link-up").len());
    net.command(2, "close");
    let said = net.last(2, "reply").unwrap();
    assert_eq!((&*said["command"], &*said["links"]), ("close", "2"));
    net.run_until(6_600);
    for i in [0, 1] {
        let downs = net.all(i, "link-down");
        assert_eq!(downs.len(), 1, "box {i}: {downs:?}");
        assert_eq!(downs[0]["peer"], id2);
        assert_eq!(downs[0]["reason"], "closed by the peer", "box {i}");
        assert_eq!(net.host(i).links.len(), 1, "box {i} keeps its other link");
    }
    // It goes on for longer than a host lets it, and dials nobody; the others, who dial it, get no
    // link from it. (karyon takes no connection any more.)
    let dials = net.all(2, "link-up").len();
    net.run_until(10_000);
    assert_eq!(net.host(2).links.len(), 0);
    assert_eq!(net.all(2, "link-up").len(), dials);
    for i in [0, 1] {
        assert_eq!(net.all(i, "link-down").len(), 1, "box {i}");
    }
    // One that came up as it closed is ended.
    let (now, peer) = (net.now(), net.ids[0].unwrap());
    let info = LinkInfo {
        inbound: true,
        remote: Some(addr(0)),
    };
    let late = net.host(2).link_up(now, peer, info);
    assert!(matches!(&late[..], [Effect::Close { peer: p }] if *p == peer));
    // Started again it is linked at once: nothing of its last run is in the way.
    net.stop(2);
    net.start(2);
    net.run_until(11_000);
    for i in [0, 1] {
        assert!(net.all(i, "link-up").len() > seen[i], "box {i}");
        assert_eq!(net.host(i).links.len(), 2, "box {i}");
    }
    assert_eq!(net.host(2).links.len(), 2);
}

#[test]
fn an_unplugged_box_goes_down_and_comes_back_from_its_store() {
    let mut net = form(3);
    net.command(1, "put site/mode eco");
    net.run_until(6_000);
    let id2 = net.id(2);
    let before = net.map(2);
    net.stop(2);
    net.run_until(25_000);
    for i in [0, 1] {
        assert_eq!(net.health(i, 2).as_deref(), Some("down"), "box {i}");
        let downs = net.all(i, "link-down");
        assert!(
            downs
                .iter()
                .any(|f| f["peer"] == id2 && f["reason"] == "keep-alive")
        );
    }
    let facts_written = net.all(2, "reply").len();
    net.start(2);
    assert_eq!(net.id(2), id2, "the same key, from the store");
    let booted = net.last(2, "booted").unwrap();
    assert_eq!(booted["stored"], "yes");
    // Its map came back from the store: three boxes' facts and one setting.
    assert_eq!(booted["entries"], "4");
    assert_eq!(net.map(2), before);
    net.run_until(30_000);
    for i in [0, 1] {
        assert_eq!(net.health(i, 2).as_deref(), Some("up"), "box {i}");
    }
    assert_one_mesh(&net, &[0, 1, 2]);
    // Its facts were on the disk already: not written again.
    let replies = net.all(2, "reply");
    assert!(
        replies[facts_written..]
            .iter()
            .all(|r| r["command"] != "facts"),
        "{replies:?}"
    );
    assert_one_map(&mut net, &[0, 1, 2], 4);
}

#[test]
fn a_split_heals_into_one_digest_and_one_map() {
    // Boxes 0 to 2 form a mesh; box 3 is new.
    let mut net = Net::new(4);
    net.run_until(500);
    let enter = enter_owned(&net.id(0));
    net.command(0, &enter);
    for i in 1..3 {
        let invite = net.invite(0);
        net.command(i, &format!("join {invite}"));
    }
    net.run_until(5_000);
    // Box 2 is cut off from the rest; box 1 invites box 3 meanwhile.
    for j in [0, 1, 3] {
        net.cut.insert((j.min(2), j.max(2)));
    }
    net.run_until(6_000);
    let invite = net.invite(1);
    net.command(3, &format!("join {invite}"));
    net.run_until(7_000);
    // Both sides write the same setting, and keys of their own.
    net.command(0, "put site/mode eco");
    net.command(2, "put site/mode fast");
    net.command(2, "put right/only r");
    net.command(3, "put left/only l");
    net.run_until(25_000);
    assert_eq!(net.health(0, 2).as_deref(), Some("down"));
    assert_ne!(
        net.last(0, "digest").unwrap()["value"],
        net.last(2, "digest").unwrap()["value"]
    );
    assert_ne!(net.map(0), net.map(2));
    net.cut.clear();
    net.run_until(40_000);
    assert_one_mesh(&net, &[0, 1, 2, 3]);
    for i in 0..4 {
        for j in (0..4).filter(|&j| j != i) {
            assert_eq!(net.health(i, j).as_deref(), Some("up"), "{i} sees {j}");
        }
    }
    // Four boxes' facts and three keys, one winner for the setting everywhere.
    assert_one_map(&mut net, &[0, 1, 2, 3], 7);
    let winner = net.ask(0, "get site/mode")["value"].clone();
    for i in 1..4 {
        assert_eq!(net.ask(i, "get site/mode")["value"], winner, "box {i}");
        assert_eq!(net.ask(i, "get left/only")["value"], "l");
    }
}

/// Admission (decision D8): a peer that is not a member speaks only gossip's channel. Its
/// frames on every other channel, resets of them included, reach no consumer and are counted
/// (`refused`); a member's are taken. A malformed frame, or a control message that is not a
/// reset, ends the link.
#[test]
fn a_non_member_speaks_only_gossip_and_bad_frames_end_the_link() {
    let mut net = form(2);
    let stranger = bramble_keys::SecretKey::from_bytes(&[9; 32]).node_id();
    let member = net.hosts[1].as_ref().unwrap().node_id();
    let now = net.now();
    let host = net.host(0);
    let info = LinkInfo {
        inbound: true,
        remote: Some(addr(5)),
    };
    let fx = host.link_up(now, stranger, info);
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Print(l) if l.starts_with("link-up"))),
        "{fx:?}"
    );
    let state = link::frame(Channel::STATE, &[1, 2, 3]).unwrap();
    let store = link::frame(Channel::STORE, &[1]).unwrap();
    let reset = link::frame(Channel::CONTROL, &Control::Reset(Channel::STATE).encode()).unwrap();
    let gossip = link::frame(Channel::GOSSIP, &[0xff]).unwrap();
    for f in [&state, &store, &reset, &gossip] {
        let fx = host.frame(now, stranger, f);
        assert!(
            fx.iter().all(|e| !matches!(e, Effect::Close { .. })),
            "{fx:?}"
        );
        assert!(
            fx.iter()
                .all(|e| !matches!(e, Effect::Print(l) if l.starts_with("channel-reset"))),
            "a stranger's reset is not heard: {fx:?}"
        );
    }
    // The same frames from a member are taken (the reset is heard).
    for f in [&state, &store, &reset] {
        host.frame(now, member, f);
    }
    let fx = host.line(now, "stats");
    let refused = |name: &str| -> String {
        fx.iter()
            .find_map(|e| match e {
                Effect::Print(l) => fields(l, "stats").filter(|f| f["channel"] == name),
                _ => None,
            })
            .unwrap()["refused"]
            .clone()
    };
    assert_eq!(refused("state"), "2", "the frame and the reset");
    assert_eq!(refused("store"), "1");
    assert_eq!(refused("gossip"), "0");
    // A frame with no channel byte, then a control message that is no reset: the link ends.
    let fx = host.frame(now, stranger, &[]);
    assert!(fx.contains(&Effect::Close { peer: stranger }), "{fx:?}");
    assert!(!host.links.contains_key(&stranger));
    let fx = host.frame(now, member, &[0, 0x09]);
    assert!(fx.contains(&Effect::Close { peer: member }), "{fx:?}");
}

#[test]
fn a_box_that_meets_has_its_router_whole_within_its_boot() {
    let mut net = Net::build(1, None, vec![false], true);
    net.meet = true;
    let segment = |net: &Net| net.routers[0].as_ref().map(|r| r.segment.is_some());
    // In no mesh: a router for its way out, with no segment to state (decision 0090).
    net.stop(0);
    net.start(0);
    assert_eq!(segment(&net), Some(false));
    // A member since 20 ms after its start: the router with its segment, in the same instant.
    net.run_until(20);
    let enter = enter_owned(&net.id(0));
    net.command(0, &enter);
    assert_eq!(segment(&net), Some(true));
    // Started again as a member: its first router, all `start` lets a boot ask for, has it.
    net.run_until(5_000);
    net.stop(0);
    net.routers[0] = None;
    net.start(0);
    assert_eq!(segment(&net), Some(true));
}

#[test]
fn commands_go_to_the_consumer_of_their_first_word() {
    let mut net = Net::new(1);
    net.command(0, "invite");
    assert!(net.last(0, "reply").unwrap()["refused"].contains("not a member"));
    // A box that is no member holds an empty map and takes no write.
    assert_eq!(net.ask(0, "put a b")["refused"], "not a member");
    assert_eq!(net.ask(0, "map")["member"], "no");
    net.command(0, "fly");
    assert!(net.last(0, "command-error").unwrap()["reason"].contains("put"));
    net.command(0, "put %61 b");
    assert!(net.last(0, "command-error").unwrap()["reason"].contains("canonical"));
    net.command(0, "claim");
    // `claim` is gone (decision 0081): a mesh is entered by the owner's admission.
    let error = net.last(0, "command-error").unwrap()["reason"].clone();
    assert!(error.starts_with("claim: not a command"), "{error}");
    assert!(error.contains("enter"), "{error}");
    let enter = enter_owned(&net.id(0));
    net.command(0, &enter);
    // The enter's reply, then the facts the new member wrote.
    let replies = net.all(0, "reply");
    let [.., entered, facts] = &replies[..] else {
        panic!("{replies:?}")
    };
    assert_eq!(entered["command"], "enter");
    assert!(entered.contains_key("mesh"));
    assert_eq!(facts["command"], "facts");
    let text = net.invite(0);
    assert!(text.starts_with("BRAMBLE-INVITE:"));
    // Now a member: its facts are written, and so is what the owner puts.
    let id = net.id(0);
    let facts = net.ask(0, &format!("get @{id}/facts"));
    assert_eq!(facts["value"], "%02%00", "version 2, no fields");
    assert_eq!(net.ask(0, "put site/mode eco")["version"], "2");
    assert_eq!(net.ask(0, "get site/mode")["value"], "eco");
    assert_eq!(net.ask(0, "delete site/mode")["version"], "3");
    assert_eq!(net.ask(0, "get site/mode")["deleted"], "yes");
    assert_eq!(net.ask(0, "get nothing")["absent"], "yes");
    assert_eq!(net.ask(0, "fill obj/ 7 3 x")["keys"], "3");
    assert_eq!(net.ask(0, "get obj/000009")["value"], "x");
    assert_eq!(net.ask(0, &format!("put @{id}/x y"))["version"], "7");
    let other = "ab".repeat(32);
    assert_eq!(
        net.ask(0, &format!("put @{other}/x y"))["refused"],
        "another node's owned key"
    );
    // One `changed` line per key changed: facts, mode twice, three fills, one owned key.
    assert_eq!(net.all(0, "changed").len(), 7);
    net.command(0, "stats");
    let stats = net.all(0, "stats");
    assert_eq!(stats.len(), 6);
    assert_eq!(stats[2]["channel"], "state");
    assert_eq!(stats[3]["channel"], "store");
    assert_eq!(stats[4]["channel"], "net");
    assert_eq!(stats[5]["channel"], "apps");
    // The store holds the mesh's records (the seed and the box's grant), gossip's blob and the
    // map's entries (decision 0081, section 3).
    let host = net.hosts[0].as_mut().unwrap();
    let keys: Vec<&[u8]> = host.store.0.keys().map(Vec::as_slice).collect();
    assert_eq!(keys.len(), 9, "{keys:?}");
    assert!(
        keys[..2]
            .iter()
            .all(|k| k.starts_with(b"access/r/") && k.len() == 41)
    );
    assert_eq!(keys[2], b"gossip/held");
    assert!(keys[3..].iter().all(|k| k.starts_with(b"state/")));
}

#[test]
fn a_box_with_a_label_says_so_in_its_facts_and_is_away_when_it_goes() {
    let mut net = form_on(Net::with(3, None, vec![false, false, true]), 3);
    net.run_until(8_000);
    assert_one_map(&mut net, &[0, 1, 2], 3);
    let ids: Vec<String> = (0..3).map(|i| net.id(i)).collect();
    for i in 0..3 {
        for (j, id) in ids.iter().enumerate() {
            let value = net.ask(i, &format!("get @{id}/facts"))["value"].clone();
            // Version 2; box 2 states the low power label (tag 3, no bytes).
            let facts = if j == 2 { "%02%01%03%00%00" } else { "%02%00" };
            assert_eq!(value, facts, "box {i} reads box {j}'s facts");
        }
    }
    // Box 2, a phone, goes: the others say it is down and away; nobody else is ever away.
    net.stop(2);
    net.run_until(30_000);
    for i in 0..2 {
        assert_eq!(net.health(i, 2).as_deref(), Some("down"), "box {i}");
        for line in net.all(i, "health") {
            let quiet = line["state"] != "up";
            let away = line.get("away").map(String::as_str) == Some("yes");
            assert_eq!(away, quiet && line["node"] == ids[2], "box {i}: {line:?}");
        }
    }
    // Facts are read through `bramble-facts`, from the replica.
    let host = net.hosts[1].as_ref().unwrap();
    let readable = host
        .state
        .replica()
        .entries()
        .filter_map(|e| Some((bramble_facts::owner_of(e.key())?, e.value()?)))
        .filter(|(_, v)| Facts::decode(v).is_ok())
        .count();
    assert_eq!(readable, 3);
}

/// The queues under load: a write of 30,000 keys on a slow network (100 bytes per ms, so 1 MiB
/// takes 10 s to cross) sends about 2.9 MB to each peer at once, past a queue of 1 MiB. The
/// state channel is reset on those links and repaired by the replicas; gossip's heartbeats flow
/// all the while, a frame of state at most ahead of each, and health stays `up`. Behind one
/// queue shared by both channels a heartbeat would wait 10 s, past the 5 s after which a peer is
/// suspect.
#[test]
fn a_full_queue_resets_only_its_channel_and_heartbeats_flow() {
    // A full frame of state takes 656 ms to cross.
    let mut net = form_on(Net::with(3, Some(100), vec![false; 3]), 3);
    net.run_until(8_000);
    assert_one_map(&mut net, &[0, 1, 2], 3);
    let healths = (0..3)
        .map(|i| net.all(i, "health").len())
        .collect::<Vec<_>>();
    net.command(
        0,
        "fill obj/ 0 30000 sha256:0123456789abcdef0123456789abcdef",
    );
    // Box 0's queues of the state channel overflowed, one per peer, and nothing else did.
    let resets = net.all(0, "channel-reset");
    assert_eq!(resets.len(), 2, "{resets:?}");
    assert!(
        resets
            .iter()
            .all(|r| r["channel"] == "state" && r["side"] == "local")
    );
    net.run_until(120_000);
    for (i, &before) in healths.iter().enumerate() {
        // No health change at all: every member stayed `up` throughout.
        assert_eq!(net.all(i, "health").len(), before, "box {i}");
        assert!(net.all(i, "link-down").is_empty(), "box {i}");
        for j in (0..3).filter(|&j| j != i) {
            assert_eq!(net.health(i, j).as_deref(), Some("up"), "{i} sees {j}");
        }
    }
    // The peers heard of the resets, in order, and the replicas repaired what was dropped.
    for i in [1, 2] {
        let remote = net.all(i, "channel-reset");
        assert_eq!(remote.len(), 1, "box {i}: {remote:?}");
        assert_eq!(remote[0]["side"], "remote");
    }
    assert_one_map(&mut net, &[0, 1, 2], 30_003);
    net.command(0, "stats");
    let state = net
        .all(0, "stats")
        .into_iter()
        .rfind(|s| s["channel"] == "state")
        .unwrap();
    assert_eq!(state["resets"], "2");
    let peak: usize = state["queue-peak"].parse().unwrap();
    assert!(peak <= QUEUE_BYTES, "{peak}");
}

// ---- The object store. ----

use bramble_store::ObjectHash;

use crate::objects::made;

/// The boxes whose object disk holds a correct copy of `hash`.
fn holders(net: &Net, hash: &ObjectHash) -> Vec<usize> {
    (0..net.disks.len())
        .filter(|&i| {
            net.disks[i]
                .0
                .borrow()
                .get(hash)
                .is_some_and(|b| ObjectHash::of(b) == *hash)
        })
        .collect()
}

/// Box `i`'s last answer to `object-get <key>`.
fn got(net: &Net, i: usize, key: &str) -> BTreeMap<String, String> {
    net.all(i, "reply")
        .into_iter()
        .rev()
        .find(|r| r.get("command").map(String::as_str) == Some("object-get") && r["key"] == key)
        .unwrap_or_else(|| panic!("box {i} never answered the get of {key}"))
}

#[test]
fn an_object_is_stored_safe_and_read_from_every_box() {
    let mut net = form(4);
    net.run_until(8_000);
    net.command(0, "object-put site/index.html <h1>hello</h1>");
    let hash = ObjectHash::of(b"<h1>hello</h1>");
    let stored = net.last(0, "stored").expect("stored at once");
    assert_eq!(stored["hash"], hash.to_string());
    assert_eq!(stored["size"], "14");
    net.run_until(9_000);
    assert_eq!(net.last(0, "safe").unwrap()["hash"], hash.to_string());
    for i in 0..4 {
        net.command(i, "object-get site/index.html");
    }
    net.run_until(10_000);
    for i in 0..4 {
        let reply = got(&net, i, "site/index.html");
        assert_eq!(reply["hash"], hash.to_string(), "box {i}");
        assert_eq!(reply["size"], "14", "box {i}");
    }
    // Two copies, and a box that holds none read it too.
    let held = holders(&net, &hash);
    assert_eq!(held.len(), 2, "{held:?}");
    assert!((0..4).any(|i| !held.contains(&i)));
    // The index is in every box's map, and the store wrote nothing to the state store.
    for i in 0..4 {
        let entry = net.ask(i, "get store/site/index.html");
        assert!(entry.contains_key("value"), "box {i}: {entry:?}");
        let host = net.hosts[i].as_ref().unwrap();
        assert!(host.store.0.keys().all(|k| !k.starts_with(b"store/")));
    }
    // A delete, and a get after it.
    net.command(1, "object-delete site/index.html");
    assert_eq!(net.last(1, "reply").unwrap()["deleted"], "yes");
    net.run_until(11_000);
    net.command(2, "object-get site/index.html");
    assert_eq!(got(&net, 2, "site/index.html")["absent"], "yes");
}

/// Boxes 0 and 1 say they are at site `a`, 2 and 3 at `b`: the site is in their facts, and
/// every object has one copy at each site (decision 0026).
#[test]
fn copies_spread_over_the_sites_boxes_state() {
    let sites = ["a", "a", "b", "b"].map(bramble_facts::Site::new).to_vec();
    let mut net = form_on(Net::build_at(4, None, vec![false; 4], false, sites), 4);
    net.run_until(8_000);
    let id = net.id(2);
    assert_eq!(
        net.ask(0, &format!("get @{id}/facts"))["value"],
        "%02%01%01%00%01b"
    );
    for k in 0..8 {
        net.command(0, &format!("object-put k{k} value-{k}"));
    }
    net.run_until(10_000);
    for k in 0..8 {
        let hash = ObjectHash::of(format!("value-{k}").as_bytes());
        let held = holders(&net, &hash);
        assert_eq!(held.len(), 2, "k{k}: {held:?}");
        assert!(
            held.iter().any(|i| *i < 2) && held.iter().any(|i| *i >= 2),
            "k{k}: one copy at each site: {held:?}"
        );
    }
}

#[test]
fn a_box_that_is_no_member_refuses_object_commands() {
    let mut net = Net::new(1);
    net.command(0, "object-put a b");
    assert_eq!(net.last(0, "reply").unwrap()["refused"], "not a member");
    net.command(0, "object-make a 2000000 1");
    assert_eq!(net.last(0, "reply").unwrap()["refused"], "not a member");
    net.command(0, "objects");
    assert_eq!(net.last(0, "reply").unwrap()["held"], "0");
}

/// The order of one put's effects across consumers (`host.rs`, "Cross-consumer effects"), and
/// the same lines on two runs.
#[test]
fn a_puts_effects_across_consumers_come_in_one_order_on_every_run() {
    let run = || {
        let mut net = form(3);
        net.run_until(8_000);
        net.hosts[0].as_mut().unwrap().journal.clear();
        let now = net.now();
        let fx = net.host(0).line(now, "object-put k v");
        let journal = net.hosts[0].as_ref().unwrap().journal.clone();
        net.apply(0, fx);
        net.run_until(12_000);
        (journal, net.lines.clone())
    };
    let (journal, lines) = run();
    let pos = |s: &str| {
        journal
            .iter()
            .position(|j| j == s)
            .unwrap_or_else(|| panic!("no {s:?} in {journal:#?}"))
    };
    // The store asks for the index write first: its bytes are on its disk already.
    assert_eq!(journal[0], "store tell write", "{journal:#?}");
    // The map's record is durable before its answer is heard, and the answer before `stored`.
    assert!(pos("write state/store/k") < pos("state tell written"));
    assert!(pos("state tell written") < pos("state tell entries"));
    assert!(pos("state tell entries") < pos("store print stored"));
    let (journal2, lines2) = run();
    assert_eq!(journal, journal2);
    assert_eq!(lines, lines2);
}

/// Objects of a megabyte on a slow network (100 bytes per ms: a megabyte takes ten seconds to
/// cross): the store keeps at most two fetches in flight per link, so its queue never comes
/// near a megabyte, no channel is reset, and gossip's heartbeats flow: no health changes.
#[test]
fn megabyte_objects_move_without_a_reset_while_heartbeats_flow() {
    let mut net = form_on(Net::with(3, Some(100), vec![false; 3]), 3);
    net.run_until(8_000);
    let healths: Vec<usize> = (0..3).map(|i| net.all(i, "health").len()).collect();
    for k in 0..4 {
        net.command(0, &format!("object-make video/{k} 1048576 1"));
    }
    assert_eq!(net.all(0, "stored").len(), 4);
    net.run_until(200_000);
    assert_eq!(net.all(0, "safe").len(), 4);
    for (i, &before) in healths.iter().enumerate() {
        assert!(net.all(i, "channel-reset").is_empty(), "box {i}");
        assert!(net.all(i, "link-down").is_empty(), "box {i}");
        assert_eq!(net.all(i, "health").len(), before, "box {i}");
        net.command(i, "stats");
        let store = net
            .all(i, "stats")
            .into_iter()
            .rfind(|s| s["channel"] == "store")
            .unwrap();
        let peak: usize = store["queue-peak"].parse().unwrap();
        assert!(peak <= QUEUE_BYTES / 4, "box {i}: {peak}");
    }
    for k in 0..4 {
        let hash = ObjectHash::of(&made(format!("video/{k}").as_bytes(), 1, 1 << 20));
        assert_eq!(holders(&net, &hash).len(), 2, "video/{k}");
    }
}

/// Pull the plug: a box whose objects are safe is lost for good, with its disks. Every object
/// is read from the others, before the copies are remade and after, and ends on two boxes.
#[test]
fn a_lost_boxs_objects_are_read_from_the_others_and_their_copies_remade() {
    let mut net = form(4);
    net.run_until(8_000);
    let hashes: Vec<ObjectHash> = (0..6)
        .map(|k| {
            net.command(0, &format!("object-make photos/{k} 3000 1"));
            ObjectHash::of(&made(format!("photos/{k}").as_bytes(), 1, 3000))
        })
        .collect();
    net.run_until(10_000);
    assert_eq!(net.all(0, "safe").len(), 6);
    net.stop(0);
    net.stores[0] = Memory::default();
    net.disks[0].0.borrow_mut().clear();
    for at in [20_000, 70_000] {
        net.run_until(at);
        for i in 1..4 {
            for k in 0..6 {
                net.command(i, &format!("object-get photos/{k}"));
            }
        }
        net.run_until(at + 2_000);
        for i in 1..4 {
            for (k, hash) in hashes.iter().enumerate() {
                let reply = got(&net, i, &format!("photos/{k}"));
                assert_eq!(reply["hash"], hash.to_string(), "box {i} at {at} ms");
            }
        }
    }
    for hash in &hashes {
        assert_eq!(holders(&net, hash).len(), 2, "{hash}");
    }
}

// ---- The store interface. ----

/// One response, as the test's client read it.
#[derive(Debug)]
struct Got {
    status: u16,
    fields: BTreeMap<String, String>,
    body: Vec<u8>,
}

impl Got {
    fn field(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(String::as_str)
    }

    /// The S3 error code in the body.
    fn code(&self) -> String {
        let body = String::from_utf8_lossy(&self.body);
        body.split_once("<Code>")
            .and_then(|(_, rest)| rest.split_once("</Code>"))
            .map_or(String::new(), |(c, _)| c.to_owned())
    }
}

/// A `PUT` of `body` on `path`, with `extra` header lines (each ending in CRLF).
fn put_request(path: &str, body: &[u8], extra: &str) -> Vec<u8> {
    let mut out = format!(
        "PUT {path} HTTP/1.1\r\nHost: n0\r\nContent-Length: {}\r\n{extra}{}\r\n",
        body.len(),
        auth("PUT", path, body),
    )
    .into_bytes();
    out.extend_from_slice(body);
    out
}

/// A request without a body, signed by the owner if it writes.
fn bare(method: &str, path: &str) -> Vec<u8> {
    let auth = if method == "DELETE" {
        auth(method, path, b"")
    } else {
        String::new()
    };
    format!("{method} {path} HTTP/1.1\r\nHost: n0\r\n{auth}\r\n").into_bytes()
}

/// The owner key of these tests' meshes.
const OWNER: [u8; 32] = [0x0e; 32];

/// `enter` with an admission [`OWNER`]'s key signed for the box `node` (hex): the box is a
/// member of the mesh of that key's seed (decision 0081).
fn enter_owned(node: &str) -> String {
    format!(
        "enter {}",
        admission(&bramble_keys::OwnerSecret::from_bytes(&OWNER), node)
    )
}

/// The owner's secret as the core's signer, as the owner's tool holds it.
struct OwnerSign<'a>(&'a bramble_keys::OwnerSecret);

impl bramble_access::hook::Sign for OwnerSign<'_> {
    fn public(&self) -> [u8; 32] {
        *self.0.owner_key().as_bytes()
    }
    fn sign(&self, to_be_signed: &[u8]) -> [u8; 64] {
        self.0.sign_record(to_be_signed)
    }
}

/// The owner's seed of these tests' meshes: one mesh per owner secret.
fn seed_of(owner: &bramble_keys::OwnerSecret) -> (bramble_access::hook::MeshId, Vec<u8>) {
    bramble_access::hook::seed(&OwnerSign(owner), [0x6e; 32])
}

/// The text of the admission the owner's tool makes off the box for the node `node` (hex): the
/// seed and the owner's membership grant naming it.
fn admission(owner: &bramble_keys::OwnerSecret, node: &str) -> String {
    let key: [u8; 32] = (0..32)
        .map(|k| u8::from_str_radix(&node[2 * k..2 * k + 2], 16).unwrap())
        .collect::<Vec<u8>>()
        .try_into()
        .unwrap();
    let (mesh, seed) = seed_of(owner);
    let parent = bramble_access::hook::record_id(mesh, &seed).unwrap();
    let grant = bramble_access::hook::Issuer::owner(mesh, &OwnerSign(owner)).membership(
        key,
        None,
        &[parent],
    );
    bramble_access::hook::Admission::new(vec![seed, grant])
        .unwrap()
        .text()
}

/// The owner's signature of a request to `n0`, as header lines, each ending in CRLF; signed
/// within the window of the tests' wall clock, which stays at 0 ms.
fn auth(method: &str, path: &str, body: &[u8]) -> String {
    let owner = bramble_keys::OwnerSecret::from_bytes(&OWNER);
    // A second of its own for every signature, so that two equal requests are two signatures
    // (a box takes each once); all within the window of the box's clock at 0.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let at = 1_000 * (1 + n % 800);
    let s = bramble_sigv4::sign_as_owner(&owner, method, path, "n0", body, at).unwrap();
    s.fields()
        .iter()
        .map(|(n, v)| format!("{n}: {v}\r\n"))
        .collect()
}

/// Who may write from the LAN (decision 0052): the owner, by the owner key the seed names; not
/// a device without a signature, nor one signed with another key, nor one signed too long ago.
/// Anyone may read.
#[test]
fn only_the_owner_writes_from_the_lan() {
    let mut net = form(2);
    net.run_until(8_000);
    let bytes = made(b"board/n1", 1, 100);
    let (_, reply) = net.request(0, &put_request("/board/n1", &bytes, ""), 1_000);
    assert_eq!(reply.status, 200, "{reply:?}");

    // Unsigned: a put and a delete are refused, a get is served.
    let unsigned_put = [
        b"PUT /board/n2 HTTP/1.1\r\nHost: n0\r\nContent-Length: 3\r\n\r\n".to_vec(),
        b"abc".to_vec(),
    ]
    .concat();
    let (client, reply) = net.request(1, &unsigned_put, 100);
    assert_eq!((reply.status, reply.code()), (403, "AccessDenied".into()));
    assert_eq!(net.clients[&(1, client)].closed, Some("close"));
    let delete = b"DELETE /board/n1 HTTP/1.1\r\nHost: n0\r\n\r\n";
    let (_, reply) = net.request(1, delete, 100);
    assert_eq!((reply.status, reply.code()), (403, "AccessDenied".into()));
    let (_, reply) = net.request(1, &bare("GET", "/board/n1"), 100);
    assert_eq!((reply.status, reply.body.len()), (200, 100));

    // Signed with a key the seed does not name.
    let stranger = bramble_keys::OwnerSecret::from_bytes(&[0x0f; 32]);
    let s =
        bramble_sigv4::sign_as_owner(&stranger, "DELETE", "/board/n1", "n0", b"", 1_000).unwrap();
    let fields: String = s
        .fields()
        .iter()
        .map(|(n, v)| format!("{n}: {v}\r\n"))
        .collect();
    let request = format!("DELETE /board/n1 HTTP/1.1\r\nHost: n0\r\n{fields}\r\n");
    let (_, reply) = net.request(1, request.as_bytes(), 100);
    assert_eq!(
        (reply.status, reply.code()),
        (403, "InvalidAccessKeyId".into())
    );

    // The owner's, but sixteen minutes from the box's clock.
    let owner = bramble_keys::OwnerSecret::from_bytes(&OWNER);
    let late = 16 * 60 * 1_000;
    let s = bramble_sigv4::sign_as_owner(&owner, "DELETE", "/board/n1", "n0", b"", late).unwrap();
    let fields: String = s
        .fields()
        .iter()
        .map(|(n, v)| format!("{n}: {v}\r\n"))
        .collect();
    let request = format!("DELETE /board/n1 HTTP/1.1\r\nHost: n0\r\n{fields}\r\n");
    let (_, reply) = net.request(1, request.as_bytes(), 100);
    assert_eq!(
        (reply.status, reply.code()),
        (403, "RequestTimeTooSkewed".into())
    );

    // Signed for another box's address.
    let s = bramble_sigv4::sign_as_owner(&owner, "DELETE", "/board/n1", "n9", b"", 1_000).unwrap();
    let fields: String = s
        .fields()
        .iter()
        .map(|(n, v)| format!("{n}: {v}\r\n"))
        .collect();
    let request = format!("DELETE /board/n1 HTTP/1.1\r\nHost: n0\r\n{fields}\r\n");
    let (_, reply) = net.request(1, request.as_bytes(), 100);
    assert_eq!(
        (reply.status, reply.code()),
        (403, "SignatureDoesNotMatch".into())
    );

    // Signed for an address, and sent with it, to a box that does not have it: a request signed
    // for one box is not taken by another.
    let s =
        bramble_sigv4::sign_as_owner(&owner, "DELETE", "/board/n1", "10.9.9.9:8080", b"", 2_000)
            .unwrap();
    let fields: String = s
        .fields()
        .iter()
        .map(|(n, v)| format!("{n}: {v}\r\n"))
        .collect();
    let request = format!("DELETE /board/n1 HTTP/1.1\r\nHost: 10.9.9.9:8080\r\n{fields}\r\n");
    let (_, reply) = net.request(1, request.as_bytes(), 100);
    assert_eq!((reply.status, reply.code()), (403, "AccessDenied".into()));

    // The owner's delete, through the other box.
    let (_, reply) = net.request(1, &bare("DELETE", "/board/n1"), 100);
    assert_eq!(reply.status, 204);
    assert_eq!(reply.field("x-bramble-existed"), Some("yes"));
    net.run_until(net.now + 1_000);
    let (_, reply) = net.request(0, &bare("GET", "/board/n1"), 100);
    assert_eq!(reply.status, 404);
}

/// A box in no mesh knows no owner key: nothing writes through its interfaces from the LAN.
#[test]
fn a_box_in_no_mesh_takes_no_writes_from_the_lan() {
    let mut net = Net::new(1);
    net.run_until(5_000);
    let (_, reply) = net.request(0, &put_request("/board/n1", b"abc", ""), 100);
    assert_eq!(
        (reply.status, reply.code()),
        (403, "InvalidAccessKeyId".into())
    );
}

/// A client puts through one box and reads through every box; HEAD, DELETE and the owner's
/// commands see the same objects.
#[test]
fn a_client_puts_through_one_box_and_reads_through_every_box() {
    let mut net = form(4);
    net.run_until(8_000);
    let bytes = made(b"photos/a", 1, 5_000);
    let hash = ObjectHash::of(&bytes);
    let etag = format!("\"{hash}\"");
    let request = put_request("/photos/a", &bytes, "x-bramble-wait: safe\r\n");
    let (_, reply) = net.request(0, &request, 1_000);
    assert_eq!(reply.status, 200, "{reply:?}");
    assert_eq!(reply.field("x-bramble-ack"), Some("safe"));
    assert_eq!(reply.field("etag"), Some(etag.as_str()));
    // The node's own lines: stored, then the answer.
    assert_eq!(net.last(0, "stored").unwrap()["hash"], hash.to_string());
    assert_eq!(net.last(0, "http").unwrap()["ack"], "safe");
    for i in 0..4 {
        let (_, reply) = net.request(i, &bare("GET", "/photos/a"), 1_000);
        assert_eq!(reply.status, 200, "box {i}");
        assert_eq!(reply.body, bytes, "box {i}");
        assert_eq!(reply.field("etag"), Some(etag.as_str()));
    }
    net.command(3, "object-get photos/a");
    assert_eq!(got(&net, 3, "photos/a")["hash"], hash.to_string());
    let (_, reply) = net.request(2, &bare("HEAD", "/photos/a"), 100);
    assert_eq!(reply.status, 200);
    assert_eq!(reply.field("content-length"), Some("5000"));
    assert!(reply.body.is_empty());
    let (_, reply) = net.request(1, &bare("DELETE", "/photos/a"), 100);
    assert_eq!(
        (reply.status, reply.field("x-bramble-existed")),
        (204, Some("yes"))
    );
    let later = net.now + 1_000;
    net.run_until(later);
    let (_, reply) = net.request(3, &bare("GET", "/photos/a"), 1_000);
    assert_eq!((reply.status, reply.code()), (404, "NoSuchKey".to_owned()));
    let (_, reply) = net.request(3, &bare("DELETE", "/photos/a"), 100);
    assert_eq!(
        (reply.status, reply.field("x-bramble-existed")),
        (204, Some("no"))
    );
}

/// A put answers `stored` at once unless it asks to wait; one that waits on a box whose second
/// box is off is told, when its wait is over, that the object is stored and not yet safe. With
/// a second box, the wait ends in `safe`.
#[test]
fn the_two_acknowledgements() {
    let mut net = form(2);
    net.run_until(8_000);
    net.stop(1);
    let (_, reply) = net.request(0, &put_request("/notes/a", b"one", ""), 10);
    assert_eq!(
        (reply.status, reply.field("x-bramble-ack")),
        (200, Some("stored"))
    );
    let request = put_request(
        "/notes/b",
        b"two",
        "x-bramble-wait: safe\r\nx-bramble-wait-ms: 2000\r\n",
    );
    let client = net.connect(0);
    net.send(0, client, &request);
    let almost = net.now + 1_990;
    net.run_until(almost);
    assert!(
        net.clients[&(0, client)].written.is_empty(),
        "answered early"
    );
    net.run_until(almost + 20);
    let reply = net.answer(0, client);
    assert_eq!(
        (reply.status, reply.field("x-bramble-ack")),
        (202, Some("stored"))
    );
    assert_eq!(reply.field("x-bramble-short"), None);
    let mut net = form(2);
    net.run_until(8_000);
    let request = put_request("/notes/c", b"three", "x-bramble-wait: safe\r\n");
    let (_, reply) = net.request(1, &request, 1_000);
    assert_eq!(
        (reply.status, reply.field("x-bramble-ack")),
        (200, Some("safe"))
    );
}

/// A put that waits for `safe` on a mesh of one box is answered at once, stored and short of
/// members, never safe; the same bytes put again too. A box that joins later takes its copy.
#[test]
fn a_box_alone_answers_a_put_that_waits_at_once() {
    let mut net = Net::new(2);
    net.run_until(500);
    let enter = enter_owned(&net.id(0));
    net.command(0, &enter);
    net.run_until(1_000);
    for key in ["/tally/a", "/tally/b"] {
        let request = put_request(key, b"press", "x-bramble-wait: safe\r\n");
        let (_, reply) = net.request(0, &request, 10);
        assert_eq!(
            (reply.status, reply.field("x-bramble-ack")),
            (202, Some("stored")),
            "{key}"
        );
        assert_eq!(reply.field("x-bramble-short"), Some("members"), "{key}");
    }
    assert_eq!(net.last(0, "short").unwrap()["why"], "members");
    assert!(net.all(0, "safe").is_empty());
    let invite = net.invite(0);
    net.command(1, &format!("join {invite}"));
    net.run_until(8_000);
    assert_eq!(net.all(0, "safe").len(), 1, "one line for the object");
    net.stop(0);
    let (_, reply) = net.request(1, &bare("GET", "/tally/a"), 1_000);
    assert_eq!((reply.status, reply.body.as_slice()), (200, &b"press"[..]));
}

/// A put waits for a member that is off; a box that joins meanwhile takes the copy, and the
/// wait ends in `safe`.
#[test]
fn a_box_that_joins_during_a_wait_makes_the_put_safe() {
    let mut net = Net::new(3);
    net.run_until(500);
    let enter = enter_owned(&net.id(0));
    net.command(0, &enter);
    let invite = net.invite(0);
    net.command(1, &format!("join {invite}"));
    net.run_until(8_000);
    net.stop(1);
    net.run_until(9_000);
    let client = net.connect(0);
    let request = put_request("/notes/d", b"four", "x-bramble-wait: safe\r\n");
    net.send(0, client, &request);
    net.run_until(10_000);
    assert!(net.clients[&(0, client)].written.is_empty(), "it waits");
    let invite = net.invite(0);
    net.command(2, &format!("join {invite}"));
    net.run_until(18_000);
    let reply = net.answer(0, client);
    assert_eq!(
        (reply.status, reply.field("x-bramble-ack")),
        (200, Some("safe"))
    );
}

/// An object whose holders cannot be reached is `503 ObjectUnavailable`, naming its hash; a
/// key that names nothing is `404`.
#[test]
fn unavailable_is_not_absent() {
    let mut net = form(3);
    net.run_until(8_000);
    let bytes = made(b"docs/a", 1, 2_000);
    let hash = ObjectHash::of(&bytes);
    let request = put_request("/docs/a", &bytes, "x-bramble-wait: safe\r\n");
    let (_, reply) = net.request(0, &request, 1_000);
    assert_eq!(reply.field("x-bramble-ack"), Some("safe"));
    net.run_until(net.now + 2_000);
    let held = holders(&net, &hash);
    let outsider = (0..3)
        .find(|i| !held.contains(i))
        .expect("a box without a copy");
    for i in (0..3).filter(|&i| i != outsider) {
        net.cut.insert((i.min(outsider), i.max(outsider)));
    }
    net.run_until(net.now + 10_000);
    let (_, reply) = net.request(outsider, &bare("GET", "/docs/a"), 1_000);
    assert_eq!(
        (reply.status, reply.code()),
        (503, "ObjectUnavailable".to_owned())
    );
    let named = hash.to_string();
    assert_eq!(reply.field("x-bramble-unavailable"), Some(named.as_str()));
    // HEAD answers from the index, which still names it.
    let (_, reply) = net.request(outsider, &bare("HEAD", "/docs/a"), 10);
    assert_eq!(reply.status, 200);
    let (_, reply) = net.request(outsider, &bare("GET", "/docs/none"), 10);
    assert_eq!(reply.status, 404);
}

/// What a request cannot drive: an object over the cap (refused before its body is read), a
/// head over 8 KiB, a malformed head, a head that never ends, more connections than allowed.
#[test]
fn oversized_malformed_and_slow_requests_are_answered_and_closed() {
    let mut net = form(1);
    // A body over a chunk that names no SHA-256 (decision 0072); the owner signs with one, so
    // this put is unsigned: refused before its body either way.
    let head = "PUT /big/a HTTP/1.1\r\nHost: n0\r\nContent-Length: 1048577\r\n\
                Expect: 100-continue\r\n\r\n";
    let (client, reply) = net.request(0, head.as_bytes(), 10);
    assert_eq!(
        (reply.status, reply.code()),
        (403, "AccessDenied".to_owned())
    );
    assert_eq!(reply.field("connection"), Some("close"));
    assert_eq!(net.responses(0, client, &[]).len(), 1, "no 100 Continue");
    assert_eq!(net.clients[&(0, client)].closed, Some("close"));
    let long = format!("GET /big/a HTTP/1.1\r\nX: {}", "a".repeat(9_000));
    let (client, reply) = net.request(0, long.as_bytes(), 10);
    assert_eq!(reply.code(), "RequestHeaderSectionTooLarge");
    assert_eq!(net.clients[&(0, client)].closed, Some("close"));
    let (_, reply) = net.request(0, b"HELLO THERE\r\n\r\n", 10);
    assert_eq!(
        (reply.status, reply.code()),
        (400, "InvalidRequest".to_owned())
    );
    // A head that trickles is answered after 10 s; a connection that says nothing is closed
    // after 15 s, unanswered.
    let slow = net.connect(0);
    net.send(0, slow, b"GET /big/a HTT");
    let idle = net.connect(0);
    let almost = net.now + 9_990;
    net.run_until(almost);
    assert!(net.clients[&(0, slow)].written.is_empty());
    net.run_until(almost + 20);
    assert_eq!(net.answer(0, slow).code(), "RequestTimeout");
    net.run_until(almost + 5_100);
    assert_eq!(net.clients[&(0, idle)].closed, Some("close"));
    assert!(net.clients[&(0, idle)].written.is_empty());
    // At most 32 connections; the next is told to slow down.
    let open: Vec<ClientId> = (0..crate::clients::MAX_CLIENTS)
        .map(|_| net.connect(0))
        .collect();
    let extra = net.connect(0);
    assert_eq!(net.answer(0, extra).code(), "SlowDown");
    assert_eq!(net.clients[&(0, extra)].closed, Some("close"));
    assert!(open.iter().all(|c| net.clients[&(0, *c)].closed.is_none()));
}

/// At most four requests hold object bytes: a fifth `PUT` is not read until one of them is
/// done, and is told to slow down if none is within 10 s. Bodies that stop arriving are
/// answered after 30 s; a client that reads nothing is dropped after 30 s. Meanwhile the
/// links carry heartbeats: no health changes.
#[test]
fn requests_that_hold_bytes_are_bounded_and_slow_clients_let_go() {
    let mut net = form(3);
    net.run_until(8_000);
    let healths: Vec<usize> = (0..3).map(|i| net.all(i, "health").len()).collect();
    let head = |k: usize| {
        let body = [b'x'; 1000];
        let auth = auth("PUT", &format!("/slow/{k}"), &body);
        format!("PUT /slow/{k} HTTP/1.1\r\nHost: n0\r\nContent-Length: 1000\r\n{auth}\r\n")
            .into_bytes()
    };
    let slow: Vec<ClientId> = (0..5)
        .map(|k| {
            let c = net.connect(0);
            net.send(0, c, &head(k));
            net.send(0, c, &[b'x'; 10]);
            c
        })
        .collect();
    for c in &slow[..4] {
        assert!(net.clients[&(0, *c)].unread.is_empty());
    }
    assert_eq!(net.clients[&(0, slow[4])].unread.len(), 10);
    net.send(0, slow[0], &[b'x'; 990]);
    net.run_until(net.now + 100);
    assert_eq!(net.answer(0, slow[0]).status, 200);
    assert!(net.clients[&(0, slow[4])].unread.is_empty());
    let late = net.connect(0);
    net.send(0, late, &head(9));
    net.run_until(net.now + 10_050);
    assert_eq!(net.answer(0, late).code(), "SlowDown");
    net.run_until(net.now + 20_000);
    for c in &slow[1..] {
        assert_eq!(net.answer(0, *c).code(), "RequestTimeout", "client {c}");
    }
    let reader = net.connect(0);
    net.clients.get_mut(&(0, reader)).unwrap().stalled = true;
    net.send(0, reader, &bare("GET", "/slow/0"));
    net.run_until(net.now + 29_000);
    assert_eq!(net.clients[&(0, reader)].closed, None);
    net.run_until(net.now + 2_000);
    assert_eq!(net.clients[&(0, reader)].closed, Some("drop"));
    let (_, reply) = net.request(0, &bare("GET", "/slow/0"), 100);
    assert_eq!(reply.body, vec![b'x'; 1000]);
    for (i, &before) in healths.iter().enumerate() {
        assert_eq!(net.all(i, "health").len(), before, "box {i}");
        assert!(net.all(i, "link-down").is_empty(), "box {i}");
    }
}

/// Keep-alive: requests on one connection are answered in order, pipelined ones too, and
/// `Connection: close` ends it. `Expect: 100-continue` is answered before the body is read.
/// A body that does not match its checksum is refused, and the connection goes on.
#[test]
fn one_connection_carries_many_requests() {
    let mut net = form(1);
    let client = net.connect(0);
    let mut both = put_request("/keep/a", b"first", "");
    both.extend(bare("GET", "/keep/a"));
    net.send(0, client, &both);
    net.run_until(net.now + 10);
    let replies = net.responses(0, client, &[]);
    assert_eq!(replies.len(), 2, "{replies:?}");
    assert_eq!(replies[1].body, b"first");
    assert_eq!(net.clients[&(0, client)].closed, None);
    net.send(
        0,
        client,
        format!(
            "PUT /keep/b HTTP/1.1\r\nHost: n0\r\nContent-Length: 6\r\nExpect: 100-continue\r\n\
             {}\r\n",
            auth("PUT", "/keep/b", b"second")
        )
        .as_bytes(),
    );
    assert_eq!(net.responses(0, client, &[]).last().unwrap().status, 100);
    net.send(0, client, b"second");
    net.run_until(net.now + 10);
    assert_eq!(net.answer(0, client).status, 200);
    let wrong = put_request("/keep/c", b"third", "x-amz-checksum-sha256: AAAA\r\n");
    net.send(0, client, &wrong);
    assert_eq!(net.answer(0, client).code(), "BadDigest");
    net.send(
        0,
        client,
        b"GET /keep/b HTTP/1.1\r\nHost: n0\r\nConnection: close\r\n\r\n",
    );
    net.run_until(net.now + 10);
    let reply = net.answer(0, client);
    assert_eq!((reply.status, reply.body.as_slice()), (200, &b"second"[..]));
    assert_eq!(net.clients[&(0, client)].closed, Some("close"));
}

/// A node that stops answers every open request `503` before it stops.
#[test]
fn a_stopping_node_answers_open_requests() {
    let mut net = form(2);
    net.run_until(8_000);
    net.stop(1);
    let waiting = net.connect(0);
    let request = put_request("/wait/a", b"bytes", "x-bramble-wait: safe\r\n");
    net.send(0, waiting, &request);
    let idle = net.connect(0);
    let mut out = Vec::new();
    net.host(0).stop("a test".to_owned(), &mut out);
    let writes: Vec<&Effect> = out
        .iter()
        .filter(|e| matches!(e, Effect::ClientWrite { .. }))
        .collect();
    assert_eq!(writes.len(), 1, "{out:?}");
    let Effect::ClientWrite { client, bytes } = writes[0] else {
        unreachable!()
    };
    assert_eq!(*client, waiting);
    assert!(bytes.starts_with(b"HTTP/1.1 503 "));
    for c in [waiting, idle] {
        assert!(out.contains(&Effect::ClientClose { client: c }));
    }
    assert!(matches!(out.last(), Some(Effect::Stop(_))));
}

// ---- The app network: routes and the layer 7 router (decision 0015). ----

/// Host `n` of the subnet box `i` reports.
fn host_in(net: &mut Net, i: usize, n: u128) -> std::net::Ipv6Addr {
    let subnet = net.ask(i, "appnet")["subnet"].clone();
    let base: std::net::Ipv6Addr = subnet.split('/').next().unwrap().parse().unwrap();
    std::net::Ipv6Addr::from_bits(base.to_bits() + n)
}

#[test]
fn routes_and_the_layer_7_router_follow_the_map() {
    let mut net = form_on(Net::build(3, None, vec![false; 3], true), 3);
    net.run_until(8_000);
    // Every box published its network and asked for a route to each other box.
    for i in 0..3 {
        let plan = net.routers[i].clone().expect("programmed");
        assert_eq!(plan.routes.len(), 2, "box {i}: {plan:?}");
        assert_eq!(plan.transit.0.to_string(), format!("fd00:1a::1:{}", i + 1));
        assert_eq!(
            net.all(i, "appnet-net").len(),
            1,
            "box {i} wrote its network once"
        );
    }
    // web-1 on box 1, web-2 on box 2; the router on box 0 takes them in turn.
    let mut at = Vec::new();
    for (i, name) in [(1, "web-1"), (2, "web-2")] {
        let address = host_in(&mut net, i, 0x100);
        net.command(i, &format!("endpoint-put web {name} {address} 80"));
        assert_eq!(net.last(i, "reply").unwrap()["written"], "yes");
        let to = SocketAddr::new(address.into(), 80);
        net.replicas.insert(to, (name.to_owned(), true));
        at.push(to);
    }
    net.run_until(9_000);
    let bodies: Vec<String> = (0..6)
        .map(|_| {
            let got = net.via_ingress(0, "web.home.arpa:80");
            assert_eq!(got.status, 200);
            assert_eq!(
                got.field("x-bramble-replica"),
                std::str::from_utf8(&got.body).ok().map(str::trim)
            );
            assert_eq!(got.field("connection"), Some("close"));
            String::from_utf8(got.body).unwrap()
        })
        .collect();
    assert_ne!(bodies[0], bodies[1]);
    assert_eq!(bodies[0], bodies[2]);
    assert_eq!(bodies[1], bodies[3]);
    // Through box 1 too: both, in turn.
    let other: BTreeSet<String> = (0..2)
        .map(|_| String::from_utf8(net.via_ingress(1, "web").body).unwrap())
        .collect();
    assert_eq!(other.len(), 2);
    // Unknown apps, hosts that name none, and a name a web site points here (DNS rebinding).
    assert_eq!(net.via_ingress(0, "nope").status, 404);
    assert_eq!(net.via_ingress(0, "not_a_name").status, 400);
    let rebound = net.via_ingress(0, "web.evil.example");
    assert_eq!(rebound.status, 421);
    assert_eq!(rebound.body, b"not a name this box serves\n");
    // web-1 stops answering: a request that meets it is tried on web-2, and web-1 is left out.
    net.replicas.get_mut(&at[0]).unwrap().1 = false;
    for _ in 0..4 {
        let got = net.via_ingress(0, "web");
        assert_eq!(
            (got.status, got.field("x-bramble-replica")),
            (200, Some("web-2"))
        );
    }
    assert_eq!(
        net.all(0, "ingress-retry").len(),
        1,
        "one retry, then web-1 is out"
    );
    assert!(
        net.all(0, "endpoint-live")
            .iter()
            .any(|f| f["replica"] == "web-1" && f["live"] == "no")
    );
    // web-1 answers again, and box 2 is unplugged: once box 0 sees it down its route goes, and
    // every request goes to web-1.
    net.replicas.get_mut(&at[0]).unwrap().1 = true;
    net.stop(2);
    let until = net.now + 20_000;
    net.run_until(until);
    assert_eq!(net.health(0, 2).as_deref(), Some("down"));
    assert_eq!(net.routers[0].as_ref().unwrap().routes.len(), 1);
    assert_eq!(net.all(0, "route-removed").len(), 1);
    for _ in 0..3 {
        let got = net.via_ingress(0, "web");
        assert_eq!(
            (got.status, got.field("x-bramble-replica")),
            (200, Some("web-1"))
        );
    }
    // With no replica live at all: 503.
    net.command(1, "endpoint-delete web web-1");
    net.run_until(net.now + 100);
    assert_eq!(net.via_ingress(0, "web").status, 503);
}

#[test]
fn a_replica_that_answers_503_hands_the_request_on() {
    let mut net = form_on(Net::build(3, None, vec![false; 3], true), 3);
    net.run_until(8_000);
    // busy-1 on box 1 cannot serve now; web-2 on box 2 can.
    for (i, name) in [(1, "busy-1"), (2, "web-2")] {
        let address = host_in(&mut net, i, 0x100);
        net.command(i, &format!("endpoint-put web {name} {address} 80"));
        net.replicas
            .insert(SocketAddr::new(address.into(), 80), (name.to_owned(), true));
    }
    net.run_until(9_000);
    for _ in 0..4 {
        let got = net.via_ingress(0, "web");
        assert_eq!(
            (got.status, got.field("x-bramble-replica")),
            (200, Some("web-2"))
        );
    }
    let retries = net.all(0, "ingress-retry");
    // The turn moves on with every pick, the retry's too: each request meets busy-1 first.
    assert_eq!(retries.len(), 4);
    assert!(retries.iter().all(|r| r["reason"] == "503"));
    assert!(
        !net.all(0, "endpoint-live")
            .iter()
            .any(|f| f["replica"] == "busy-1" && f["live"] == "no"),
        "a 503 does not leave the replica out"
    );
    // With no other replica to try, the 503 is relayed as it is, Retry-After and all.
    net.command(2, "endpoint-delete web web-2");
    net.run_until(net.now + 100);
    let got = net.via_ingress(0, "web");
    assert_eq!((got.status, got.field("retry-after")), (503, Some("2")));
    assert_eq!(got.field("x-bramble-replica"), Some("busy-1"));
}

// ---- Apps: the reconciler, the app host and the router together (decision 0017). ----

/// A Deployment of `name` with `replicas` replicas of `image`, in the node's text form.
fn deployment(name: &str, replicas: u16, image: &str) -> String {
    let json = format!(
        r#"{{"apiVersion": "apps/v1", "kind": "Deployment",
  "metadata": {{"name": "{name}"}},
  "spec": {{"replicas": {replicas},
    "selector": {{"matchLabels": {{"app": "{name}"}}}},
    "template": {{"metadata": {{"labels": {{"app": "{name}"}}}},
      "spec": {{"containers": [{{"name": "main", "image": "{image}",
        "ports": [{{"containerPort": 8080}}]}}]}}}}}}}}"#
    );
    crate::text::value_text(json.as_bytes())
}

/// The apps of the mesh for a browser on the box's own machine (decision 0092): through the
/// loopback's listener by the app's LAN name, wherever its replicas are, each request asked of
/// the access core; and `overview`, what a host that shows the mesh is answered.
#[test]
fn the_machines_browser_opens_the_meshs_apps() {
    let mut net = form_on(Net::build(3, None, vec![false; 3], true), 3);
    assert_eq!(net.ask(0, "overview")["apps"], "none");
    net.run_until(8_000);
    let named = deployment("board", 2, "pages:1").replacen(
        "%22board%22}",
        "%22board%22,%22annotations%22:{%22bramble/lan-name%22:%22noticeboard%22}}",
        1,
    );
    assert!(named.contains("noticeboard"), "{named}");
    for app in [named, deployment("web", 1, "pages:1")] {
        let reply = net.ask(0, &format!("app-apply {app}"));
        assert_eq!(reply.get("applied").map(String::as_str), Some("yes"));
    }
    net.run_until(10_000);
    let on = running(&net, "board");
    let spare = (0..3).find(|i| !on.contains(i)).unwrap();

    // What each box answers: itself first, both apps, the name each opens by, where it runs.
    for i in 0..3 {
        let o = net.ask(i, "overview");
        let boxes: Vec<&str> = o["boxes"].split(',').collect();
        assert_eq!(boxes.len(), 3, "{o:?}");
        assert_eq!(boxes[0], format!("{}/up", net.id(i)));
        assert!(boxes.iter().all(|b| b.ends_with("/up")), "{o:?}");
        let apps: Vec<&str> = o["apps"].split(',').collect();
        let ready: BTreeSet<String> = on.iter().map(|&i| net.id(i)).collect();
        let ready: Vec<String> = ready.into_iter().collect();
        let ready = ready.join("+");
        assert_eq!(
            apps[0],
            format!("board/noticeboard/2/{ready}/{ready}"),
            "by node id"
        );
        assert!(apps[1].starts_with("web/web/1/"), "{o:?}");
    }

    let get = |host: &str, more: &str| format!("GET / HTTP/1.1\r\nHost: {host}\r\n{more}\r\n");
    let at = |net: &mut Net, head: &str| net.at_door(spare, Door::Loopback, head);
    let own = "noticeboard.localhost:47080";
    // By its LAN name and by its own; an app that states none by its own.
    for host in [own, "board.localhost:47080", "web.localhost:47080"] {
        assert_eq!(at(&mut net, &get(host, "")).status, 200, "{host}");
    }
    let line = |net: &Net| {
        let access = |l: &&(u64, String)| l.1.starts_with("access ");
        let last = net.lines[spare].iter().rev().find(access);
        last.map(|(_, l)| l.trim_end().to_owned())
            .unwrap_or_default()
    };
    assert_eq!(
        line(&net).split(" by=").next().unwrap_or(""),
        "access yes point=ingress principal=anyone action=invoke resource=default/service/web"
    );
    // What the browser says of another site's page is refused in the core's words; the LAN's
    // listener asks nothing yet.
    let cross = get(
        own,
        "Sec-Fetch-Site: cross-site\r\nSec-Fetch-Mode: no-cors\r\n",
    );
    let got = at(&mut net, &cross);
    assert_eq!(got.status, 403);
    let words = String::from_utf8(got.body).unwrap();
    assert!(words.contains("not for a page of another site"), "{words}");
    assert!(line(&net).ends_with("code=condition missing=page"));
    assert_eq!(net.at_door(spare, Door::Lan, &cross).status, 200);
    // A field given twice is no word for the app's own page.
    let twice = get(
        own,
        "Sec-Fetch-Site: same-origin\r\nSec-Fetch-Site: none\r\n",
    );
    assert_eq!(at(&mut net, &twice).status, 403);
    // A name a web site points at the machine.
    assert_eq!(at(&mut net, &get("board.evil.example", "")).status, 421);
    assert_eq!(at(&mut net, &get("127.0.0.1:47080", "")).status, 421);

    // A box that runs one is unplugged: the app opens still, and the overview says who is down.
    let victim = *on.iter().next().unwrap();
    net.stop(victim);
    net.run_until(net.now + 20_000);
    assert_eq!(at(&mut net, &get(own, "")).status, 200);
    let o = net.ask(spare, "overview");
    assert!(o["boxes"].contains(&format!("{}/down", net.id(victim))));
    // None is ready there; it is still where they are placed, until it is long down.
    let ready = |app: &str| app.split('/').nth(3).unwrap_or_default().to_owned();
    let on_it = o["apps"]
        .split(',')
        .any(|a| ready(a).contains(&net.id(victim)));
    assert!(!on_it, "{o:?}");
}

/// A box's name for people (decision 0093): stated by the box in its own facts, shown by every
/// other beside its id, kept over a restart with the map, taken back; and nothing told apart by it.
#[test]
fn a_box_states_a_name() {
    let mut net = Net::build(3, None, vec![false; 3], true);
    // Typed to a box in no mesh, as at a join: stated once the box is a member.
    let said = net.ask(1, "name Pixel%2010a");
    assert_eq!(said["name"], "Pixel%2010a");
    let mut net = form_on(net, 3);
    net.run_until(net.now + 2_000);
    let boxes = |net: &mut Net, i: usize| -> BTreeMap<String, String> {
        let o = net.ask(i, "overview");
        let items = o["boxes"].split(',');
        items
            .map(|b| b.split_once('/').unwrap())
            .map(|(node, rest)| (node.to_owned(), rest.to_owned()))
            .collect()
    };
    let (a, b, c) = (net.id(0), net.id(1), net.id(2));
    for i in 0..3 {
        let seen = boxes(&mut net, i);
        assert_eq!(seen[&b], "up/name=Pixel%2010a", "box {i}");
        assert_eq!((seen[&a].as_str(), seen[&c].as_str()), ("up", "up"));
    }
    let named = |net: &Net, i: usize| -> Vec<String> {
        let lines = net.lines[i].iter().map(|(_, l)| l.trim_end());
        let named = lines.filter(|l| l.starts_with("named "));
        named.map(str::to_owned).collect()
    };
    assert_eq!(named(&net, 2), [format!("named node={b} name=Pixel%2010a")]);

    // Another box takes the same name, and one with the list's own marks in it: both are text.
    net.ask(0, "name Pixel%2010a");
    net.ask(2, "name a/b,c/reserve");
    net.run_until(net.now + 2_000);
    let seen = boxes(&mut net, 1);
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[&a], "up/name=Pixel%2010a");
    assert_eq!(seen[&c], "up/name=a%2Fb%2Cc%2Freserve");

    // Started again with no name in its config, the box states the one it had, and says nothing.
    let before = named(&net, 0).len();
    net.stop(1);
    net.start(1);
    net.run_until(net.now + 12_000);
    assert_eq!(net.ask(1, "name")["name"], "Pixel%2010a");
    assert_eq!(boxes(&mut net, 0)[&b], "up/name=Pixel%2010a");
    assert_eq!(named(&net, 0).len(), before);

    // Taken back: no name anywhere, and no name field in the record.
    assert_eq!(net.ask(1, "name \"\"")["name"], "\"\"");
    net.run_until(net.now + 2_000);
    assert_eq!(boxes(&mut net, 0)[&b], "up");
    assert_eq!(
        named(&net, 0).last().unwrap(),
        &format!("named node={b} name=\"\"")
    );
    let facts = net.ask(0, &format!("get @{b}/facts"));
    assert_eq!(facts["value"], "%02%01%05%00%00", "runs images, as before");
}

/// Desired state over HTTP (decision 0052): the owner applies, asks the status and deletes an app
/// through a box's store interface; unsigned, or replayed, it is refused, and so is a Deployment
/// whose name is not the path's.
#[test]
fn the_owner_applies_over_http() {
    let mut net = form_on(Net::build(3, None, vec![false; 3], true), 3);
    net.run_until(8_000);
    let json = crate::text::parse_value(&deployment("web", 2, "pages:1")).unwrap();
    let put = |path: &str| {
        [
            format!(
                "PUT {path} HTTP/1.1\r\nHost: n0\r\nContent-Length: {}\r\n{}\r\n",
                json.len(),
                auth("PUT", path, &json)
            )
            .into_bytes(),
            json.clone(),
        ]
        .concat()
    };
    let signed = |method: &str, path: &str| {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: n0\r\n{}\r\n",
            auth(method, path, b"")
        )
        .into_bytes()
    };
    // Unsigned: refused, and nothing is applied.
    let unsigned = [
        format!(
            "PUT /_apps/web HTTP/1.1\r\nHost: n0\r\nContent-Length: {}\r\n\r\n",
            json.len()
        )
        .into_bytes(),
        json.clone(),
    ]
    .concat();
    let (_, reply) = net.request(0, &unsigned, 100);
    assert_eq!((reply.status, reply.code()), (403, "AccessDenied".into()));
    let (_, reply) = net.request(0, &bare("GET", "/_apps/web"), 100);
    assert_eq!((reply.status, reply.code()), (403, "AccessDenied".into()));
    // The owner's: applied, as `app-apply` would have; the same request again is refused.
    let request = put("/_apps/web");
    let (_, reply) = net.request(0, &request, 1_000);
    let body = String::from_utf8_lossy(&reply.body).into_owned();
    assert_eq!(reply.status, 200, "{body}");
    assert!(
        body.starts_with("reply command=app-apply app=web applied=yes"),
        "{body}"
    );
    let (_, reply) = net.request(0, &request, 100);
    assert_eq!((reply.status, reply.code()), (403, "AccessDenied".into()));
    // The name of the path is the Deployment's.
    let (_, reply) = net.request(0, &put("/_apps/other"), 100);
    assert_eq!(
        reply.status,
        400,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    net.run_until(10_000);
    assert_eq!(running(&net, "web").len(), 2);
    // Its status, through another box (the tests' requests all name `Host: n0`).
    let (_, reply) = net.request(1, &signed("GET", "/_apps/web"), 100);
    let body = String::from_utf8_lossy(&reply.body).into_owned();
    assert_eq!(reply.status, 200, "{body}");
    assert!(body.contains(" replicas=2 "), "{body}");
    // Deleted by the owner; then nothing runs, and a status says it is not found.
    let (_, reply) = net.request(2, &signed("DELETE", "/_apps/web"), 1_000);
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    net.run_until(net.now + 3_000);
    assert!(running(&net, "web").is_empty());
    let (_, reply) = net.request(0, &signed("GET", "/_apps/web"), 100);
    assert_eq!(
        reply.status,
        404,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
}

/// A made app's Deployment as an app writes it (decision 0077): the closed shape, image `granted`.
fn made_deployment(name: &str, replicas: u16) -> Vec<u8> {
    format!(
        r#"{{"apiVersion": "apps/v1", "kind": "Deployment",
  "metadata": {{"name": "{name}", "labels": {{"app": "{name}"}}}},
  "spec": {{"replicas": {replicas}, "selector": {{"matchLabels": {{"app": "{name}"}}}},
    "template": {{"metadata": {{"labels": {{"app": "{name}"}}}},
      "spec": {{"containers": [{{"name": "{name}", "image": "granted",
        "env": [{{"name": "app.bramble-app-script.listen", "value": "[::]:8080"}}],
        "ports": [{{"containerPort": 8080}}]}}]}}}}}}}}"#
    )
    .into_bytes()
}

/// An app applies apps of its own under the box's grant (decision 0077): its replica's key, at
/// its own box's store interface, applies one, is told its status with the mark, is refused a
/// second over the count (`403`, the words in `bramble-refused`, the grant's line), is refused
/// the owner's own app and its own Deployment, and deletes what it made. Without the grant, the
/// same apply is refused as before.
#[test]
fn an_app_applies_an_app_of_its_own_within_its_grant() {
    let grant = "app-grant 1 app=web prefix=web-made- count=1 replicas=2 image=pages:1";
    let mut net = form_on(Net::build(3, None, vec![false; 3], true).granted(grant), 3);
    net.run_until(8_000);
    for (name, image) in [("web", "pages:1"), ("board", "board:1")] {
        let reply = net.ask(0, &format!("app-apply {}", deployment(name, 2, image)));
        assert_eq!(reply.get("applied").map(String::as_str), Some("yes"));
    }
    net.run_until(10_000);
    let b = *running(&net, "web").iter().next().unwrap();
    let own = host_in(&mut net, b, 0x1_0005);
    let name = net.fabric[b]
        .keys()
        .find(|n| n.starts_with("web-"))
        .unwrap()
        .clone();
    let (secret, _) = net.keys[&(b, name.clone())].clone();
    let mut port = 41_000;
    let mut ask = |net: &mut Net, method: &str, path: &str, body: &[u8]| {
        let host = format!("{}:8080", addr(b).ip());
        let s =
            bramble_sigv4::sign_with_key(&name, &secret, method, path, &host, body, 1_000).unwrap();
        let mut head = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\n");
        if method == "PUT" {
            head.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        for (n, v) in s.fields() {
            head.push_str(&format!("{n}: {v}\r\n"));
        }
        let request = [head.into_bytes(), b"\r\n".to_vec(), body.to_vec()].concat();
        port += 1;
        let now = net.now();
        let (c, fx) = net
            .host(b)
            .client_accepted(now, SocketAddr::new(own.into(), port));
        net.clients.entry((b, c)).or_default();
        net.apply(b, fx);
        net.send(b, c, &request);
        net.run_until(net.now + 1_000);
        net.answer(b, c)
    };
    // Applied: the map holds it with the mark and the grant's image, and it runs.
    let reply = ask(
        &mut net,
        "PUT",
        "/_apps/web-made-a",
        &made_deployment("web-made-a", 2),
    );
    let body = String::from_utf8_lossy(&reply.body).into_owned();
    assert_eq!(reply.status, 200, "{body}");
    assert!(body.contains("applied=yes"), "{body}");
    let line = net.last(b, "app-grant").expect("the grant's line");
    assert_eq!(
        (
            line["applied"].as_str(),
            line["name"].as_str(),
            line["made"].as_str()
        ),
        ("yes", "web-made-a", "1/1")
    );
    net.run_until(net.now + 3_000);
    assert_eq!(running(&net, "web-made-a").len(), 2, "{:?}", net.fabric);
    let status = net.ask(0, "app-status web-made-a");
    assert_eq!(
        status.get("made-by").map(String::as_str),
        Some("web"),
        "{status:?}"
    );
    let reply = ask(&mut net, "GET", "/_apps/web-made-a", b"");
    let body = String::from_utf8_lossy(&reply.body).into_owned();
    assert!(
        reply.status == 200 && body.contains("made-by=web"),
        "{body}"
    );
    // Bounds: a second app (the count), the owner's app, its own Deployment, a name outside.
    for (method, path, body, words) in [
        (
            "PUT",
            "/_apps/web-made-b",
            made_deployment("web-made-b", 1),
            "web has made 1 apps, its grant's count",
        ),
        (
            "DELETE",
            "/_apps/board",
            Vec::new(),
            "board is not one web made",
        ),
        (
            "GET",
            "/_apps/board",
            Vec::new(),
            "board is not one web made",
        ),
        (
            "PUT",
            "/_apps/other",
            made_deployment("other", 1),
            "a made app's name starts with web-made-",
        ),
    ] {
        let reply = ask(&mut net, method, path, &body);
        assert_eq!(
            (reply.status, reply.field("bramble-refused")),
            (403, Some(words)),
            "{method} {path}: {}",
            String::from_utf8_lossy(&reply.body)
        );
        let line = net.last(b, "app-grant").unwrap();
        assert_eq!(
            line.get("refused").map(String::as_str),
            Some("yes"),
            "{line:?}"
        );
    }
    let reply = ask(&mut net, "DELETE", "/_apps/web", b"");
    assert_eq!(
        reply.field("bramble-refused"),
        Some("web is not one web made")
    );
    assert_eq!(running(&net, "board").len(), 2);
    // Deleted by its maker: nothing of it runs.
    let reply = ask(&mut net, "DELETE", "/_apps/web-made-a", b"");
    assert_eq!(
        reply.status,
        200,
        "{}",
        String::from_utf8_lossy(&reply.body)
    );
    net.run_until(net.now + 3_000);
    assert!(running(&net, "web-made-a").is_empty());
}

/// The workbench deploys (decision 0104): from its port, with no key, it brings an image and applies
/// an app of its own, lists its apps and is told why one does not run. The owner's app under the same
/// prefix, every bucket and an image that is not named by its hash are refused.
#[test]
fn the_workbench_deploys_apps_of_its_own() {
    let mut net = Net::build(1, None, vec![false], true);
    net.bench = true;
    let grant = "app-grant 1 service=workbench prefix=lab- count=20 replicas=16 image=any";
    let mut net = form_on(net.granted(grant), 1);
    net.run_until(8_000);
    let reply = net.ask(
        0,
        &format!("app-apply {}", deployment("lab-mine", 1, "pages:1")),
    );
    assert_eq!(reply.get("applied").map(String::as_str), Some("yes"));
    let ask = |net: &mut Net, method: &str, path: &str, body: &[u8]| {
        let length = body.len();
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: box:8080\r\nContent-Length: {length}\r\n\r\n"
        );
        let now = net.now();
        let from = SocketAddr::from(([169, 254, 1, 6], 41_000));
        let (c, fx) = net.host(0).client_accepted(now, from);
        net.clients.entry((0, c)).or_default();
        net.apply(0, fx);
        net.send(0, c, &[head.as_bytes(), body].concat());
        net.run_until(net.now + 1_000);
        let got = net.answer(0, c);
        let said = String::from_utf8_lossy(&got.body).replace("\\x20", " ");
        (got.status, said)
    };
    let text = |name: &str, image: &str| {
        let d = String::from_utf8(made_deployment(name, 1)).unwrap();
        let env = r#""env": [{"name": "app.bramble-app-script.listen", "value": "[::]:8080"}],"#;
        assert!(d.contains(env));
        d.replace(env, "").replace("granted", image).into_bytes()
    };

    let image = b"a component";
    let hash = bramble_store::ObjectHash::of(image).to_string();
    let reference = format!("sha256:{hash}");
    let (status, said) = ask(&mut net, "PUT", &format!("/_images/{hash}"), image);
    assert_eq!(status, 200, "{said}");
    let (status, said) = ask(&mut net, "PUT", "/_apps/lab-a", &text("lab-a", &reference));
    assert!(status == 200 && said.contains("applied=yes"), "{said}");
    net.run_until(net.now + 3_000);
    assert_eq!(running(&net, "lab-a").len(), 1);
    let (_, said) = ask(&mut net, "GET", "/_apps/lab-a", b"");
    assert!(said.contains("made-by=workbench"), "{said}");
    assert!(said.contains(&format!("image={reference}")), "{said}");
    let (status, said) = ask(&mut net, "GET", "/_apps", b"");
    let list: Vec<&str> = said.lines().collect();
    assert_eq!(status, 200, "{said}");
    assert_eq!(
        list,
        [
            "apps boxes=1 prefix=lab- made=1/20 page-port=8023",
            &format!("app name=lab-a ready=1 image={reference}"),
        ]
    );

    // Its file (decision 0109), the bytes that were brought.
    let (status, said) = ask(&mut net, "GET", "/_apps/lab-a/image", b"");
    assert_eq!((status, said.as_str()), (200, "a component"));
    let (status, said) = ask(&mut net, "GET", "/_apps/lab-none/image", b"");
    assert!(status == 404 && said.contains("no such app"), "{said}");

    // What its own app keeps it may read, one object and the list, and nothing else of it (decision 0104's
    // addendum). The owner's app under the prefix keeps its own to itself.
    for (path, bytes) in [
        ("/lab-a/said/1", &b"all well"[..]),
        ("/lab-mine/x", b"mine"),
    ] {
        let (_, reply) = net.request(0, &put_request(path, bytes, ""), 1_000);
        assert_eq!(reply.status, 200, "{path}: {reply:?}");
    }
    let (status, said) = ask(&mut net, "GET", "/lab-a/said/1", b"");
    assert_eq!((status, said.as_str()), (200, "all well"));
    let list = "/lab-a?list-type=2&prefix=said/";
    let (status, said) = ask(&mut net, "GET", list, b"");
    assert!(
        status == 200 && said.contains("<Key>said/1</Key>"),
        "{said}"
    );

    // One whose image nobody brought: it does not run, and why is said.
    let absent = format!("sha256:{}", "ab".repeat(32));
    let (status, said) = ask(&mut net, "PUT", "/_apps/lab-b", &text("lab-b", &absent));
    assert_eq!(status, 200, "{said}");
    net.run_until(net.now + 30_000);
    let (_, said) = ask(&mut net, "GET", "/_apps/lab-b", b"");
    assert!(said.contains("why=image-absent"), "{said}");
    assert!(said.contains("cannot-run=yes"), "{said}");

    let its_image = format!("/_images/{hash}");
    for (method, path, body, words) in [
        (
            "GET",
            "/_apps/lab-mine/image",
            Vec::new(),
            "lab-mine is not one workbench made",
        ),
        // A file is asked for by its app, not by its hash.
        ("GET", &its_image, Vec::new(), "by its grant alone"),
        (
            "PUT",
            "/_apps/lab-mine",
            text("lab-mine", &reference),
            "lab-mine is not one workbench made",
        ),
        (
            "DELETE",
            "/_apps/lab-mine",
            Vec::new(),
            "lab-mine is not one workbench made",
        ),
        (
            "PUT",
            "/_apps/web",
            text("web", &reference),
            "a made app's name starts with lab-",
        ),
        (
            "PUT",
            "/_apps/lab-c",
            text("lab-c", "pages:1"),
            "an image by its hash",
        ),
        ("PUT", "/photos/a", image.to_vec(), "by its grant alone"),
        ("GET", "/photos/a", Vec::new(), "by its grant alone"),
        ("GET", "/lab-mine/x", Vec::new(), "by its grant alone"),
        (
            "GET",
            "/lab-mine?list-type=2",
            Vec::new(),
            "by its grant alone",
        ),
        (
            "PUT",
            "/lab-a/said/1",
            b"other".to_vec(),
            "by its grant alone",
        ),
        ("DELETE", "/lab-a/said/1", Vec::new(), "by its grant alone"),
        (
            "GET",
            "/apps/lab-a.pointer",
            Vec::new(),
            "by its grant alone",
        ),
        (
            "GET",
            "/_images?list-type=2",
            Vec::new(),
            "by its grant alone",
        ),
        ("DELETE", &its_image, Vec::new(), "by its grant alone"),
    ] {
        let (status, said) = ask(&mut net, method, path, &body);
        assert!(
            status == 403 && said.contains(words),
            "{method} {path}: {status} {said}"
        );
    }
    let (status, _) = ask(&mut net, "DELETE", "/_apps/lab-a", b"");
    assert_eq!(status, 200);
    net.run_until(net.now + 3_000);
    assert!(running(&net, "lab-a").is_empty());
    // It keeps what it kept, but it is no app of the workbench's any more.
    let (status, said) = ask(&mut net, "GET", "/lab-a/said/1", b"");
    assert!(
        status == 403 && said.contains("by its grant alone"),
        "{said}"
    );
    assert_eq!(running(&net, "lab-mine").len(), 1);
}

/// The boxes that run a replica of `app` in the fake fabric.
fn running(net: &Net, app: &str) -> BTreeSet<usize> {
    (0..net.fabric.len())
        .filter(|&i| {
            net.fabric[i]
                .keys()
                .any(|n| n.starts_with(&format!("{app}-")))
        })
        .collect()
}

#[test]
fn an_applied_app_runs_on_its_boxes_is_routed_to_and_heals() {
    let mut net = form_on(Net::build(3, None, vec![false; 3], true), 3);
    net.run_until(8_000);
    // A document of several lines arrives on one, in the node's text form.
    let reply = net.ask(0, &format!("app-apply {}", deployment("web", 2, "pages:1")));
    assert_eq!(reply["command"], "app-apply");
    assert_eq!(
        reply.get("applied").map(String::as_str),
        Some("yes"),
        "{reply:?}"
    );
    net.run_until(10_000);
    let on = running(&net, "web");
    assert_eq!(on.len(), 2, "two boxes run it: {:?}", net.fabric);
    for &i in &on {
        let ready = net.last(i, "replica-ready").expect("ready");
        assert_eq!(ready["app"], "web");
        assert!(net.last(i, "app-publish").is_some());
    }
    let status = net.ask(0, "app-status web");
    assert_eq!(status["ready"].split(',').count(), 2, "{status:?}");
    // Through the box that runs none, and through the others: both replicas, in turn.
    let spare = (0..3).find(|i| !on.contains(i)).unwrap();
    let names: BTreeSet<String> = (0..4)
        .map(|_| {
            let got = net.via_ingress(spare, "web");
            assert_eq!(got.status, 200);
            assert_eq!(got.field("x-bramble-replica"), Some("managed"));
            String::from_utf8(got.body).unwrap()
        })
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    // A replica stops by itself: the fabric no longer lists it. Its box sees it at its next
    // poll, withdraws its endpoint and starts another after the backoff; meanwhile the router
    // sends every request to the other.
    let victim = *on.iter().next().unwrap();
    let (name, (at, _)) = net.fabric[victim].pop_first().unwrap();
    net.replicas.remove(&at);
    net.run_until(net.now + 1_100);
    let failed = net.last(victim, "replica-failed").expect("failed");
    assert_eq!(failed["replica"], name);
    for _ in 0..3 {
        assert_eq!(net.via_ingress(spare, "web").status, 200);
    }
    net.run_until(net.now + 3_000);
    assert_eq!(running(&net, "web"), on, "started again on the same box");
    assert!(net.all(victim, "app-failed").len() == 1);
    // A store client on another box's segment is refused; one on this box's is served what its
    // replica's key allows (decision 0052): the app's own bucket, to read and write; nothing
    // unsigned, no other bucket, no desired state, no key of another box's replica.
    let (b, b2) = {
        let mut it = on.iter().copied();
        (it.next().unwrap(), it.next().unwrap())
    };
    let other = host_in(&mut net, (b + 1) % 3, 0x1_0005);
    let own = host_in(&mut net, b, 0x1_0005);
    let (refused, fx) = {
        let now = net.now();
        net.host(b)
            .client_accepted(now, SocketAddr::new(other.into(), 40_000))
    };
    net.clients.entry((b, refused)).or_default();
    net.apply(b, fx);
    assert_eq!(net.answer(b, refused).status, 403);
    // The key of the replica of `web` that box `i` runs now.
    let key = |net: &Net, i: usize| {
        let name = net.fabric[i]
            .keys()
            .find(|n| n.starts_with("web-"))
            .unwrap()
            .clone();
        let (secret, _) = net.keys[&(i, name.clone())].clone();
        (name, secret)
    };
    let (id, secret) = key(&net, b);
    let signed = |method: &str, path: &str, body: &[u8], (id, secret): &(String, String)| {
        let host = format!("{}:8080", addr(b).ip());
        let s = bramble_sigv4::sign_with_key(id, secret, method, path, &host, body, 1_000).unwrap();
        let mut head = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\n");
        if method == "PUT" {
            head.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        for (n, v) in s.fields() {
            head.push_str(&format!("{n}: {v}\r\n"));
        }
        [head.into_bytes(), b"\r\n".to_vec(), body.to_vec()].concat()
    };
    let ask = |net: &mut Net, request: &[u8], port: u16| {
        let now = net.now();
        let (c, fx) = net
            .host(b)
            .client_accepted(now, SocketAddr::new(own.into(), port));
        net.clients.entry((b, c)).or_default();
        net.apply(b, fx);
        net.send(b, c, request);
        net.run_until(net.now + 100);
        let reply = net.answer(b, c);
        (reply.status, reply.code())
    };
    let mine = (id.clone(), secret.clone());
    let deployment = r#"{"apiVersion":"apps/v1","kind":"Deployment","metadata":{"name":"web"}}"#;
    for (request, port, expected) in [
        (bare("GET", "/web/nothing"), 40_001, (403, "AccessDenied")),
        (
            signed("GET", "/web/nothing", b"", &mine),
            40_002,
            (404, "NoSuchKey"),
        ),
        (signed("PUT", "/web/a", b"abc", &mine), 40_003, (200, "")),
        (
            signed("GET", "/other/a", b"", &mine),
            40_004,
            (403, "AccessDenied"),
        ),
        (
            signed("PUT", "/other/a", b"abc", &mine),
            40_005,
            (403, "AccessDenied"),
        ),
        (
            signed("PUT", "/_apps/web", deployment.as_bytes(), &mine),
            40_006,
            (403, "AccessDenied"),
        ),
        (
            signed("GET", "/web/nothing", b"", &key(&net, b2)),
            40_007,
            (403, "InvalidAccessKeyId"),
        ),
    ] {
        let got = ask(&mut net, &request, port);
        assert_eq!(
            (got.0, got.1.as_str()),
            expected,
            "{}",
            String::from_utf8_lossy(&request[..40])
        );
    }
    // Deleted from the box that runs none: nothing runs, nothing is routed, the client is told.
    let reply = net.ask(spare, "app-delete web");
    assert_eq!(
        reply.get("deleted").map(String::as_str),
        Some("yes"),
        "{reply:?}"
    );
    net.run_until(net.now + 2_000);
    assert!(running(&net, "web").is_empty());
    assert_eq!(net.via_ingress(spare, "web").status, 404);
    assert_eq!(
        net.ask(0, "app-status web")
            .get("found")
            .map(String::as_str),
        Some("no")
    );
}

#[test]
fn an_image_that_does_not_resolve_fails_and_is_tried_again() {
    let mut net = form_on(Net::build(3, None, vec![false; 3], true), 3);
    net.run_until(8_000);
    net.command(0, &format!("app-apply {}", deployment("bad", 1, "broken")));
    net.run_until(20_000);
    let on: Vec<usize> = (0..3)
        .filter(|&i| !net.all(i, "app-failed").is_empty())
        .collect();
    assert_eq!(on.len(), 1, "one box is placed");
    let failed = net.all(on[0], "replica-failed");
    assert!(failed.len() >= 3, "{failed:?}");
    assert!(failed[0]["reason"].contains("no image"));
    assert!(net.last(on[0], "app-cannot-run").is_some());
    // A command the consumer cannot read is answered, not run.
    let reply = net.ask(0, "app-apply {");
    assert!(reply.contains_key("refused"), "{reply:?}");
    let reply = net.ask(0, "app-status");
    assert!(reply["refused"].contains("usage"), "{reply:?}");
}

#[test]
fn an_environment_that_sets_a_hosts_fact_is_refused() {
    let mut net = form_on(Net::build(3, None, vec![false; 3], true), 3);
    net.run_until(8_000);
    let json = r#"{"apiVersion": "apps/v1", "kind": "Deployment", "metadata": {"name": "liar"},
  "spec": {"selector": {"matchLabels": {"app": "liar"}},
    "template": {"metadata": {"labels": {"app": "liar"}},
      "spec": {"containers": [{"name": "main", "image": "pages:1",
        "env": [{"name": "app.bramble.store", "value": "[fd00::9]:8080"}],
        "ports": [{"containerPort": 8080}]}]}}}}"#;
    let text = crate::text::value_text(json.as_bytes());
    net.command(0, &format!("app-apply {text}"));
    net.run_until(12_000);
    let failed: Vec<_> = (0..3).flat_map(|i| net.all(i, "replica-failed")).collect();
    assert!(!failed.is_empty());
    assert!(
        failed[0]["reason"].contains("app.bramble.store"),
        "{failed:?}"
    );
    assert!(running(&net, "liar").is_empty());
}

/// A box that states a site label tells its replicas (`app.bramble.site`, checked where every
/// start is carried out); one that states none tells nothing.
#[test]
fn replicas_are_told_their_boxs_site() {
    let sites = vec![
        bramble_facts::Site::new("home"),
        None,
        bramble_facts::Site::new("cabin"),
    ];
    let mut net = form_on(Net::build_at(3, None, vec![false; 3], true, sites), 3);
    net.run_until(8_000);
    let reply = net.ask(0, &format!("app-apply {}", deployment("web", 3, "pages:1")));
    assert_eq!(reply.get("applied").map(String::as_str), Some("yes"));
    net.run_until(10_000);
    assert_eq!(running(&net, "web").len(), 3, "every box runs one");
}

/// The record ids of a reply's field, written as `membership` writes them.
fn record_ids(list: &str) -> Vec<bramble_access::hook::RecordId> {
    list.split(',')
        .filter(|s| !s.is_empty())
        .map(|hex| {
            let bytes: Vec<u8> = (0..32)
                .map(|k| u8::from_str_radix(&hex[2 * k..2 * k + 2], 16).unwrap())
                .collect();
            bramble_access::hook::RecordId::from_bytes(bytes.try_into().unwrap())
        })
        .collect()
}

/// A record made on a box takes one path (decision 0081): inserted into its core, kept under
/// `access/r/`, gossiped. Box 0, which answered every join, takes box 3 back; box 1, which
/// admitted no one, is refused in the core's words; box 2 leaves for good; the owner's tool takes
/// box 1 back off the box, typed as records. Every box left counts the same members and holds
/// the same records, the boxes taken back are told so, and box 0 started again from its store
/// holds them all.
#[test]
fn records_made_on_a_box_are_kept_and_gossiped() {
    let mut net = form(4);
    net.run_until(8_000);
    assert_one_mesh(&net, &[0, 1, 2, 3]);
    let records = |net: &Net, i: usize| net.last(i, "digest").unwrap()["records"].clone();
    // The seed, the owner's grant of box 0, and box 0's grant of each other box.
    assert_eq!(records(&net, 0), "5");
    let ids: Vec<String> = (0..4).map(|i| net.id(i)).collect();
    let member = |net: &Net, i: usize, of: usize| {
        let id = &ids[of];
        let added = net
            .all(i, "member-added")
            .iter()
            .filter(|f| &f["node"] == id)
            .count();
        let removed = net
            .all(i, "member-removed")
            .iter()
            .filter(|f| &f["node"] == id)
            .count();
        added > removed
    };
    let one = net.ask(0, &format!("membership {}", ids[3]));
    assert_eq!(record_ids(&one["records"]).len(), 1, "{one:?}");

    // Box 0's grant is the owner's, which only the owner takes back: box 1's taking back of it
    // is refused by its core, in the core's line and word, and nothing is kept or sent.
    let refused = net.ask(1, &format!("remove {}", ids[0]));
    assert!(refused.contains_key("refused"), "{refused:?}");
    assert!(
        net.lines[1].iter().any(|(_, l)| l.starts_with("access ")),
        "box 1 wrote no line of the core's"
    );
    net.run_until(10_000);
    for i in 0..4 {
        assert!(member(&net, i, 0), "box {i} no longer counts box 0");
        assert_eq!(records(&net, i), "5", "box {i}");
    }
    // The member that answered box 3's join made its grant, and its taking back ends it on
    // every box. Which box that was is the run's: each box is asked in turn, a refusal keeping
    // nothing, until one ends it.
    let (by, taken) = (0..3)
        .map(|i| (i, net.ask(i, &format!("remove {}", ids[3]))))
        .find(|(_, r)| r.get("member").map(String::as_str) == Some("no"))
        .expect("a box ends box 3's grant");
    assert!(taken.contains_key("record"), "{taken:?}");
    net.run_until(12_000);
    // Box 3 is told which record ended its key, and whose.
    let told = net.last(3, "removed").expect("box 3 is told");
    assert_eq!(
        (told["record"].as_str(), told["by"].as_str()),
        (taken["record"].as_str(), ids[by].as_str()),
        "{told:?}"
    );
    for i in 0..3 {
        assert!(!member(&net, i, 3), "box {i} still counts box 3");
        assert_eq!(records(&net, i), "6", "box {i}");
    }
    // Started again from its store, box 3 says so again, and stays out.
    let before = net.all(3, "removed").len();
    net.stop(3);
    net.start(3);
    net.run_until(13_000);
    let again = net.all(3, "removed");
    assert_eq!(
        again.len(),
        before + 1,
        "box 3 says it was removed at its start"
    );
    assert_eq!(again.last().unwrap()["record"], taken["record"]);
    for i in 0..3 {
        assert!(!member(&net, i, 3), "box {i} counts box 3 again");
    }

    // Box 2 leaves for good: a taking back of its own key.
    let left = net.ask(2, "leave for-good");
    assert_eq!(left["member"], "no", "{left:?}");
    net.run_until(16_000);
    let told = net.last(2, "removed").expect("box 2 is told");
    assert_eq!(
        (told["record"].as_str(), told["by"].as_str()),
        (left["record"].as_str(), ids[2].as_str()),
        "{told:?}"
    );
    for i in 0..2 {
        assert!(!member(&net, i, 2), "box {i} still counts box 2");
        assert_eq!(records(&net, i), "7", "box {i}");
    }

    // The owner's tool takes box 1 back off the box: it asks box 0 what binds box 1 and the
    // heads, signs, and types the records.
    let asked = net.ask(0, &format!("membership {}", ids[1]));
    let owner = bramble_keys::OwnerSecret::from_bytes(&OWNER);
    let (mesh, _) = seed_of(&owner);
    let back = bramble_access::hook::Issuer::owner(mesh, &OwnerSign(&owner))
        .taking_back(&record_ids(&asked["records"]), &record_ids(&asked["heads"]));
    let text = bramble_access::hook::Records::new(mesh, vec![back.clone()])
        .unwrap()
        .text();
    let typed = net.ask(0, &format!("records {text}"));
    assert_eq!(
        (typed["taken"].as_str(), typed["refused"].as_str()),
        ("1", "0"),
        "{typed:?}"
    );
    // The same again is held already: nothing new.
    let again = net.ask(0, &format!("records {text}"));
    assert_eq!(again["held"], "1", "{again:?}");
    net.run_until(20_000);
    let told = net.last(1, "removed").expect("box 1 is told");
    assert_eq!(told["by"], "owner", "{told:?}");
    assert_eq!(
        record_ids(&told["record"]),
        [bramble_access::hook::record_id(mesh, &back).unwrap()]
    );
    assert!(!member(&net, 0, 1));
    assert_eq!(records(&net, 0), "8");
    assert_eq!(records(&net, 1), "8");

    // An admission to another owner's mesh: box 0 is a member of this one, so its machine refuses
    // it, and the core made for that mesh goes with its records: nothing of them is kept.
    let stranger = bramble_keys::OwnerSecret::from_bytes(&[0x0f; 32]);
    let other = net.ask(0, &format!("enter {}", admission(&stranger, &ids[0])));
    assert_eq!(
        other.get("refused").map(String::as_str),
        Some("a member of another mesh"),
        "{other:?}"
    );

    // Box 0 again from its store: every record is on its disk, one key each, and its core holds
    // them all once more.
    let digest = net.last(0, "digest").unwrap()["value"].clone();
    let host = net.hosts[0].as_ref().unwrap();
    let kept = host
        .store
        .0
        .keys()
        .filter(|k| k.starts_with(b"access/r/"))
        .count();
    assert_eq!(kept, 8);
    net.stop(0);
    net.run_until(21_000);
    net.start(0);
    net.run_until(22_000);
    assert_eq!(net.last(0, "booted").unwrap()["stored"], "yes");
    assert_eq!(net.last(0, "digest").unwrap()["value"], digest);
    assert_eq!(records(&net, 0), "8");
    assert!(
        !net.lines[0]
            .iter()
            .any(|(_, l)| l.starts_with("access restore")),
        "box 0 restored every record"
    );
}

/// Two boxes, each given its admission by the owner's tool from one owner secret (decision
/// 0064): the tool asks each box its id (`id`), makes the admission off the box, and types it.
/// Both are of the secret's mesh, and are one mesh. A box typed the secret itself refuses it,
/// however it is typed, and no line any box printed holds any eight characters of it.
#[test]
fn boxes_admitted_from_one_owner_secret_are_one_mesh_and_never_see_it() {
    let mut net = Net::new(2);
    net.run_until(500);
    let secret = bramble_keys::OwnerSecret::from_bytes(&[0x42; 32]);
    let text = bramble_owner::encode(&secret);
    let mesh: String = (seed_of(&secret).0.as_bytes().iter())
        .map(|b| format!("{b:02x}"))
        .collect();
    for i in 0..2 {
        let id = net.ask(i, "id");
        assert_eq!(id["node"], net.id(i), "{id:?}");
        assert_eq!(id["mesh"], "none", "{id:?}");
        let admission = admission(&secret, &id["node"]);
        net.command(i, &format!("enter {admission}"));
        let replies = net.all(i, "reply");
        let entered = replies.iter().find(|r| r["command"] == "enter");
        assert_eq!(
            entered.and_then(|r| r.get("mesh")),
            Some(&mesh),
            "{replies:?}"
        );
        assert_eq!(net.ask(i, "id")["mesh"], mesh);
    }
    net.run_until(5_000);
    assert_one_mesh(&net, &[0, 1]);

    for line in [
        format!("enter {text}"),
        text.clone(),
        format!("put note {text}"),
        format!("  {text}  "),
        format!("enter BRAMBLE-OWNER-SECRET-LOCKED:{}", &text[21..]),
    ] {
        net.command(0, &line);
        let error = net.last(0, "command-error").unwrap();
        assert!(
            error["reason"].contains("never typed to a box"),
            "{error:?}"
        );
    }
    let body = &text[bramble_owner::PREFIX.len()..];
    for i in 0..2 {
        for (_, line) in &net.lines[i] {
            for run in body.as_bytes().windows(8) {
                let run = std::str::from_utf8(run).unwrap();
                assert!(!line.contains(run), "box {i} printed the secret: {line}");
            }
        }
    }
}

// ---- Images by reference: read from the store, checked, handed to the fabric (decision 0070). ----

/// A unit of these tests' image sizes.
const P: usize = 64 << 10;
/// A chunk of the store: an image larger than it is read in parts.
const MIB: usize = 1 << 20;

/// An image of `size` bytes that starts with `head`, deterministic.
fn image_bytes(head: &[u8], size: usize) -> Vec<u8> {
    let mut bytes = head.to_vec();
    bytes.extend((0..size - head.len()).map(|n| (n * 7 % 251) as u8));
    bytes
}

/// The path of `name`'s one object, `/_images/<hex>` (decision 0072).
fn image_path(name: &bramble_apps::ImageRef) -> String {
    format!("/{}", String::from_utf8(name.key()).unwrap())
}

/// The owner puts `bytes`, the image `name`, through box `i`'s store interface: one `PUT`.
fn put_image(net: &mut Net, i: usize, name: &bramble_apps::ImageRef, bytes: &[u8]) {
    let path = image_path(name);
    let (_, reply) = net.request(i, &put_request(&path, bytes, ""), 5_000);
    assert_eq!(reply.status, 200, "{path}: {reply:?}");
}

/// An app by reference: every box that runs it reads the image from the store once, checks it
/// and hands it over; two boxes serve it; when the app goes, the fabric is told to let go.
#[test]
fn an_app_by_reference_runs_from_the_store() {
    let mut net = form_on(Net::build(3, None, vec![false; 3], true), 3);
    net.run_until(8_000);
    // More than two chunks: read as its head and then its parts.
    let bytes = image_bytes(b"\0asm", 5 * MIB / 2);
    let name = bramble_apps::ImageRef::of(&bytes);
    put_image(&mut net, 0, &name, &bytes);
    net.run_until(net.now + 2_000);
    let reply = net.ask(
        0,
        &format!("app-apply {}", deployment("web", 2, name.as_str())),
    );
    assert_eq!(
        reply.get("applied").map(String::as_str),
        Some("yes"),
        "{reply:?}"
    );
    net.run_until(net.now + 5_000);
    let on = running(&net, "web");
    assert_eq!(on.len(), 2, "two boxes run it: {:?}", net.fabric);
    for &i in &on {
        let fetch = net.all(i, "image-fetch");
        assert_eq!(fetch.len(), 1, "read once: {fetch:?}");
        assert_eq!(fetch[0]["image"], name.as_str());
        assert_eq!(fetch[0]["size"], bytes.len().to_string());
        let supplied = net.last(i, "image-supplied").expect("supplied");
        assert_eq!(supplied["size"], bytes.len().to_string());
        assert!(net.images[i].contains(name.as_str()));
        assert!(net.last(i, "replica-ready").is_some());
    }
    let spare = (0..3).find(|i| !on.contains(i)).unwrap();
    assert!(
        net.all(spare, "image-fetch").is_empty(),
        "a box not asked reads nothing"
    );
    assert_eq!(net.via_ingress(spare, "web").status, 200);
    // The app goes: its boxes stop its replicas and let go of the image.
    net.command(0, "app-delete web");
    net.run_until(net.now + 3_000);
    assert!(running(&net, "web").is_empty());
    for i in 0..3 {
        assert!(
            net.images[i].is_empty(),
            "box {i} keeps {:?}",
            net.images[i]
        );
    }
}

/// What a box says when the image is not there or not taken by the host: each the replica's
/// failure, and after three the app cannot run. (One larger than the node can hold:
/// `apphost`'s own test, and the images scenario under a memory limit.)
#[test]
fn an_image_that_is_absent_or_refused_fails_its_replicas() {
    let mut net = form_on(Net::build(3, None, vec![false; 3], true), 3);
    net.run_until(8_000);
    let failures = |net: &Net, app: &str| -> Vec<String> {
        (0..3)
            .flat_map(|i| net.all(i, "replica-failed"))
            .filter(|f| f["app"] == app)
            .map(|f| f["reason"].clone())
            .collect()
    };
    // Absent: nothing under its name.
    let absent = bramble_apps::ImageRef::of(b"never put");
    net.command(
        0,
        &format!("app-apply {}", deployment("absent", 1, absent.as_str())),
    );
    // Refused: the host does not admit what it imports.
    let ext = image_bytes(b"ext:", 6 * P / 5);
    let refused = bramble_apps::ImageRef::of(&ext);
    put_image(&mut net, 1, &refused, &ext);
    net.run_until(net.now + 2_000);
    net.command(
        0,
        &format!("app-apply {}", deployment("refused", 1, refused.as_str())),
    );
    net.run_until(net.now + 15_000);
    for (app, reason) in [("absent", "image-absent"), ("refused", "image-refused")] {
        let reasons = failures(&net, app);
        assert!(reasons.len() >= 3, "{app}: {reasons:?}");
        assert!(reasons.iter().all(|r| r == reason), "{app}: {reasons:?}");
        assert!(running(&net, app).is_empty(), "{app} runs");
        let cannot = (0..3).any(|i| net.all(i, "app-cannot-run").iter().any(|l| l["app"] == app));
        assert!(cannot, "{app}: no app-cannot-run");
    }
    let why = (0..3)
        .flat_map(|i| net.all(i, "replica-failed"))
        .find(|f| f["app"] == "refused")
        .unwrap();
    assert!(why["why"].contains("wasi:keyvalue/store"), "{why:?}");

    for i in 0..3 {
        assert!(
            net.images[i].is_empty(),
            "box {i} keeps {:?}",
            net.images[i]
        );
    }
}

/// A box whose fabric may not supply states no runs images fact and is never asked to run an
/// app by reference (it still runs apps by catalog name); with no member able, the app is
/// placed nowhere and every box says so.
#[test]
fn an_app_by_reference_is_placed_only_where_images_run() {
    let mut net = Net::build(3, None, vec![false; 3], true);
    net.supply[2] = false;
    net.stop(2);
    net.start(2);
    let mut net = form_on(net, 3);
    net.run_until(8_000);
    let bytes = image_bytes(b"\0asm", 2 * P);
    let name = bramble_apps::ImageRef::of(&bytes);
    put_image(&mut net, 2, &name, &bytes);
    net.run_until(net.now + 2_000);
    net.command(
        0,
        &format!("app-apply {}", deployment("web", 3, name.as_str())),
    );
    net.command(0, &format!("app-apply {}", deployment("cat", 3, "pages:1")));
    net.run_until(net.now + 5_000);
    assert_eq!(running(&net, "web"), BTreeSet::from([0, 1]));
    assert_eq!(running(&net, "cat"), BTreeSet::from([0, 1, 2]));
    assert!(net.all(2, "image-fetch").is_empty());
    assert!(
        (0..3).all(|i| net.all(i, "app-cannot-run").is_empty()),
        "two of three can run it"
    );
    // A box that is down still states the fact: the app waits for it, and none says it cannot.
    net.stop(0);
    net.run_until(net.now + 40_000);
    assert_eq!(running(&net, "web"), BTreeSet::from([1]));
    assert!(net.all(2, "app-cannot-run").is_empty());

    // A mesh in which no member may supply: nothing is placed, and every box says so, once.
    let mut net = Net::build(2, None, vec![false; 2], true);
    net.supply = vec![false; 2];
    for i in 0..2 {
        net.stop(i);
        net.start(i);
    }
    let mut net = form_on(net, 2);
    net.run_until(8_000);
    put_image(&mut net, 0, &name, &bytes);
    net.command(
        0,
        &format!("app-apply {}", deployment("web", 1, name.as_str())),
    );
    net.run_until(net.now + 10_000);
    assert!(running(&net, "web").is_empty());
    for i in 0..2 {
        let said = net.all(i, "app-cannot-run");
        assert_eq!(said.len(), 1, "said once: {said:?}");
        assert_eq!(said[0]["reason"], "no-member-runs-images");
        assert!(net.all(i, "image-fetch").is_empty());
    }
}

/// Under `_images/` a node takes only an image under its name, however the put comes (decision
/// 0072, part B): through the store interface whole and in parts, by the owner's `object-put` and
/// by `object-put-start`; a key under `_images/` that is not an image's is refused too. Nothing is
/// named after any of them, and the image put under its own name is taken.
#[test]
fn an_image_is_never_wrong_whichever_way_it_comes() {
    let mut net = form(3);
    net.run_until(8_000);
    let bytes = image_bytes(b"\0asm", 3 * P / 2);
    let large = image_bytes(b"\0asm", MIB + 5);
    let other = bramble_apps::ImageRef::of(b"another image");
    let path = image_path(&other);
    let key = &path[1..];
    for (what, request) in [
        ("whole", put_request(&path, &bytes, "")),
        ("in parts", put_request(&path, &large, "")),
        (
            "not an image's key",
            put_request("/_images/abc", &bytes, ""),
        ),
    ] {
        let (_, reply) = net.request(0, &request, 3_000);
        assert_eq!(reply.status, 400, "{what}: {reply:?}");
        assert_eq!(reply.code(), "XAmzContentSHA256Mismatch", "{what}");
    }
    // A console line is at most 64 KiB: a few bytes of the image.
    let put = net.ask(
        1,
        &format!(
            "object-put {key} {}",
            crate::text::value_text(&bytes[..4096])
        ),
    );
    assert!(put["refused"].starts_with("not the bytes"), "{put:?}");
    let start = net.ask(
        2,
        &format!(
            "object-put-start {key} {} {}",
            bytes.len(),
            ObjectHash::of(&bytes)
        ),
    );
    assert!(start["refused"].starts_with("not the bytes"), "{start:?}");
    let start = net.ask(2, &format!("object-put-start _images/x 3 {}", other.hex()));
    assert!(
        start["refused"].starts_with("not an image's key"),
        "{start:?}"
    );
    net.run_until(net.now + 1_000);
    for i in 0..3 {
        let (_, reply) = net.request(i, &bare("HEAD", &path), 2_000);
        assert_eq!(reply.status, 404, "box {i}");
    }
    // Under its own name, in pieces from the owner's console: taken.
    let name = bramble_apps::ImageRef::of(&large);
    let key = String::from_utf8(name.key()).unwrap();
    net.command(
        0,
        &format!("object-put-start {key} {} {}", large.len(), name.hex()),
    );
    for piece in large.chunks(16 << 10) {
        net.command(
            0,
            &format!("object-put-more {}", crate::text::value_text(piece)),
        );
    }
    net.run_until(net.now + 100);
    let stored = net.last(0, "stored").unwrap();
    assert_eq!(stored["key"], key, "{stored:?}");
    assert_eq!(stored["hash"], name.hex(), "{stored:?}");
    net.run_until(net.now + 2_000);
    let (_, reply) = net.request(1, &bare("GET", &image_path(&name)), 3_000);
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body, large);
}

/// The owner's put in pieces (decision 0072, part B): one at a time on a node; one that gets no
/// bytes for 30 s is given up, leaving nothing named and nothing held, and the next start is
/// taken and answered once its bytes all came.
#[test]
fn the_owners_put_in_pieces_is_given_up_after_30_s_of_silence() {
    let mut net = form(3);
    net.run_until(8_000);
    let bytes = made(b"site/big", 1, 2 * MIB as u32 + 7);
    let hash = ObjectHash::of(&bytes);
    let held = |net: &mut Net| net.ask(0, "objects")["held"].clone();
    let before = held(&mut net);
    let start = format!("object-put-start site/big {} {hash}", bytes.len());
    net.command(0, &start);
    let piece = 16 << 10;
    // More than a chunk, so that the box keeps a chunk before the silence.
    for p in bytes[..MIB + piece].chunks(piece) {
        net.command(
            0,
            &format!("object-put-more {}", crate::text::value_text(p)),
        );
    }
    net.run_until(net.now + 100);
    assert_ne!(held(&mut net), before, "a chunk kept before the silence");
    let again = net.ask(0, &start);
    assert_eq!(
        again["refused"], "a put in pieces is under way",
        "{again:?}"
    );
    net.run_until(net.now + crate::objects::OWNER_PUT_SILENCE + 1_000);
    let given_up = net.last(0, "reply").unwrap();
    assert_eq!(given_up["command"], "object-put", "{given_up:?}");
    assert_eq!(given_up["refused"], "no bytes for 30 s: given up");
    let late = net.ask(0, "object-put-more abc");
    assert_eq!(late["refused"], "no put in pieces is under way", "{late:?}");
    let (_, reply) = net.request(1, &bare("HEAD", "/site/big"), 2_000);
    assert_eq!(reply.status, 404);
    assert_eq!(held(&mut net), before, "its chunks dropped");
    // The next start is taken.
    net.command(0, &start);
    for p in bytes.chunks(piece) {
        net.command(
            0,
            &format!("object-put-more {}", crate::text::value_text(p)),
        );
    }
    net.run_until(net.now + 100);
    let stored = net.last(0, "stored").unwrap();
    assert_eq!(stored["hash"], hash.to_string(), "{stored:?}");
    assert_eq!(stored["size"], bytes.len().to_string());
    net.run_until(net.now + 2_000);
    let (_, reply) = net.request(2, &bare("GET", "/site/big"), 3_000);
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body, bytes);
}

/// An object of more than a chunk over HTTP (decision 0072): its body is handed to the store as
/// it arrives and its answer streamed a part at a time; every box reads it whole, its length
/// and hash as stated; the owner's `object-get` counts its parts; a put whose body does not
/// match its hash is refused at its end, and leaves nothing named.
#[test]
fn an_object_of_several_chunks_goes_through_http_in_pieces() {
    let mut net = form(3);
    net.run_until(8_000);
    let bytes = made(b"film/a", 1, 3 * 1_048_576 + 5);
    let hash = ObjectHash::of(&bytes);
    let request = put_request("/film/a", &bytes, "x-bramble-wait: safe\r\n");
    let (_, reply) = net.request(0, &request, 3_000);
    assert_eq!(reply.status, 200, "{reply:?}");
    assert_eq!(reply.field("x-bramble-ack"), Some("safe"));
    assert_eq!(
        net.last(0, "stored").unwrap()["size"],
        bytes.len().to_string()
    );
    for i in 0..3 {
        let (_, reply) = net.request(i, &bare("GET", "/film/a"), 3_000);
        assert_eq!(reply.status, 200, "box {i}");
        assert_eq!(
            reply.field("content-length"),
            Some(bytes.len().to_string().as_str())
        );
        assert!(reply.body == bytes, "box {i}: {} bytes", reply.body.len());
    }
    net.command(2, "object-get film/a");
    let line = got(&net, 2, "film/a");
    assert_eq!(line["hash"], hash.to_string());
    assert_eq!(line["size"], bytes.len().to_string());
    // The same length, other bytes: signed for what it sends, which is not what it names.
    let mut wrong = put_request("/film/b", &bytes, "");
    let at = wrong.len() - 1;
    wrong[at] ^= 1;
    let (_, reply) = net.request(1, &wrong, 3_000);
    assert_eq!(
        (reply.status, reply.code()),
        (400, "XAmzContentSHA256Mismatch".to_owned())
    );
    let (_, reply) = net.request(0, &bare("GET", "/film/b"), 1_000);
    assert_eq!(reply.status, 404);
}

/// `object-make` of more than a chunk streams the bytes it makes (decision 0072): stored and
/// read back by another box with the hash `made` gives.
#[test]
fn object_make_of_several_chunks_is_stored_whole() {
    let mut net = form(2);
    net.run_until(8_000);
    let size = 2 * 1_048_576 + 77;
    net.command(0, &format!("object-make big {size} 3"));
    net.run_until(11_000);
    let hash = ObjectHash::of(&made(b"big", 3, size));
    assert_eq!(net.last(0, "stored").unwrap()["hash"], hash.to_string());
    net.command(1, "object-get big");
    net.run_until(13_000);
    let line = got(&net, 1, "big");
    assert_eq!(line["hash"], hash.to_string());
    assert_eq!(line["size"], size.to_string());
}

/// A grant set as the old release stored it (`docs/protocol.md`, "The old release's stored
/// blob"): its seed, then admissions on the seed in ascending order of id. Version 2's crate went
/// with slice 5; its signatures are zeros here, since the crossing's reader checks none.
struct OldSet {
    mesh: [u8; 32],
    grants: Vec<Vec<u8>>,
}

impl OldSet {
    /// A grant of `kind` (1 a claimed seed, 4 a rooted seed, 5 an owner's admission) and its id.
    fn grant(
        kind: u8,
        mesh: Option<&[u8; 32]>,
        issuer: &[u8; 32],
        tail: &[u8],
    ) -> ([u8; 32], Vec<u8>) {
        use sha2::{Digest as _, Sha256};
        let mut body = vec![1, kind];
        if let Some(mesh) = mesh {
            body.extend_from_slice(mesh);
        }
        body.extend_from_slice(issuer);
        match mesh {
            Some(seed) => {
                body.extend_from_slice(&1u16.to_be_bytes());
                body.extend_from_slice(seed);
            }
            None => body.extend_from_slice(&0u16.to_be_bytes()),
        }
        body.extend_from_slice(tail);
        let id: [u8; 32] = Sha256::new()
            .chain_update(b"bramble-membership grant id\0")
            .chain_update(&body)
            .finalize()
            .into();
        body.extend_from_slice(&[0; 64]);
        (id, body)
    }

    /// A mesh the owner rooted with `nonce` and admitted `nodes` to.
    fn rooted(
        owner: &bramble_keys::OwnerKey,
        nonce: [u8; 32],
        nodes: &[bramble_keys::NodeId],
    ) -> OldSet {
        let (mesh, seed) = Self::grant(4, None, owner.as_bytes(), &nonce);
        let mut adds: Vec<_> = nodes
            .iter()
            .map(|n| Self::grant(5, Some(&mesh), owner.as_bytes(), n.as_bytes()))
            .collect();
        adds.sort();
        let mut grants = vec![seed];
        grants.extend(adds.into_iter().map(|(_, g)| g));
        OldSet { mesh, grants }
    }

    /// A mesh `node` claimed with `nonce`.
    fn claimed(node: &bramble_keys::NodeId, nonce: [u8; 32]) -> OldSet {
        let (mesh, seed) = Self::grant(1, None, node.as_bytes(), &nonce);
        OldSet {
            mesh,
            grants: vec![seed],
        }
    }
}

/// A version 2 stored blob (`gossip/stored`, version 1 of its bytes): the node key, its
/// incarnation, and the grant set.
fn version_2_blob(key: &bramble_keys::SecretKey, incarnation: u64, set: &OldSet) -> Vec<u8> {
    let mut grants = vec![1];
    grants.extend_from_slice(&u32::try_from(set.grants.len()).unwrap().to_be_bytes());
    for g in &set.grants {
        grants.extend_from_slice(&u32::try_from(g.len()).unwrap().to_be_bytes());
        grants.extend_from_slice(g);
    }
    let mut out = vec![1];
    out.extend_from_slice(&key.to_bytes());
    out.extend_from_slice(&incarnation.to_be_bytes());
    out.push(1);
    out.extend_from_slice(&u32::try_from(grants.len()).unwrap().to_be_bytes());
    out.extend_from_slice(&grants);
    out.push(0);
    out
}

/// The crossing (decision 0081, section 4): four boxes whose state holds only version 2's
/// membership of one rooted mesh start, keep their keys and await the owner's seed; the owner's
/// records typed at one box (the seed and grants for three, the fourth left out) reach the others,
/// which say `crossed`; the fourth says it was left out, and at its next start awaits and says
/// so again once in step, and crosses when its owner enters it. Every prefix of a following box's
/// writes is one it crosses from. The old blob stays as it was, and a crossed box says nothing
/// of the crossing at its next start.
#[test]
fn boxes_of_version_2_cross_by_the_owners_records_at_one_box() {
    use bramble_keys::{OwnerSecret, SecretKey};
    let owner = OwnerSecret::from_bytes(&OWNER);
    let keys: Vec<SecretKey> = (0..4u8)
        .map(|i| SecretKey::from_bytes(&[0x40 + i; 32]))
        .collect();
    let nonce = bramble_owner::mesh_nonce(&owner.owner_key());
    let nodes: Vec<_> = keys.iter().map(SecretKey::node_id).collect();
    let set = OldSet::rooted(&owner.owner_key(), nonce, &nodes);
    let old = hex(&set.mesh);
    let new = hex(bramble_owner::mesh(&owner).as_bytes());
    let blobs: Vec<Vec<u8>> = keys.iter().map(|k| version_2_blob(k, 5, &set)).collect();

    let mut net = Net::new(4);
    for (i, blob) in blobs.iter().enumerate() {
        net.stop(i);
        let mut store = Memory::default();
        store.0.insert(b"gossip/stored".to_vec(), blob.clone());
        net.stores[i] = store;
        net.lines[i].clear();
    }
    for i in 0..4 {
        net.start(i);
    }
    // A crossing box's first write is `gossip/held`, alone.
    let journal = &net.hosts[1].as_ref().unwrap().journal;
    let first = journal
        .iter()
        .position(|l| l.starts_with("write "))
        .unwrap();
    assert_eq!(journal[first], "write gossip/held", "{journal:#?}");
    assert!(!journal[first + 1].starts_with("write "), "{journal:#?}");
    net.run_until(3_000);
    for (i, k) in keys.iter().enumerate() {
        assert_eq!(net.id(i), k.node_id().to_string(), "box {i} keeps its key");
        let waits = net.last(i, "crossing-awaiting").expect("awaiting");
        assert_eq!(
            (
                waits["mesh"].as_str(),
                waits["from"].as_str(),
                waits["members"].as_str()
            ),
            (new.as_str(), old.as_str(), "4"),
            "box {i}"
        );
        assert!(net.last(i, "crossed").is_none());
    }
    let asked = net.ask(0, "old-members");
    assert_eq!(asked["owner"], hex(owner.owner_key().as_bytes()));
    assert_eq!(
        (asked["from"].as_str(), asked["mesh"].as_str()),
        (old.as_str(), new.as_str())
    );
    let mut members: Vec<String> = keys.iter().map(|k| k.node_id().to_string()).collect();
    members.sort();
    assert_eq!(asked["members"], members.join(","));

    // The owner's crossing, typed at box 0: the seed and grants for boxes 0 to 2.
    let (mesh, seed) = bramble_owner::seed(&owner);
    let parent = bramble_access::hook::record_id(mesh, &seed).unwrap();
    let signer = OwnerSign(&owner);
    let issuer = bramble_access::hook::Issuer::owner(mesh, &signer);
    let mut records = vec![seed];
    for k in &keys[..3] {
        records.push(issuer.membership(*k.node_id().as_bytes(), None, &[parent]));
    }
    let text = bramble_access::hook::Records::new(mesh, records)
        .unwrap()
        .text();
    net.command(0, &format!("records {text}"));
    let reply = net
        .all(0, "reply")
        .into_iter()
        .find(|r| r["command"] == "records")
        .unwrap();
    assert_eq!(
        (reply["taken"].as_str(), reply["refused"].as_str()),
        ("4", "0")
    );
    net.run_until(15_000);
    for i in 0..3 {
        let crossed = net
            .last(i, "crossed")
            .unwrap_or_else(|| panic!("box {i} crossed"));
        assert_eq!(
            (crossed["mesh"].as_str(), crossed["from"].as_str()),
            (new.as_str(), old.as_str())
        );
        assert!(net.last(i, "crossing-left-out").is_none(), "box {i}");
    }
    let left = net
        .last(3, "crossing-left-out")
        .expect("box 3 was left out");
    assert_eq!(left["mesh"], new);
    assert!(net.last(3, "crossed").is_none());

    // At the next start: a crossed box says nothing of it; the box left out says so again.
    net.stop(1);
    net.stop(3);
    assert_eq!(
        net.stores[1].0.get(b"gossip/stored".as_slice()),
        Some(&blobs[1])
    );
    net.lines[1].clear();
    net.lines[3].clear();
    net.start(1);
    net.start(3);
    net.run_until(20_000);
    assert!(net.last(1, "crossing-awaiting").is_none() && net.last(1, "crossed").is_none());
    assert_eq!(net.id(1), keys[1].node_id().to_string());
    // The box left out awaits at its start (what it holds may be a part), and says it was left
    // out once it is in step with a member.
    assert!(net.last(3, "crossing-awaiting").is_some());
    assert!(net.last(3, "crossing-left-out").is_some());

    // Entered by its owner, the box left out crosses.
    let admission = bramble_owner::admission_text(&owner, *keys[3].node_id().as_bytes()).unwrap();
    net.command(3, &format!("enter {admission}"));
    net.run_until(25_000);
    assert_eq!(net.last(3, "crossed").unwrap()["mesh"], new);
    assert_one_mesh(&net, &[0, 1, 2, 3]);

    // Every prefix of a following box's writes at its crossing is one it crosses from (the
    // module docs of `gossip`): none (the old blob alone), `gossip/held` alone, and
    // `gossip/held` with any one of the records it was given.
    net.stop(2);
    let full = net.stores[2].clone();
    let gossip_only = |extra: Option<&Vec<u8>>| {
        let mut store = full.clone();
        store
            .0
            .retain(|k, _| k.starts_with(b"gossip/") || Some(k) == extra);
        store
    };
    let mut prefixes = vec![("none", {
        let mut store = Memory::default();
        store.0.insert(b"gossip/stored".to_vec(), blobs[2].clone());
        store
    })];
    prefixes.push(("held", gossip_only(None)));
    for k in full.0.keys().filter(|k| k.starts_with(b"access/r/")) {
        prefixes.push(("held and one record", gossip_only(Some(k))));
    }
    assert_eq!(prefixes.len(), 2 + 5, "the seed and four grants");
    for (what, store) in prefixes {
        net.stores[2] = store;
        net.lines[2].clear();
        net.start(2);
        let until = net.now + 5_000;
        net.run_until(until);
        assert!(net.last(2, "crossing-awaiting").is_some(), "{what}");
        assert_eq!(net.last(2, "crossed").expect(what)["mesh"], new, "{what}");
        assert!(net.last(2, "crossing-left-out").is_none(), "{what}");
        assert_eq!(net.id(2), keys[2].node_id().to_string(), "{what}");
        net.stop(2);
    }
}

/// A box of a claimed mesh does not cross by itself and says so; `old-members` refuses it, and
/// a box of no mesh in version 2 says nothing and keeps its key.
#[test]
fn a_claimed_mesh_does_not_cross_by_itself() {
    use bramble_keys::SecretKey;
    let a = SecretKey::from_bytes(&[0x51; 32]);
    let b = SecretKey::from_bytes(&[0x52; 32]);
    let claimed = OldSet::claimed(&a.node_id(), [3; 32]);
    let mut net = Net::new(2);
    for i in 0..2 {
        net.stop(i);
        net.lines[i].clear();
    }
    let mut store = Memory::default();
    store
        .0
        .insert(b"gossip/stored".to_vec(), version_2_blob(&a, 1, &claimed));
    net.stores[0] = store;
    let mut blob = version_2_blob(&b, 1, &claimed);
    // No grant set: a box of no mesh.
    blob.truncate(1 + 32 + 8);
    blob.extend_from_slice(&[0, 0]);
    let mut store = Memory::default();
    store.0.insert(b"gossip/stored".to_vec(), blob);
    net.stores[1] = store;
    net.start(0);
    net.start(1);
    net.run_until(2_000);
    let said = net.last(0, "crossing-claimed").expect("claimed");
    assert_eq!(said["from"], hex(&claimed.mesh));
    let reply = net.ask(0, "old-members");
    assert_eq!(reply["refused"], "claimed");
    assert_eq!(net.id(1), b.node_id().to_string());
    assert!(net.all(1, "crossing-claimed").is_empty());
    assert!(net.all(1, "crossing-awaiting").is_empty());
    assert_eq!(net.ask(1, "old-members")["refused"], "no-old-membership");
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
