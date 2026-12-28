//! Tunnels to boxes at other places (decisions 0019 and 0025), as the app network's consumer
//! keeps them: which tunnels this box wants on its router, what the router said of them, and
//! which way traffic to each member at another site goes.
//!
//! - A box told its **outer address** (config `outer`) is reachable from other places: it keeps
//!   the **entry tunnel**, [`ENTRY`], waiting on its router, with the id
//!   [`bramble_appnet::entry_tunnel_id`] of its own node id and no peer. A newcomer's first
//!   check brings it up.
//! - A box given a **contact** (config `contact`: a reachable box's node id and outer address)
//!   adds the tunnel [`CONTACT`], with the id of that box's entry tunnel and its outer address
//!   as the one place to look. If no answer comes for the router's rounds (`failed`), it is
//!   removed and added again [`RETRY_MS`] later. Once the box's pair tunnel to its contact is
//!   up, the contact tunnel is removed: the entry tunnel is free for the next newcomer.
//! - **Pair tunnels** (decision 0025). A member with an outer address or a contact keeps one
//!   tunnel per other member at another place, named [`pair_name`], with the id
//!   [`bramble_appnet::pair_tunnel_id`] of the two node ids, and the other's outer endpoints
//!   from its reach record as the places to look. Both ends check each other at once, which
//!   punches through their routers where their address translation lets it. A member is at
//!   another place if its reach record shares no address with this box's; one that publishes
//!   none gets a tunnel only from a reachable box, which waits for it to check in. A pair
//!   tunnel that fails is added again after [`RETRY_MS`], doubling up to [`RETRY_MAX_MS`] while
//!   it never came up. It checks its peer once up when for [`PAIR_LIVENESS`]`.0` ms nothing crossed it
//!   one way or the other, and is down after `.1` ms of silence. Through it pass only TCP to a system address at a member's link
//!   port, and answers.
//! - **Paths.** Each member at another place is reached over the pair tunnel while it is up
//!   (`direct`); otherwise, from a box that is not reachable, over the pair tunnel to a **relay**,
//!   the reachable member (one whose reach record has a given endpoint) of lowest node id whose
//!   pair tunnel is up (`relay`); otherwise not at all (`none`). **A reachable box never relays**
//!   (decision 0062): with several reachable boxes, two of them with no tunnel to a newcomer would each
//!   choose the other, and its packets would go back and forth between them. Where a reachable box has
//!   no path, its entry tunnel's route for the whole system prefix carries the packets, to the
//!   newcomer that came in by it. Every change of a member's path is a `path` line; the routes
//!   go to the router with the next program.
//! - **Every place may have a reachable box** (decision 0062): a box with both an outer address and a
//!   contact joins through its contact and, once a member, keeps its own entry tunnel beside its
//!   pair tunnels, for the newcomers that come in by it.
//!
//! Tunnels are added once the router has been programmed (it must exist). What happens to them
//! comes from the router's events, through `bramble:node/fabric`'s `tunnel-events`, which waits
//! without polling; if the router lost events before they were read, the node asks for its
//! `tunnels` list once. Each change is printed as a `tunnel` line.
//!
//! Sans-IO: requests out, events in, time from the caller.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::net::{Ipv6Addr, SocketAddr, SocketAddrV6};

use bramble_appnet::{Outer, Reach};
use bramble_gossip::Time;
use bramble_keys::NodeId;

use crate::config::Contact;
use crate::consumer::Request;
use crate::lines::event_line;

/// The name of the entry tunnel on a reachable box's router.
pub const ENTRY: &str = "entry";

/// The name of a newcomer's tunnel to its contact's entry tunnel.
pub const CONTACT: &str = "contact";

/// How long a contact tunnel that failed waits before it is added again, in ms; and a pair
/// tunnel that failed, at first.
pub const RETRY_MS: u64 = 5_000;

/// The longest wait before a pair tunnel that never came up is added again, in ms.
pub const RETRY_MAX_MS: u64 = 60_000;

/// A pair tunnel's liveness, in ms: a check to its peer once up when for this long nothing came from
/// it or went to it (decision 0110), and down after this long without hearing it.
pub const PAIR_LIVENESS: (u32, u32) = (500, 1_500);

/// A tunnel as the node asks the fabric for it: keyless.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TunnelSpec {
    /// Its name on the router.
    pub name: String,
    /// Its id, the same at both ends.
    pub id: u32,
    /// This end's address inside the tunnel, and its length.
    pub local: (Ipv6Addr, u8),
    /// Where the other end may be; none for one that waits to be found.
    pub peers: Vec<SocketAddr>,
    /// What the router sends over it for as long as it is there: prefixes and their lengths.
    pub routes: Vec<(Ipv6Addr, u8)>,
    /// If any, packets that arrive through it pass only as one of these.
    pub inbound: Vec<Allow>,
    /// Its checks once up and the silence that takes it down, in ms; the router's own if none.
    pub liveness: Option<(u32, u32)>,
}

/// What a tunnel lets in: a prefix is an address and its length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Allow {
    /// TCP to a prefix, at a port.
    TcpTo((Ipv6Addr, u8), u16),
    /// Any packet to a prefix.
    AnyTo((Ipv6Addr, u8)),
}

/// What the node asks the fabric to do with a tunnel.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TunnelOp {
    /// Add this tunnel to the box's router, or change its inbound rules.
    Add(TunnelSpec),
    /// Remove the tunnel of this name.
    Remove(String),
    /// Give the tunnel of this name one more place to look for its other end.
    Peer(String, SocketAddr),
}

/// What happened to a tunnel, as the router said.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TunnelChange {
    /// It was added.
    Added,
    /// It was removed.
    Removed,
    /// It came up with this peer.
    Up(SocketAddr),
    /// Its peer moved to this endpoint.
    Roamed(SocketAddr),
    /// Its peer went silent.
    Down,
    /// No place it was given answered.
    Failed,
    /// Its outer endpoint as the other end saw it.
    Reflexive(SocketAddr),
    /// One more place its other end may be.
    Candidate(SocketAddr),
}

/// One thing that happened to a tunnel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TunnelEvent {
    /// The tunnel's name.
    pub tunnel: String,
    /// What happened.
    pub change: TunnelChange,
}

/// What one wait for the router's tunnel events found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TunnelPage {
    /// The events, oldest first.
    pub events: Vec<TunnelEvent>,
    /// Events the router lost before they were read: not 0 means some may be missing.
    pub missed: u64,
}

/// A tunnel's state, as the router lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TunnelPhase {
    /// It waits to be found.
    Idle,
    /// It is checking where its other end may be.
    Probing,
    /// It is up.
    Up,
    /// No place it was given answered.
    Failed,
}

/// One tunnel of the box's router as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TunnelState {
    /// Its name.
    pub name: String,
    /// Its state.
    pub phase: TunnelPhase,
    /// Its peer, once it has one.
    pub peer: Option<SocketAddr>,
}

/// The name of this box's pair tunnel to `peer`: `p-` and the first 15 bytes of its node id in
/// hex, 32 characters, the longest name the router takes.
pub fn pair_name(peer: &NodeId) -> String {
    let mut name = String::from("p-");
    for b in peer.as_bytes().iter().take(15) {
        let _ = write!(name, "{b:02x}");
    }
    name
}

/// This end's address inside the tunnel `index` of box `node`. **Provisional** (decision 0019,
/// "Open: the node's address"): `fd`, the first 14 bytes of the node id, and the index, a /128.
fn transit(node: &NodeId, index: u8) -> (Ipv6Addr, u8) {
    let mut a = [0u8; 16];
    a[0] = 0xfd;
    for (to, from) in a.iter_mut().skip(1).zip(node.as_bytes().iter().take(14)) {
        *to = *from;
    }
    a[15] = index;
    (Ipv6Addr::from(a), 128)
}

/// This end's address inside its pair tunnel to `peer`: `fd`, 7 bytes of its own node id and 8
/// of the peer's, a /128: distinct for each of the box's tunnels.
fn pair_transit(node: &NodeId, peer: &NodeId) -> (Ipv6Addr, u8) {
    let mut a = [0u8; 16];
    a[0] = 0xfd;
    let ids = node
        .as_bytes()
        .iter()
        .take(7)
        .chain(peer.as_bytes().iter().take(8));
    for (to, from) in a.iter_mut().skip(1).zip(ids) {
        *to = *from;
    }
    (Ipv6Addr::from(a), 128)
}

/// A member at another place, as the shared map says: its node's system address and link port,
/// and its reach record if it published one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Remote {
    pub(crate) system: SocketAddrV6,
    pub(crate) reach: Option<Reach>,
}

/// Which way traffic to a member at another place goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Path {
    /// Over the pair tunnel to it.
    Direct,
    /// Over the pair tunnel to this relay.
    Relay(NodeId),
    /// No way.
    None,
}

/// A pair tunnel this box added.
#[derive(Clone, Debug)]
struct Pair {
    /// As it was added.
    spec: TunnelSpec,
    /// Every place given to it since: in its spec, or by `Peer`.
    given: BTreeSet<SocketAddr>,
    /// When it is added again after failing, in ms.
    retry: Option<u64>,
    /// The wait after its next failure, in ms.
    backoff: u64,
    /// It has been up since it was first added.
    was_up: bool,
}

/// The tunnels a box keeps, and what its router said of them.
pub(crate) struct Tunnels {
    id: NodeId,
    system: Option<SocketAddrV6>,
    outer: Option<SocketAddr>,
    contact: Option<Contact>,
    /// The contact tunnel was removed for good: the pair tunnel to the contact is up.
    contact_done: bool,
    /// The router has been programmed: tunnels can be added.
    router: bool,
    /// The box was a member when the router was last programmed.
    member: bool,
    /// The tunnels asked for and not removed since.
    added: BTreeSet<String>,
    /// Each tunnel's state, as the router last said.
    seen: BTreeMap<String, (TunnelPhase, Option<SocketAddr>)>,
    /// When the contact tunnel is added again, in ms.
    retry: Option<u64>,
    /// This box's outer endpoint as another box's router last saw it.
    reflexive: Option<SocketAddr>,
    /// The other members at other places, as the map last said.
    remotes: BTreeMap<NodeId, Remote>,
    /// The pair tunnels added, by peer.
    pairs: BTreeMap<NodeId, Pair>,
    /// Each member's path, as last printed.
    paths: BTreeMap<NodeId, Path>,
    /// The mesh's app network, once known: pair tunnels let any packet to it in.
    apps: Option<(Ipv6Addr, u8)>,
}

impl Tunnels {
    pub(crate) fn new(
        id: NodeId,
        system: Option<SocketAddrV6>,
        outer: Option<SocketAddr>,
        contact: Option<Contact>,
    ) -> Self {
        Tunnels {
            id,
            system,
            outer,
            contact,
            contact_done: false,
            router: false,
            member: false,
            added: BTreeSet::new(),
            seen: BTreeMap::new(),
            retry: None,
            reflexive: None,
            remotes: BTreeMap::new(),
            pairs: BTreeMap::new(),
            paths: BTreeMap::new(),
            apps: None,
        }
    }

    /// The mesh's app network (its prefix and length), once the node knows its mesh: pair
    /// tunnels let app traffic in to it (decision 0026), changed in place on the next
    /// [`members`](Self::members).
    pub(crate) fn set_apps(&mut self, apps: Option<(Ipv6Addr, u8)>) {
        self.apps = apps;
    }

    /// The members at other places as the map says now, taken without acting on them (the
    /// router's plan reads places from them first; [`members`](Self::members) acts).
    pub(crate) fn know(&mut self, others: BTreeMap<NodeId, Remote>) {
        self.remotes = others;
    }

    /// Whether `node` is at this box's place, so reached on its LAN: always for a box not
    /// between sites; for one between sites, when both have published reach records that share
    /// an address. A member whose place is not known yet is not at it.
    pub(crate) fn same_place(&self, node: &NodeId) -> bool {
        if !self.between_sites() {
            return true;
        }
        let theirs = self.remotes.get(node).and_then(|r| r.reach.as_ref());
        matches!((self.reach(), theirs), (Some(m), Some(r)) if m.same_place(r))
    }

    /// Whether this box wants a router before it is a member: a newcomer, which needs its
    /// tunnel to join. A reachable box opens its entry tunnel once it is a member, on the router
    /// it has then (with its segment), which is not made again later.
    pub(crate) fn wants_router(&self) -> bool {
        self.contact.is_some()
    }

    /// Whether this box is at a place of its own, reached across tunnels: it has a system
    /// address and an outer address or a contact.
    fn between_sites(&self) -> bool {
        self.system.is_some() && (self.outer.is_some() || self.contact.is_some())
    }

    /// Where this box can be reached from other places, for its reach record: its outer
    /// address, given; its outer endpoint as another box saw it, if it differs. `None` for a box
    /// not between sites, or one that knows neither yet.
    pub(crate) fn reach(&self) -> Option<Reach> {
        if !self.between_sites() {
            return None;
        }
        let mut outer = Vec::new();
        if let Some(given) = self.outer {
            outer.push((Outer::Given, given));
        }
        if let Some(seen) = self.reflexive
            && Some(seen) != self.outer
        {
            outer.push((Outer::Reflexive, seen));
        }
        Reach::new(&outer)
    }

    /// The entry and contact tunnels this box wants: the entry tunnel once it is a `member` with
    /// an outer and a system address; the contact tunnel if it has a contact it still needs.
    fn wanted(&self, member: bool) -> Vec<TunnelSpec> {
        let mut out = Vec::new();
        if let (true, Some(_), Some(system)) = (member, self.outer, self.system) {
            let prefix = bramble_appnet::system_prefix();
            out.push(TunnelSpec {
                name: ENTRY.to_owned(),
                id: bramble_appnet::entry_tunnel_id(&self.id),
                local: transit(&self.id, 1),
                peers: Vec::new(),
                // Every system address not routed more narrowly: newcomers, which this box
                // does not know yet, are answered through the entry tunnel.
                routes: vec![(prefix.address(), prefix.len())],
                // Through it, only the node's link port.
                inbound: vec![Allow::TcpTo((*system.ip(), 128), system.port())],
                liveness: None,
            });
        }
        if let Some(c) = self.contact
            && !self.contact_done
        {
            out.push(TunnelSpec {
                name: CONTACT.to_owned(),
                id: bramble_appnet::entry_tunnel_id(&c.node),
                local: transit(&self.id, 2),
                peers: vec![c.outer],
                routes: vec![(*c.system.ip(), 128)],
                inbound: Vec::new(),
                liveness: None,
            });
        }
        out
    }

    /// A contact given at run time, by the owner's `contact` line (decision 0059): from now on
    /// the box keeps the contact tunnel as a box configured with that `contact` does from its
    /// boot, and adds it now if its router is programmed. The same contact again changes
    /// nothing. Refused for a box with no system address, and while another contact is still
    /// being tried.
    pub(crate) fn set_contact(&mut self, contact: Contact) -> Result<Vec<Request>, &'static str> {
        if self.system.is_none() {
            return Err("this box has no system address");
        }
        if !self.contact_done && self.contact.is_some_and(|c| c != contact) {
            return Err("another contact is being tried");
        }
        if self.contact == Some(contact) && !self.contact_done {
            return Ok(Vec::new());
        }
        self.contact = Some(contact);
        self.contact_done = false;
        self.retry = None;
        let mut out = Vec::new();
        if self.router {
            for spec in self.wanted(self.member) {
                if self.added.insert(spec.name.clone()) {
                    out.push(add_line(&spec));
                    out.push(Request::Tunnel(TunnelOp::Add(spec)));
                }
            }
        }
        Ok(out)
    }

    /// The router was programmed (the box a `member` or not): adds what is wanted and not
    /// added yet.
    pub(crate) fn router_programmed(&mut self, member: bool) -> Vec<Request> {
        self.router = true;
        self.member = member;
        let mut out = Vec::new();
        for spec in self.wanted(member) {
            if self.added.insert(spec.name.clone()) {
                out.push(add_line(&spec));
                out.push(Request::Tunnel(TunnelOp::Add(spec)));
            }
        }
        out
    }

    /// The members at other places as the map says now (every other member with a system
    /// address, by node id), and whether this box is a member: adds, changes and removes pair
    /// tunnels to match, and prints the paths that changed.
    pub(crate) fn members(
        &mut self,
        member: bool,
        others: BTreeMap<NodeId, Remote>,
    ) -> Vec<Request> {
        self.remotes = others;
        let mut out = Vec::new();
        // A contact at this box's own place (it joined through its own home router): its LAN
        // reaches it, and the entry tunnel is left to the next newcomer (decision 0026).
        if let Some(c) = self.contact
            && !self.contact_done
            && member
            && self.same_place(&c.node)
        {
            self.contact_done = true;
            self.retry = None;
            if self.added.contains(CONTACT) {
                out.extend(self.remove(CONTACT));
            }
        }
        let wanted: BTreeMap<NodeId, TunnelSpec> = if member && self.router {
            self.pair_specs()
        } else {
            BTreeMap::new()
        };
        // Gone: the member left, or is at this box's place now.
        let gone: Vec<NodeId> = self
            .pairs
            .keys()
            .filter(|p| !wanted.contains_key(p))
            .copied()
            .collect();
        for peer in gone {
            if let Some(pair) = self.pairs.remove(&peer) {
                out.extend(self.remove(&pair.spec.name));
            }
        }
        for (peer, spec) in wanted {
            match self.pairs.get_mut(&peer) {
                None => {
                    self.added.insert(spec.name.clone());
                    out.push(add_line(&spec));
                    out.push(Request::Tunnel(TunnelOp::Add(spec.clone())));
                    self.pairs.insert(
                        peer,
                        Pair {
                            given: spec.peers.iter().copied().collect(),
                            spec,
                            retry: None,
                            backoff: RETRY_MS,
                            was_up: false,
                        },
                    );
                }
                Some(pair) => {
                    // New places to look, as the peer's reach record changed.
                    for endpoint in &spec.peers {
                        if pair.given.insert(*endpoint) {
                            out.push(Request::Tunnel(TunnelOp::Peer(
                                spec.name.clone(),
                                *endpoint,
                            )));
                        }
                    }
                    // A member with a link port not seen before: the rules change in place.
                    if pair.spec.inbound != spec.inbound {
                        pair.spec.inbound = spec.inbound.clone();
                        out.push(Request::Tunnel(TunnelOp::Add(pair.spec.clone())));
                    }
                }
            }
        }
        out.extend(self.paths_changed());
        out
    }

    /// The pair tunnels this box wants now, by peer.
    fn pair_specs(&self) -> BTreeMap<NodeId, TunnelSpec> {
        let mut out = BTreeMap::new();
        if !self.between_sites() {
            return out;
        }
        let mine = self.reach();
        // Through a pair tunnel: TCP to any system address at any member's link port (to this
        // box's node, or relayed to another's), any packet to the mesh's app network (to this
        // box's subnet, or relayed to another's: decision 0026), and answers.
        let prefix = bramble_appnet::system_prefix();
        let ports: BTreeSet<u16> = self
            .remotes
            .values()
            .map(|r| r.system.port())
            .chain(self.system.map(|s| s.port()))
            .collect();
        let inbound: Vec<Allow> = ports
            .into_iter()
            .map(|p| Allow::TcpTo((prefix.address(), prefix.len()), p))
            .chain(self.apps.map(Allow::AnyTo))
            .collect();
        for (peer, remote) in &self.remotes {
            if *peer == self.id {
                continue;
            }
            let peers: Vec<SocketAddr> = match (&mine, &remote.reach) {
                (Some(m), Some(r)) if m.same_place(r) => continue,
                (_, Some(r)) => r.outer().iter().map(|(_, e)| *e).collect(),
                // It said nothing yet: only a reachable box can wait for it to check in.
                (_, None) if self.outer.is_some() => Vec::new(),
                (_, None) => continue,
            };
            out.insert(
                *peer,
                TunnelSpec {
                    name: pair_name(peer),
                    id: bramble_appnet::pair_tunnel_id(&self.id, peer),
                    local: pair_transit(&self.id, peer),
                    peers,
                    routes: Vec::new(),
                    inbound: inbound.clone(),
                    liveness: Some(PAIR_LIVENESS),
                },
            );
        }
        out
    }

    /// Asks the fabric to remove the tunnel `name`, forgetting what the router said of it (a
    /// route over it must not be asked for again).
    fn remove(&mut self, name: &str) -> Vec<Request> {
        self.added.remove(name);
        self.seen.remove(name);
        vec![
            Request::Print(event_line("tunnel-remove", &[("name", name.to_owned())])),
            Request::Tunnel(TunnelOp::Remove(name.to_owned())),
        ]
    }

    fn is_up(&self, name: &str) -> bool {
        matches!(self.seen.get(name), Some((TunnelPhase::Up, _)))
    }

    /// The relay for traffic to `to`: the reachable member of lowest node id, not `to`, whose
    /// pair tunnel is up.
    fn relay(&self, to: &NodeId) -> Option<NodeId> {
        self.remotes
            .iter()
            .filter(|(id, r)| {
                *id != to
                    && r.reach.as_ref().is_some_and(Reach::reachable)
                    && self.pairs.contains_key(id)
            })
            .map(|(id, _)| *id)
            .find(|id| self.is_up(&pair_name(id)))
    }

    /// The way to `to`: direct over its pair tunnel while that is up; else, for a box that is no
    /// reachable box, through the relay. A reachable box never relays through another box (decision 0062):
    /// another reachable box may have no tunnel to `to` either and choose this box as its relay, and the
    /// two would hand `to`'s packets back and forth. With no path, what a reachable box sends to `to`
    /// takes its entry tunnel's route for the whole system prefix, which is where a newcomer that
    /// came in by its entry tunnel is.
    fn path(&self, to: &NodeId) -> Path {
        if self.is_up(&pair_name(to)) {
            Path::Direct
        } else if self.outer.is_some() {
            Path::None
        } else if let Some(relay) = self.relay(to) {
            Path::Relay(relay)
        } else {
            Path::None
        }
    }

    /// The contact's system address while the contact tunnel routes it: no other route may
    /// name it meanwhile.
    pub(crate) fn contact_route(&self) -> Option<Ipv6Addr> {
        self.contact
            .filter(|_| self.added.contains(CONTACT))
            .map(|c| *c.system.ip())
    }

    /// The routes over tunnels the router should have: each member with a pair tunnel, its
    /// system address over its path's tunnel. In order of node id.
    pub(crate) fn routes(&self) -> Vec<(Ipv6Addr, String)> {
        let contact = self
            .contact
            .filter(|_| self.added.contains(CONTACT))
            .map(|c| *c.system.ip());
        self.pairs
            .keys()
            .filter_map(|to| {
                let address = *self.remotes.get(to)?.system.ip();
                // The contact tunnel routes its contact's address itself while it is there.
                if Some(address) == contact {
                    return None;
                }
                match self.path(to) {
                    Path::Direct => Some((address, pair_name(to))),
                    Path::Relay(r) => Some((address, pair_name(&r))),
                    Path::None => None,
                }
            })
            .collect()
    }

    /// Each member with a pair tunnel and a way to it now (direct or through a relay), and
    /// the tunnel its traffic takes: what its app subnet is routed over (decision 0026). In
    /// order of node id.
    pub(crate) fn ways(&self) -> Vec<(NodeId, String)> {
        self.pairs
            .keys()
            .filter_map(|to| match self.path(to) {
                Path::Direct => Some((*to, pair_name(to))),
                Path::Relay(r) => Some((*to, pair_name(&r))),
                Path::None => None,
            })
            .collect()
    }

    /// A `path` line for each member whose path changed since the last.
    fn paths_changed(&mut self) -> Vec<Request> {
        let mut out = Vec::new();
        let current: BTreeMap<NodeId, Path> =
            self.pairs.keys().map(|p| (*p, self.path(p))).collect();
        for (peer, path) in &current {
            if self.paths.get(peer) == Some(path) {
                continue;
            }
            let mut fields = vec![("peer", peer.to_string())];
            match path {
                Path::Direct => {
                    fields.push(("via", "direct".to_owned()));
                    fields.push(("tunnel", pair_name(peer)));
                }
                Path::Relay(r) => {
                    fields.push(("via", "relay".to_owned()));
                    fields.push(("relay", r.to_string()));
                    fields.push(("tunnel", pair_name(r)));
                }
                Path::None => fields.push(("via", "none".to_owned())),
            }
            out.push(Request::Print(event_line("path", &fields)));
        }
        self.paths = current;
        out
    }

    /// What the router said happened to its tunnels.
    pub(crate) fn heard(&mut self, now: Time, page: TunnelPage) -> Vec<Request> {
        let ms = now.as_millis();
        let mut out = Vec::new();
        for e in page.events {
            let (word, endpoint) = match &e.change {
                TunnelChange::Added => ("added", None),
                TunnelChange::Removed => ("removed", None),
                TunnelChange::Up(p) => ("up", Some(("peer", *p))),
                TunnelChange::Roamed(p) => ("roamed", Some(("peer", *p))),
                TunnelChange::Down => ("down", None),
                TunnelChange::Failed => ("failed", None),
                TunnelChange::Reflexive(p) => ("reflexive", Some(("endpoint", *p))),
                TunnelChange::Candidate(p) => ("candidate", Some(("endpoint", *p))),
            };
            let mut fields = vec![("name", e.tunnel.clone()), ("change", word.to_owned())];
            if let Some((key, at)) = endpoint {
                fields.push((key, at.to_string()));
            }
            out.push(Request::Print(event_line("tunnel", &fields)));
            // Events of a tunnel this box removed since are stale.
            if !self.added.contains(&e.tunnel) {
                continue;
            }
            let entry = self
                .seen
                .entry(e.tunnel.clone())
                .or_insert((TunnelPhase::Idle, None));
            match e.change {
                TunnelChange::Added => *entry = (TunnelPhase::Idle, None),
                TunnelChange::Up(p) | TunnelChange::Roamed(p) => {
                    *entry = (TunnelPhase::Up, Some(p))
                }
                TunnelChange::Down => entry.0 = TunnelPhase::Probing,
                TunnelChange::Failed => entry.0 = TunnelPhase::Failed,
                TunnelChange::Candidate(_) if entry.0 != TunnelPhase::Up => {
                    entry.0 = TunnelPhase::Probing;
                }
                TunnelChange::Removed => {
                    self.seen.remove(&e.tunnel);
                }
                TunnelChange::Reflexive(p) if e.tunnel != ENTRY => self.reflexive = Some(p),
                _ => {}
            }
            if e.tunnel == CONTACT && e.change == TunnelChange::Failed && !self.contact_done {
                self.retry = Some(ms.saturating_add(RETRY_MS));
            }
            if let Some(pair) = self.pairs.values_mut().find(|p| p.spec.name == e.tunnel) {
                match e.change {
                    TunnelChange::Failed => {
                        pair.retry = Some(ms.saturating_add(pair.backoff));
                        if !pair.was_up {
                            pair.backoff = (pair.backoff.saturating_mul(2)).min(RETRY_MAX_MS);
                        }
                    }
                    TunnelChange::Up(_) => {
                        pair.was_up = true;
                        pair.backoff = RETRY_MS;
                        pair.retry = None;
                    }
                    _ => {}
                }
            }
        }
        // The pair tunnel to the contact is up: the contact tunnel is not needed any more, and
        // leaves the entry tunnel to the next newcomer.
        if let Some(c) = self.contact
            && !self.contact_done
            && self.is_up(&pair_name(&c.node))
        {
            self.contact_done = true;
            self.retry = None;
            if self.added.contains(CONTACT) {
                out.extend(self.remove(CONTACT));
            }
        }
        if page.missed > 0 {
            out.push(Request::Print(event_line(
                "tunnel-events-missed",
                &[("missed", page.missed.to_string())],
            )));
            out.push(Request::ListTunnels);
        }
        out.extend(self.paths_changed());
        out
    }

    /// The router's list of its tunnels, asked for after it lost events: taken as they are.
    pub(crate) fn listed(&mut self, now: Time, list: Vec<TunnelState>) -> Vec<Request> {
        let mut out = Vec::new();
        self.seen = list
            .iter()
            .filter(|s| self.added.contains(&s.name))
            .map(|s| (s.name.clone(), (s.phase, s.peer)))
            .collect();
        for s in &list {
            let phase = match s.phase {
                TunnelPhase::Idle => "idle",
                TunnelPhase::Probing => "probing",
                TunnelPhase::Up => "up",
                TunnelPhase::Failed => "failed",
            };
            let mut fields = vec![("name", s.name.clone()), ("state", phase.to_owned())];
            if let Some(p) = s.peer {
                fields.push(("peer", p.to_string()));
            }
            out.push(Request::Print(event_line("tunnel-state", &fields)));
            if s.name == CONTACT
                && s.phase == TunnelPhase::Failed
                && self.retry.is_none()
                && !self.contact_done
            {
                self.retry = Some(now.as_millis().saturating_add(RETRY_MS));
            }
            if s.phase == TunnelPhase::Failed
                && let Some(pair) = self.pairs.values_mut().find(|p| p.spec.name == s.name)
                && pair.retry.is_none()
            {
                pair.retry = Some(now.as_millis().saturating_add(pair.backoff));
            }
        }
        out.extend(self.paths_changed());
        out
    }

    /// Whether the tunnel `name` is up, as the router last said, and its peer.
    #[cfg(test)]
    pub(crate) fn up(&self, name: &str) -> Option<SocketAddr> {
        match self.seen.get(name) {
            Some((TunnelPhase::Up, peer)) => *peer,
            _ => None,
        }
    }

    /// Time passed: a contact or pair tunnel that failed is removed and added again when its
    /// wait is over.
    pub(crate) fn tick(&mut self, now: Time) -> Vec<Request> {
        let ms = now.as_millis();
        let mut out = Vec::new();
        if !self.router {
            return out;
        }
        if self.retry.is_some_and(|at| at <= ms) {
            self.retry = None;
            if let Some(spec) = self
                .wanted(self.member)
                .into_iter()
                .find(|s| s.name == CONTACT)
            {
                out.extend(self.remove(CONTACT));
                self.added.insert(CONTACT.to_owned());
                out.push(add_line(&spec));
                out.push(Request::Tunnel(TunnelOp::Add(spec)));
            }
        }
        let due: Vec<NodeId> = self
            .pairs
            .iter()
            .filter(|(_, p)| p.retry.is_some_and(|at| at <= ms))
            .map(|(id, _)| *id)
            .collect();
        for peer in due {
            let Some(mut spec) = self.pairs.get(&peer).map(|p| p.spec.clone()) else {
                continue;
            };
            // Every place it was given, in order.
            if let Some(pair) = self.pairs.get_mut(&peer) {
                pair.retry = None;
                spec.peers = pair.given.iter().copied().collect();
                spec.peers.truncate(8);
                pair.spec = spec.clone();
            }
            out.extend(self.remove(&spec.name));
            self.added.insert(spec.name.clone());
            out.push(add_line(&spec));
            out.push(Request::Tunnel(TunnelOp::Add(spec)));
        }
        out.extend(self.paths_changed());
        out
    }

    pub(crate) fn next_deadline(&self) -> Option<Time> {
        self.pairs
            .values()
            .filter_map(|p| p.retry)
            .chain(self.retry)
            .min()
            .map(Time::from_millis)
    }
}

fn add_line(spec: &TunnelSpec) -> Request {
    let mut fields = vec![
        ("name", spec.name.clone()),
        ("id", spec.id.to_string()),
        ("local", format!("{}/{}", spec.local.0, spec.local.1)),
    ];
    if !spec.peers.is_empty() {
        let peers: Vec<String> = spec.peers.iter().map(SocketAddr::to_string).collect();
        fields.push(("peers", peers.join(",")));
    }
    if !spec.routes.is_empty() {
        let routes: Vec<String> = spec
            .routes
            .iter()
            .map(|(a, l)| format!("{a}/{l}"))
            .collect();
        fields.push(("routes", routes.join(",")));
    }
    if !spec.inbound.is_empty() {
        let rules: Vec<String> = spec
            .inbound
            .iter()
            .map(|allow| match allow {
                Allow::TcpTo((a, 128), port) => format!("tcp:[{a}]:{port}"),
                Allow::TcpTo((a, l), port) => format!("tcp:[{a}/{l}]:{port}"),
                Allow::AnyTo((a, l)) => format!("any:{a}/{l}"),
            })
            .collect();
        fields.push(("inbound", rules.join(",")));
    }
    Request::Print(event_line("tunnel-add", &fields))
}

#[cfg(test)]
mod tests;
