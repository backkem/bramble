//! The fourth consumer: the app network (decision 0015). It sends nothing on links; it hears
//! what the others tell (the mesh, the members and their health from gossip, the shared map's
//! entries) and from them decides three things:
//!
//! - **Routes, at layer 3.** Each box has an app subnet of its own ([`bramble_appnet`]), derived
//!   from the mesh id and its node id, and a router on the fabric with port 0 on the link
//!   between boxes and port 1 on the box's app segment. Once it is a member and knows the mesh,
//!   the node publishes its network under its owned key `net` (its subnet, and its router's
//!   address on the link between boxes, from the config's `net-transit`), and programs its
//!   router with one route per other box: that box's subnet via that box's router. A box is
//!   routed to while it is a member, has a network record, is not `down` as gossip sees it, and
//!   its subnet overlaps no other box's. The router is programmed through `bramble:node/fabric`
//!   (`Request::Program`), first when the node has said whether it is a member (gossip says so
//!   within the boot), so a member's first router has its segment's address and stays; then at
//!   most once per [`PROGRAM_GAP`]: a table that changes faster waits. A segment's address that
//!   comes or goes (a box that joined, or left) waits for no gap: it makes another router, which
//!   ends every connection through the old one, so the sooner the fewer.
//! - **Which replica, at layer 7.** Every box publishes its app replicas as endpoints, under
//!   owned keys `ep/<app>/<replica>`: the reconciler's under `ep/<app>/managed`, with their
//!   template (`apps.rs`), and replicas placed by hand with `endpoint-put`. The layer 7 router
//!   (`ingress.rs`) asks `Net::pick` for a replica of an app: the next, in turn, of the app's
//!   live HTTP endpoints in key order (owner, then replica name), **of those whose owner is at
//!   this box's site** if there is any, else of all (decision 0034). A box's site is the label
//!   its facts state; boxes that state none are one site, so without labels every live
//!   endpoint is taken in turn as before. An endpoint is live while
//!   1. its owner is a member seen `up` (or is this node), has a network record whose subnet
//!      holds the endpoint's address and overlaps no other's, and this box's router was
//!      programmed with the way to that subnet: until then a request to it has nowhere to go;
//!   2. it was written in the incarnation gossip knows its owner to be in now (a record from an
//!      earlier boot names a replica gone with that boot);
//!   3. it has not failed here in the last [`EJECT_MS`]. A request is still sent to one that has
//!      while no other is live, as its first try: leaving it out would cost every answer;
//!   4. if it names a template: the app is wanted (this box's map holds a valid Deployment of
//!      it), and either it names the Deployment's template, or no endpoint of the app naming
//!      that template is live by rules 1 to 3. So during a new version the old replicas take
//!      every request until the first new one is ready, then none: a client sees the old
//!      version, then the new. A deleted app has no live endpoint at once, whatever is left
//!      in the map, and is `404`.
//!
//! - **The site's front** (decision 0030, [`crate::front`]): whether this box holds it, and what
//!   it is; the layer 7 router asks `Net::app_of_lan_name` for the app a LAN name names.
//!
//! Commands: `endpoint-put <app> <replica> <address> <port> [http|socket]`, `endpoint-delete
//! <app> <replica>` (this box's own endpoints only; the address must lie in this box's subnet),
//! `appnet` (what the node knows), and `contact <node id>@[<system address>]:<port> via <outer
//! address>` (decision 0059): a contact given at run time, kept as config `contact` is from the
//! boot (its tunnel, then a dial of its system address). Events: `appnet-net`, `route-added`,
//! `route-removed`, `router-programmed`, `endpoint-live`, `appnet-conflict`.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{Ipv6Addr, SocketAddr, SocketAddrV6};

use bramble_access::hook::MeshId;
use bramble_appnet::{
    Endpoint, Kind, Name, Net as NetRecord, Prefix, Reach, SUBNET_LEN, box_subnet,
};
use bramble_apps::{DESIRED_PREFIX, Deployment, TemplateId};
use bramble_gossip::{Health, Time};
use bramble_keys::NodeId;
use bramble_state::{Change, Entry};

use crate::consumer::{Consumer, Note, Request};
use crate::front::{Fronts, View};
use crate::lines::event_line;
use crate::link::Channel;
use crate::text::item_text;
use crate::tunnels::{Remote, TunnelPage, TunnelState, Tunnels};

/// The app network's prefix in the state store (it keeps nothing there).
pub(crate) const PREFIX: &[u8] = b"net/";

/// The least time between two programs of the router, in ms: a table that changes faster waits.
pub const PROGRAM_GAP: u64 = 500;

/// How long an endpoint that failed here is left out of the turn, in ms.
pub const EJECT_MS: u64 = 5_000;

/// The box's router as the node wants it: what `bramble:node/fabric` is asked to make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouterPlan {
    /// Port 0's address on the link between boxes, and that link's prefix length.
    pub transit: (Ipv6Addr, u8),
    /// Port 1's address (host 1 of this box's subnet) and the subnet's length; none while the
    /// box keeps a tunnel before it knows its subnet (decision 0019).
    pub segment: Option<(Ipv6Addr, u8)>,
    /// `(destination, via)`, in ascending order of destination.
    pub routes: Vec<(Prefix, Ipv6Addr)>,
    /// The node's system address, reached on the router's system port, if it has one.
    pub system: Option<Ipv6Addr>,
    /// Routes over tunnels (decision 0025): each member at another place, its system address
    /// (a /128) over the tunnel of that name. In ascending order of destination.
    pub tunnel_routes: Vec<(Prefix, String)>,
}

/// A replica chosen for a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pick {
    pub(crate) owner: NodeId,
    pub(crate) replica: Name,
    pub(crate) to: SocketAddr,
}

/// An endpoint's place in the map: app, owner, replica. Ordered so that an app's endpoints are
/// together, by owner, then by replica name.
type EpKey = (Name, NodeId, Name);

/// What an asked write was for.
enum Asked {
    Net(NetRecord),
    Reach(Reach),
    Endpoint {
        command: &'static str,
        app: Name,
        replica: Name,
    },
    /// A site's service address, as the owner asked.
    Front {
        command: &'static str,
        site: String,
    },
    /// This box's front claim (decision 0035), or its deletion.
    Claim(Option<Vec<u8>>),
}

/// What an app of the map wants.
struct Wanted {
    template: TemplateId,
    replicas: u16,
}

/// The app network as a consumer.
pub(crate) struct Net {
    id: NodeId,
    /// This box's router's address on the link between boxes, and that link's prefix length.
    transit: Option<(Ipv6Addr, u8)>,
    mesh: Option<MeshId>,
    member: bool,
    /// Whether gossip has said who the members are, as it does within the boot: until then this
    /// node cannot say what its router is.
    told: bool,
    members: BTreeSet<NodeId>,
    health: BTreeMap<NodeId, Health>,
    /// Every member's incarnation as gossip knows it now, this node's own among them.
    incarnations: BTreeMap<NodeId, u64>,
    /// Every app the map wants (a valid Deployment), by name.
    desired: BTreeMap<Name, Wanted>,
    /// Every box's network record, as the map holds it.
    nets: BTreeMap<NodeId, NetRecord>,
    endpoints: BTreeMap<EpKey, Endpoint>,
    /// The router as last programmed, with each route's owner.
    programmed: Option<(RouterPlan, Vec<NodeId>)>,
    last_program: Option<u64>,
    /// A program waits for its gap to pass.
    program_due: Option<u64>,
    /// A write of this box's network record is with the map.
    writing_net: bool,
    next_request: u64,
    asked: BTreeMap<u64, Asked>,
    /// Each app's next turn.
    turns: BTreeMap<Name, u64>,
    /// Endpoints that failed here, until when (ms).
    ejected: BTreeMap<EpKey, u64>,
    /// Each endpoint's liveness as last printed.
    live: BTreeMap<EpKey, bool>,
    /// Owners whose subnets overlap another's, as last printed.
    conflicted: Vec<NodeId>,
    /// This box's node's system address and link port, if its host gave it one.
    system: Option<SocketAddrV6>,
    /// Members' system addresses this node asked the host to dial.
    reached: BTreeSet<SocketAddrV6>,
    /// Owners whose system addresses another member names too, as last printed.
    system_conflicted: Vec<NodeId>,
    /// Every box's reach record, as the map holds it (decision 0025).
    reaches: BTreeMap<NodeId, Reach>,
    /// A write of this box's reach record is with the map.
    writing_reach: bool,
    /// The tunnels this box keeps on its router (decision 0019).
    tunnels: Tunnels,
    /// This box's side of its site's front (decision 0030).
    fronts: Fronts,
    /// The box goes out through its router's uplink (an HTTP edge device, or a meeting device):
    /// it has a router before it is a member, as a box in no mesh that joins by a code meets at
    /// its relay through it (decision 0090).
    way_out: bool,
    /// The names this box's front holds, by app, as last told to the other consumers.
    lan_told: BTreeMap<String, String>,
}

impl Net {
    /// The consumer of the node `id`; `transit` is the config's `net-transit`, if set.
    pub(crate) fn new(id: NodeId, transit: Option<(Ipv6Addr, u8)>) -> Net {
        Net {
            id,
            transit,
            mesh: None,
            member: false,
            told: false,
            members: BTreeSet::new(),
            health: BTreeMap::new(),
            incarnations: BTreeMap::new(),
            desired: BTreeMap::new(),
            nets: BTreeMap::new(),
            endpoints: BTreeMap::new(),
            programmed: None,
            last_program: None,
            program_due: None,
            writing_net: false,
            next_request: 1,
            asked: BTreeMap::new(),
            turns: BTreeMap::new(),
            ejected: BTreeMap::new(),
            live: BTreeMap::new(),
            conflicted: Vec::new(),
            system: None,
            reached: BTreeSet::new(),
            reaches: BTreeMap::new(),
            writing_reach: false,
            system_conflicted: Vec::new(),
            tunnels: Tunnels::new(id, None, None, None),
            fronts: Fronts::new(id, None, None),
            lan_told: BTreeMap::new(),
            way_out: false,
        }
    }

    /// The same consumer, for a box at a site of its own (decision 0019): its node's system
    /// address, published in its network record; the entry tunnel if the box has an outer
    /// address; a tunnel to its contact if it has one.
    pub(crate) fn between_sites(
        mut self,
        system: Option<SocketAddrV6>,
        outer: Option<SocketAddr>,
        contact: Option<crate::config::Contact>,
    ) -> Net {
        self.system = system;
        self.tunnels = Tunnels::new(self.id, system, outer, contact);
        self
    }

    /// The same consumer, for a box that may hold its site's front (decision 0030): its front
    /// relays to `relay`; `site` is its site label, if it states one.
    pub(crate) fn with_front(
        mut self,
        relay: Option<std::net::SocketAddrV4>,
        site: Option<&str>,
    ) -> Net {
        self.fronts = Fronts::new(self.id, relay, site);
        self
    }

    /// The same consumer, for a box that goes out through its router's uplink: it wants its
    /// router before it is a member, without its segment's address and routes.
    pub(crate) fn with_way_out(mut self, way_out: bool) -> Net {
        self.way_out = way_out;
        self
    }

    /// What the box's front said it holds, or why the fabric could not say.
    pub(crate) fn front_events(
        &mut self,
        now: Time,
        page: Result<Vec<(String, String)>, String>,
    ) -> Vec<Request> {
        let mut out = Vec::new();
        match page {
            Ok(names) => {
                for (asked, held) in names {
                    out.extend(self.fronts.named(asked, held));
                }
            }
            Err(reason) => out.push(Request::Print(event_line(
                "front-events-failed",
                &[("reason", reason)],
            ))),
        }
        out.extend(self.refresh(now));
        out
    }

    /// The app a visitor's `Host` of `<label>.local` names on this box's LAN (decision 0030).
    pub(crate) fn app_of_lan_name(&self, label: &str) -> Option<Name> {
        self.fronts
            .app_of_lan_name(label)
            .and_then(|a| Name::new(&a))
    }

    /// The app a name under `.localhost` leads to (decision 0092): the app whose LAN name it is,
    /// as under `.local`; else the app of that name.
    pub(crate) fn app_of_localhost(&self, label: &str) -> Option<Name> {
        self.app_of_lan_name(label).or_else(|| Name::new(label))
    }

    /// The label a browser on the machine opens `app` by: its LAN name, or its own if another app
    /// has that one; `None` if other apps have both, or it serves no HTTP.
    fn localhost_label(&self, app: &Name) -> Option<String> {
        let lan = self.fronts.lan_name(app.as_str())?;
        [lan, app.as_str()]
            .into_iter()
            .find(|label| self.app_of_localhost(label).as_ref() == Some(app))
            .map(str::to_owned)
    }

    /// What the router said happened to its tunnels, or why the fabric could not say.
    pub(crate) fn tunnel_events(
        &mut self,
        now: Time,
        page: Result<TunnelPage, String>,
    ) -> Vec<Request> {
        match page {
            Ok(page) => {
                let out = self.tunnels.heard(now, page);
                self.after_tunnels(now, out)
            }
            Err(reason) => vec![Request::Print(event_line(
                "tunnel-events-failed",
                &[("reason", reason)],
            ))],
        }
    }

    /// What follows from a change of the tunnels: a path that changed reaches the router at
    /// once, not after [`PROGRAM_GAP`]; the box's reach record may change.
    fn after_tunnels(&mut self, now: Time, mut out: Vec<Request>) -> Vec<Request> {
        let routes = self.tunnel_routes();
        if self
            .programmed
            .as_ref()
            .is_some_and(|p| p.0.tunnel_routes != routes)
        {
            self.last_program = None;
            self.program_due = None;
        }
        out.extend(self.refresh(now));
        out
    }

    /// The routes over tunnels, as the plan holds them.
    fn tunnel_routes(&self) -> Vec<(Prefix, String)> {
        if !self.member {
            return Vec::new();
        }
        let mut routes: Vec<(Prefix, String)> = self
            .tunnels
            .routes()
            .into_iter()
            .filter_map(|(a, tunnel)| Some((Prefix::new(a, 128)?, tunnel)))
            .collect();
        // Each member's app subnet goes the way its system address goes (decision 0026).
        let own = self.subnet();
        for (owner, tunnel) in self.tunnels.ways() {
            if !self.members.contains(&owner) || self.conflicted.contains(&owner) {
                continue;
            }
            if let Some(net) = self.nets.get(&owner)
                && !own.is_some_and(|o| o.overlaps(&net.subnet()))
            {
                routes.push((net.subnet(), tunnel));
            }
        }
        routes.sort();
        routes
    }

    /// The router's tunnels as they are now, or why the fabric could not say.
    pub(crate) fn tunnels_listed(
        &mut self,
        now: Time,
        list: Result<Vec<TunnelState>, String>,
    ) -> Vec<Request> {
        match list {
            Ok(list) => {
                let out = self.tunnels.listed(now, list);
                self.after_tunnels(now, out)
            }
            Err(reason) => vec![Request::Print(event_line(
                "tunnels-failed",
                &[("reason", reason)],
            ))],
        }
    }

    /// This box's node.
    pub(crate) fn node(&self) -> NodeId {
        self.id
    }

    /// This box's subnet, once it knows its mesh.
    pub(crate) fn subnet(&self) -> Option<Prefix> {
        Some(box_subnet(self.mesh.as_ref()?.as_bytes(), &self.id))
    }

    /// The mesh's prefix, which every box's subnet lies in, once it knows its mesh.
    pub(crate) fn mesh_prefix(&self) -> Option<Prefix> {
        Some(bramble_appnet::mesh_prefix(self.mesh.as_ref()?.as_bytes()))
    }

    /// Whether the map names any HTTP endpoint of `app` at all, live or not: one placed by hand,
    /// or one of the reconciler's while the app is wanted.
    pub(crate) fn knows(&self, app: &Name) -> bool {
        self.endpoints.iter().any(|((a, ..), e)| {
            a == app
                && e.kind() == Kind::Http
                && (e.template().is_none() || self.desired.contains_key(app))
        })
    }

    /// This box's node's system address, if its host gave it one.
    pub(crate) fn system_address(&self) -> Option<Ipv6Addr> {
        self.system.map(|s| *s.ip())
    }

    /// This box's incarnation, once gossip has told it.
    pub(crate) fn incarnation(&self) -> Option<u64> {
        self.incarnations.get(&self.id).copied()
    }

    /// The next live HTTP replica of `app` in turn, leaving out those in `tried`: of those at
    /// this box's site if any is, else of all (decision 0034).
    /// While none is live, a request sent to none yet takes its turn of those left out for a
    /// failure here: another try costs less than an answer that there is no replica.
    pub(crate) fn pick(&mut self, now: Time, app: &Name, tried: &[(NodeId, Name)]) -> Option<Pick> {
        let live = self.picks(now, app, tried);
        if live.is_empty() {
            return None;
        }
        let turn = self.turns.entry(app.clone()).or_insert(0);
        let len = live.len() as u64;
        let chosen = live.into_iter().nth((*turn % len) as usize);
        *turn = turn.wrapping_add(1);
        chosen
    }

    /// Those that [`pick`](Self::pick) takes in turn, in key order.
    pub(crate) fn picks(&self, now: Time, app: &Name, tried: &[(NodeId, Name)]) -> Vec<Pick> {
        let now = now.as_millis();
        let live: Vec<(bool, Pick)> = self
            .endpoints
            .iter()
            .filter(|((a, ..), e)| a == app && e.kind() == Kind::Http)
            .filter(|(k, e)| self.reason(k, e, now).is_none())
            .filter(|((_, owner, replica), _)| {
                !tried.iter().any(|t| t.0 == *owner && t.1 == *replica)
            })
            .map(|(k, e)| {
                let pick = Pick {
                    owner: k.1,
                    replica: k.2.clone(),
                    to: SocketAddr::new(e.address().into(), e.port()),
                };
                (self.is_ejected(k, e, now), pick)
            })
            .collect();
        let again = tried.is_empty() && live.iter().all(|(failed, _)| *failed);
        let mut live: Vec<Pick> = live
            .into_iter()
            .filter(|(failed, _)| again || !failed)
            .map(|(_, pick)| pick)
            .collect();
        if live.iter().any(|p| self.fronts.at_this_site(&p.owner)) {
            live.retain(|p| self.fronts.at_this_site(&p.owner));
        }
        live
    }

    /// The replica `replica` of `app` on `owner` failed a request here: it is left out of the
    /// turn for [`EJECT_MS`], while another is live.
    pub(crate) fn eject(
        &mut self,
        now: Time,
        app: &Name,
        owner: NodeId,
        replica: &Name,
    ) -> Vec<Request> {
        let key = (app.clone(), owner, replica.clone());
        if self.endpoints.contains_key(&key) {
            self.ejected
                .insert(key, now.as_millis().saturating_add(EJECT_MS));
        }
        self.refresh(now)
    }

    fn usable(&self, key: &EpKey, e: &Endpoint, now: u64) -> bool {
        self.reason(key, e, now).is_none() && !self.is_ejected(key, e, now)
    }

    /// Whether the endpoint failed here within [`EJECT_MS`].
    fn is_ejected(&self, key: &EpKey, e: &Endpoint, now: u64) -> bool {
        self.ejected
            .get(key)
            .is_some_and(|until| *until > now && self.endpoints.get(key) == Some(e))
    }

    /// Why an endpoint is not live, if it is not (ejection aside): rules 1, 2 and 4 of the
    /// module docs.
    fn reason(&self, key: &EpKey, e: &Endpoint, now: u64) -> Option<&'static str> {
        if let Some(why) = self.base_reason(&key.1, e) {
            return Some(why);
        }
        let template = e.template()?;
        match self.desired.get(&key.0) {
            None => Some("not-wanted"),
            Some(Wanted {
                template: current, ..
            }) if current.as_bytes() != &template && self.current_live(&key.0, current, now) => {
                Some("replaced")
            }
            Some(_) => None,
        }
    }

    /// Rules 1 and 2: the owner, its network, and the record's incarnation.
    fn base_reason(&self, owner: &NodeId, e: &Endpoint) -> Option<&'static str> {
        if !self.members.contains(owner) {
            return Some("not-a-member");
        }
        if *owner != self.id && self.health.get(owner) != Some(&Health::Up) {
            return Some("not-up");
        }
        if self.conflicted.contains(owner) {
            return Some("subnet-conflict");
        }
        match self.nets.get(owner) {
            None => return Some("no-network"),
            Some(n) if !n.subnet().contains(e.address()) => return Some("outside-its-subnet"),
            Some(n) if *owner != self.id && !self.routed(&n.subnet()) => return Some("no-route"),
            Some(_) => {}
        }
        match self.incarnations.get(owner) {
            Some(i) if *i == e.incarnation() => None,
            _ => Some("other-incarnation"),
        }
    }

    /// Whether this box's router was programmed with a way to `subnet`, on the LAN or over a
    /// tunnel. A box given no address between boxes programs none, and cannot say.
    fn routed(&self, subnet: &Prefix) -> bool {
        self.transit.is_none()
            || self.programmed.as_ref().is_some_and(|(p, _)| {
                p.routes.iter().any(|(to, _)| to == subnet)
                    || p.tunnel_routes.iter().any(|(to, _)| to == subnet)
            })
    }

    /// Whether an endpoint of `app` naming `template` is live by rules 1 to 3.
    fn current_live(&self, app: &Name, template: &TemplateId, now: u64) -> bool {
        self.endpoints.iter().any(|(k, e)| {
            k.0 == *app
                && e.template().as_ref() == Some(template.as_bytes())
                && self.base_reason(&k.1, e).is_none()
                && !self.is_ejected(k, e, now)
        })
    }

    /// What the router should be now; `None` before this node can say. A box in no mesh that
    /// keeps a tunnel, or goes out through its router's uplink, has a router without its segment's
    /// address and routes.
    fn plan(&self) -> Option<(RouterPlan, Vec<NodeId>)> {
        let transit = self.transit.filter(|_| self.told)?;
        let Some(subnet) = self.subnet().filter(|_| self.member) else {
            return (self.tunnels.wants_router() || self.way_out).then(|| {
                let plan = RouterPlan {
                    transit,
                    segment: None,
                    routes: Vec::new(),
                    system: self.system.map(|s| *s.ip()),
                    tunnel_routes: Vec::new(),
                };
                (plan, Vec::new())
            });
        };
        let mut routes: Vec<(Prefix, Ipv6Addr, NodeId)> = self
            .nets
            .iter()
            .filter(|(owner, _)| **owner != self.id && self.members.contains(owner))
            .filter(|(owner, _)| !self.conflicted.contains(owner))
            .filter(|(owner, _)| self.health.get(owner).is_some_and(|h| *h != Health::Down))
            .filter(|(_, n)| !n.subnet().overlaps(&subnet))
            // A box at another site whose LAN uses this one's addresses: not on this LAN.
            .filter(|(_, n)| n.transit() != transit.0)
            // A box between sites routes on its LAN only to members at its place; the others
            // go over tunnels (decision 0026).
            .filter(|(owner, _)| self.tunnels.same_place(owner))
            .map(|(owner, n)| (n.subnet(), n.transit(), *owner))
            .collect();
        // Members at this place that link at a system address: that address via their router,
        // whatever their health (a link is how health is heard).
        if self.system.is_some() {
            for (owner, n) in &self.nets {
                let Some(system) = n.system() else { continue };
                if *owner == self.id
                    || !self.members.contains(owner)
                    || self.system_conflicted.contains(owner)
                    || n.transit() == transit.0
                    || !self.tunnels.same_place(owner)
                    || self.tunnels.contact_route() == Some(*system.ip())
                {
                    continue;
                }
                if let Some(p) = Prefix::new(*system.ip(), 128) {
                    routes.push((p, n.transit(), *owner));
                }
            }
        }
        routes.sort();
        let owners = routes.iter().map(|r| r.2).collect();
        Some((
            RouterPlan {
                transit,
                segment: Some((subnet.host(1)?, SUBNET_LEN)),
                routes: routes.into_iter().map(|(p, via, _)| (p, via)).collect(),
                system: self.system.map(|s| *s.ip()),
                tunnel_routes: self.tunnel_routes(),
            },
            owners,
        ))
    }

    /// Everything that follows from what changed: this box's record written, the router
    /// programmed, liveness lines.
    fn refresh(&mut self, now: Time) -> Vec<Request> {
        let ms = now.as_millis();
        let mut out = Vec::new();
        // Conflicts among the members' subnets.
        let nets: Vec<(NodeId, NetRecord)> = self
            .nets
            .iter()
            .filter(|(o, _)| self.members.contains(o))
            .map(|(o, n)| (*o, *n))
            .collect();
        let conflicted = bramble_appnet::conflicts(&nets);
        if conflicted != self.conflicted {
            for owner in conflicted.iter().filter(|o| !self.conflicted.contains(o)) {
                let subnet = self.nets.get(owner).map(|n| n.subnet().to_string());
                out.push(Request::Print(event_line(
                    "appnet-conflict",
                    &[
                        ("owner", owner.to_string()),
                        ("subnet", subnet.unwrap_or_default()),
                    ],
                )));
            }
            self.conflicted = conflicted;
        }
        // System addresses: a shared one is said, and nothing more is done about it; every
        // other member's is dialed (decision 0019).
        let system_conflicted = bramble_appnet::system_conflicts(&nets);
        for owner in system_conflicted
            .iter()
            .filter(|o| !self.system_conflicted.contains(o))
        {
            let address = self.nets.get(owner).and_then(NetRecord::system);
            out.push(Request::Print(event_line(
                "system-conflict",
                &[
                    ("owner", owner.to_string()),
                    (
                        "address",
                        address.map(|a| a.ip().to_string()).unwrap_or_default(),
                    ),
                ],
            )));
        }
        self.system_conflicted = system_conflicted;
        for (owner, net) in &nets {
            if let Some(system) = net.system()
                && *owner != self.id
                && Some(system) != self.system
                && self.reached.insert(system)
            {
                out.push(Request::Reach(SocketAddr::V6(system)));
            }
        }
        out.extend(self.write_net());
        out.extend(self.write_reach());
        // The members at other places, and the app network the pair tunnels let in.
        let remotes: BTreeMap<NodeId, Remote> = nets
            .iter()
            .filter(|(owner, _)| *owner != self.id && !self.system_conflicted.contains(owner))
            .filter_map(|(owner, net)| {
                let remote = Remote {
                    system: net.system()?,
                    reach: self.reaches.get(owner).cloned(),
                };
                Some((*owner, remote))
            })
            .collect();
        self.tunnels.know(remotes.clone());
        self.tunnels.set_apps(
            self.mesh_prefix()
                .filter(|_| self.member)
                .map(|p| (p.address(), p.len())),
        );
        // The router.
        if let Some((plan, owners)) = self.plan()
            && self.programmed.as_ref().map(|p| &p.0) != Some(&plan)
        {
            // Another segment is another router, whose gap would only let more connections begin
            // through the old one, to end with it (decision 0015).
            let another =
                (self.programmed.as_ref()).is_some_and(|(p, _)| p.segment != plan.segment);
            let ready = another
                || self
                    .last_program
                    .is_none_or(|last| ms >= last.saturating_add(PROGRAM_GAP));
            if ready {
                out.extend(self.program(ms, plan, owners));
            } else {
                self.program_due = self.last_program.map(|l| l.saturating_add(PROGRAM_GAP));
            }
        }
        // Tunnels to the members at other places (decision 0025).
        out.extend(self.tunnels.members(self.member, remotes));
        // Liveness, as lines.
        self.ejected.retain(|_, until| *until > ms);
        let now_live: BTreeMap<EpKey, (bool, &'static str, Endpoint)> = self
            .endpoints
            .iter()
            .map(|(k, e)| {
                let why = if self.ejected.contains_key(k) {
                    Some("failed-here")
                } else {
                    self.reason(k, e, ms)
                };
                (k.clone(), (why.is_none(), why.unwrap_or(""), *e))
            })
            .collect();
        for (k, (live, why, e)) in &now_live {
            if self.live.get(k) != Some(live) {
                let mut fields = vec![
                    ("app", k.0.to_string()),
                    ("replica", k.2.to_string()),
                    ("owner", k.1.to_string()),
                    (
                        "address",
                        SocketAddr::new(e.address().into(), e.port()).to_string(),
                    ),
                    ("live", if *live { "yes" } else { "no" }.to_owned()),
                ];
                if !live {
                    fields.push(("reason", (*why).to_owned()));
                }
                out.push(Request::Print(event_line("endpoint-live", &fields)));
            }
        }
        self.live = now_live.into_iter().map(|(k, (l, ..))| (k, l)).collect();
        // The site's front (decision 0030).
        let view = View {
            now_ms: ms,
            mesh: self.mesh.as_ref(),
            member: self.member,
            members: &self.members,
            health: &self.health,
            incarnations: &self.incarnations,
        };
        out.extend(self.fronts.decide(&view));
        // Its claim follows what this box asked the fabric for (decision 0035).
        if let Some((key, value)) = self.fronts.claim_write(&view) {
            let change = match &value {
                Some(v) => Change::put(key, v.clone()),
                None => Change::delete(key),
            };
            out.extend(self.ask(change, Asked::Claim(value)));
        }
        let held = self.fronts.held_by_app();
        if held != self.lan_told {
            self.lan_told = held.clone();
            out.push(Request::Tell(Note::LanHeld(held)));
        }
        out
    }

    /// Asks the fabric for `plan`, printing what changed.
    fn program(&mut self, ms: u64, plan: RouterPlan, owners: Vec<NodeId>) -> Vec<Request> {
        let mut out = Vec::new();
        let before: Vec<(Prefix, Ipv6Addr, NodeId)> = self
            .programmed
            .as_ref()
            .map(|(p, o)| {
                p.routes
                    .iter()
                    .zip(o)
                    .map(|((d, v), o)| (*d, *v, *o))
                    .collect()
            })
            .unwrap_or_default();
        let after: Vec<(Prefix, Ipv6Addr, NodeId)> = plan
            .routes
            .iter()
            .zip(&owners)
            .map(|((d, v), o)| (*d, *v, *o))
            .collect();
        for r in before.iter().filter(|r| !after.contains(r)) {
            out.push(Request::Print(event_line(
                "route-removed",
                &[("destination", r.0.to_string()), ("owner", r.2.to_string())],
            )));
        }
        for r in after.iter().filter(|r| !before.contains(r)) {
            out.push(Request::Print(event_line(
                "route-added",
                &[
                    ("destination", r.0.to_string()),
                    ("via", r.1.to_string()),
                    ("owner", r.2.to_string()),
                ],
            )));
        }
        let mut fields = vec![
            ("routes", plan.routes.len().to_string()),
            (
                "segment",
                plan.segment
                    .map_or_else(|| "none".to_owned(), |(a, l)| format!("{a}/{l}")),
            ),
            ("transit", format!("{}/{}", plan.transit.0, plan.transit.1)),
        ];
        if !plan.tunnel_routes.is_empty() {
            let over: Vec<String> = plan
                .tunnel_routes
                .iter()
                .map(|(d, t)| match d.len() {
                    128 => format!("{}>{t}", d.address()),
                    _ => format!("{d}>{t}"),
                })
                .collect();
            fields.push(("over-tunnels", over.join(",")));
        }
        out.push(Request::Print(event_line("router-programmed", &fields)));
        // A member at another place that has a way now: dial it again soon, whatever its
        // backoff (it was not reachable a moment ago).
        let before_tunnels: Vec<Prefix> = self
            .programmed
            .as_ref()
            .map(|(p, _)| p.tunnel_routes.iter().map(|r| r.0).collect())
            .unwrap_or_default();
        for (destination, _) in plan
            .tunnel_routes
            .iter()
            .filter(|r| !before_tunnels.contains(&r.0))
        {
            let system = self
                .nets
                .values()
                .filter_map(NetRecord::system)
                .find(|s| *s.ip() == destination.address());
            if let Some(system) = system {
                out.push(Request::Reach(SocketAddr::V6(system)));
            }
        }
        out.push(Request::Program(plan.clone()));
        out.extend(self.tunnels.router_programmed(self.member));
        self.programmed = Some((plan, owners));
        self.last_program = Some(ms);
        self.program_due = None;
        out
    }

    /// Asks the map to hold this box's network record, if it does not hold exactly that.
    fn write_net(&mut self) -> Vec<Request> {
        let (Some(transit), Some(subnet)) = (self.transit, self.subnet()) else {
            return Vec::new();
        };
        if !self.member || self.writing_net {
            return Vec::new();
        }
        let record = NetRecord::new(subnet, transit.0).and_then(|r| match self.system {
            None => Some(r),
            Some(s) => r.with_system(s),
        });
        let Some(record) = record else {
            return vec![Request::Print(event_line(
                "error",
                &[(
                    "reason",
                    format!("net-transit {} lies in {subnet}", transit.0),
                )],
            ))];
        };
        if self.nets.get(&self.id) == Some(&record) {
            return Vec::new();
        }
        self.writing_net = true;
        self.ask(
            Change::put(bramble_appnet::net_key(&self.id), record.encode()),
            Asked::Net(record),
        )
    }

    /// Asks the map to hold this box's reach record (decision 0025), if it has one to say and
    /// the map does not hold exactly that.
    fn write_reach(&mut self) -> Vec<Request> {
        if !self.member || self.writing_reach {
            return Vec::new();
        }
        let Some(reach) = self.tunnels.reach() else {
            return Vec::new();
        };
        if self.reaches.get(&self.id) == Some(&reach) {
            return Vec::new();
        }
        self.writing_reach = true;
        self.ask(
            Change::put(bramble_appnet::reach_key(&self.id), reach.encode()),
            Asked::Reach(reach),
        )
    }

    fn ask(&mut self, change: Change, why: Asked) -> Vec<Request> {
        let request = self.next_request;
        self.next_request += 1;
        self.asked.insert(request, why);
        vec![Request::Tell(Note::Write {
            asker: Channel::NET,
            request,
            change,
        })]
    }

    fn entries(&mut self, now: Time, entries: &[Entry]) -> Vec<Request> {
        for entry in entries {
            let key = entry.key();
            if self.fronts.entry(entry) {
                continue;
            }
            if let Some(name) = key.strip_prefix(DESIRED_PREFIX) {
                // An app the map wants, and its template: what rule 4 routes to.
                let name = std::str::from_utf8(name).ok().and_then(Name::new);
                let parsed = entry.value().and_then(|v| Deployment::parse(v).ok());
                if let Some(name) = name {
                    self.fronts.desired(
                        name.as_str(),
                        parsed.as_ref().filter(|d| d.name() == name.as_str()),
                    );
                    match parsed {
                        Some(d) if d.name() == name.as_str() => {
                            let wanted = Wanted {
                                template: d.template().id(),
                                replicas: d.replicas(),
                            };
                            self.desired.insert(name, wanted);
                        }
                        _ => {
                            self.desired.remove(&name);
                        }
                    }
                }
            } else if let Some(owner) = bramble_appnet::net_owner(key) {
                match entry.value().map(NetRecord::decode) {
                    Some(Ok(n)) => {
                        self.nets.insert(owner, n);
                    }
                    _ => {
                        self.nets.remove(&owner);
                    }
                }
            } else if let Some(owner) = bramble_appnet::reach_owner(key) {
                match entry.value().map(Reach::decode) {
                    Some(Ok(r)) => {
                        self.reaches.insert(owner, r);
                    }
                    _ => {
                        self.reaches.remove(&owner);
                    }
                }
            } else if let Some((owner, app, replica)) = bramble_appnet::endpoint_of(key) {
                let k = (app, owner, replica);
                match entry.value().map(Endpoint::decode) {
                    Some(Ok(e)) => {
                        self.endpoints.insert(k, e);
                    }
                    _ => {
                        self.endpoints.remove(&k);
                        self.ejected.remove(&k);
                    }
                }
            }
        }
        self.refresh(now)
    }

    fn written(&mut self, now: Time, request: u64, written: bool) -> Vec<Request> {
        let mut out = Vec::new();
        match self.asked.remove(&request) {
            Some(Asked::Net(record)) => {
                self.writing_net = false;
                if written {
                    // The map's entry follows this answer; until it comes, this is what it holds.
                    self.nets.insert(self.id, record);
                    if let (Some(subnet), Some(transit)) = (self.subnet(), self.transit) {
                        out.push(Request::Print(event_line(
                            "appnet-net",
                            &[
                                ("subnet", subnet.to_string()),
                                ("transit", transit.0.to_string()),
                            ],
                        )));
                    }
                } else {
                    out.push(Request::Print(event_line(
                        "error",
                        &[(
                            "reason",
                            "the map refused this box's network record".to_owned(),
                        )],
                    )));
                }
            }
            Some(Asked::Reach(reach)) => {
                self.writing_reach = false;
                if written {
                    let outer: Vec<String> = reach
                        .outer()
                        .iter()
                        .map(|(kind, e)| match kind {
                            bramble_appnet::Outer::Given => format!("given:{e}"),
                            _ => format!("reflexive:{e}"),
                        })
                        .collect();
                    self.reaches.insert(self.id, reach);
                    out.push(Request::Print(event_line(
                        "reach",
                        &[("outer", outer.join(","))],
                    )));
                }
            }
            Some(Asked::Front { command, site }) => out.push(Request::Print(event_line(
                "reply",
                &[
                    ("command", command.to_owned()),
                    ("site", site),
                    ("written", if written { "yes" } else { "no" }.to_owned()),
                ],
            ))),
            Some(Asked::Claim(value)) => {
                let put = value.is_some();
                self.fronts.claim_written(value, written);
                out.push(Request::Print(event_line(
                    if put { "front-claim" } else { "front-unclaim" },
                    &[("written", if written { "yes" } else { "no" }.to_owned())],
                )));
            }
            Some(Asked::Endpoint {
                command,
                app,
                replica,
            }) => out.push(Request::Print(event_line(
                "reply",
                &[
                    ("command", command.to_owned()),
                    ("app", app.to_string()),
                    ("replica", replica.to_string()),
                    ("written", if written { "yes" } else { "no" }.to_owned()),
                ],
            ))),
            None => {}
        }
        out.extend(self.refresh(now));
        out
    }

    /// An owner's `front-set <site> <address>/<length>` or `front-delete <site>`: a site's
    /// service address in the shared map (decision 0030).
    /// `contact <text>` (decision 0059): another place's box, given at run time, kept as config
    /// `contact` keeps one from the boot. The page types it on one of two linked tabs, so that
    /// boxes admitted by one owner key that never met find each other across the link.
    fn contact_command(&mut self, now: Time, words: &[&str]) -> Vec<Request> {
        let reply = |field: (&str, String)| {
            vec![Request::Print(event_line(
                "reply",
                &[("command", "contact".to_owned()), field],
            ))]
        };
        let text = words.get(1..).unwrap_or_default().join(" ");
        let Some(contact) = crate::config::Contact::parse(&text) else {
            let why = "expected `contact <node id>@[<system address>]:<port> via <outer address>`";
            return reply(("refused", why.to_owned()));
        };
        match self.tunnels.set_contact(contact) {
            Err(why) => reply(("refused", why.to_owned())),
            Ok(mut out) => {
                out.push(Request::Reach(SocketAddr::V6(contact.system)));
                out.extend(self.refresh(now));
                out.extend(reply(("contact", contact.node.to_string())));
                out
            }
        }
    }

    fn front_command(&mut self, words: &[&str]) -> Vec<Request> {
        let command = if words.first() == Some(&"front-set") {
            "front-set"
        } else {
            "front-delete"
        };
        let site = words.get(1).map(|s| (*s).to_owned()).unwrap_or_default();
        let refuse = |why: String| {
            vec![Request::Print(event_line(
                "reply",
                &[("command", command.to_owned()), ("refused", why)],
            ))]
        };
        if !self.member {
            return refuse("not a member".to_owned());
        }
        match Fronts::set_command(words) {
            Ok((key, Some(value))) => {
                self.ask(Change::put(key, value), Asked::Front { command, site })
            }
            Ok((key, None)) => self.ask(Change::delete(key), Asked::Front { command, site }),
            Err(why) => refuse(why),
        }
    }

    fn endpoint_command(&mut self, words: &[&str]) -> Vec<Request> {
        let command = if words.first() == Some(&"endpoint-put") {
            "endpoint-put"
        } else {
            "endpoint-delete"
        };
        let refuse = |why: String| {
            vec![Request::Print(event_line(
                "reply",
                &[("command", command.to_owned()), ("refused", why)],
            ))]
        };
        let usage = if command == "endpoint-put" {
            "endpoint-put <app> <replica> <ipv6 address> <port> [http|socket]"
        } else {
            "endpoint-delete <app> <replica>"
        };
        let args = words.get(1..).unwrap_or_default();
        let (Some(app), Some(replica)) = (
            args.first().and_then(|a| Name::new(a)),
            args.get(1).and_then(|r| Name::new(r)),
        ) else {
            return refuse(format!(
                "usage: {usage}; names are DNS labels in lower case"
            ));
        };
        if !self.member {
            return refuse("not a member".to_owned());
        }
        let Some(subnet) = self.subnet() else {
            return refuse("no mesh yet".to_owned());
        };
        if replica.as_str() == bramble_appnet::MANAGED {
            return refuse(format!(
                "{} is the reconciler's replica name",
                bramble_appnet::MANAGED
            ));
        }
        let Some(incarnation) = self.incarnation() else {
            return refuse("this box's incarnation is not known yet".to_owned());
        };
        let key = bramble_appnet::endpoint_key(&self.id, &app, &replica);
        let change = if command == "endpoint-delete" {
            if args.len() != 2 {
                return refuse(format!("usage: {usage}"));
            }
            Change::delete(key)
        } else {
            let kind = match args.get(4) {
                None | Some(&"http") => Kind::Http,
                Some(&"socket") => Kind::Socket,
                Some(_) => return refuse(format!("usage: {usage}")),
            };
            let address: Option<Ipv6Addr> = args.get(2).and_then(|a| a.parse().ok());
            let port: Option<u16> = args.get(3).and_then(|p| p.parse().ok());
            let (Some(address), Some(port)) = (address, port) else {
                return refuse(format!("usage: {usage}"));
            };
            if args.len() > 5 {
                return refuse(format!("usage: {usage}"));
            }
            if !subnet.contains(address) {
                return refuse(format!("{address} is not in this box's subnet {subnet}"));
            }
            let Some(endpoint) = Endpoint::new(kind, address, port, incarnation) else {
                return refuse(format!("{address} port {port} is no endpoint"));
            };
            Change::put(key, endpoint.encode())
        };
        self.ask(
            change,
            Asked::Endpoint {
                command,
                app,
                replica,
            },
        )
    }

    fn status(&self, now: Time) -> Vec<Request> {
        let ms = now.as_millis();
        let live = self
            .endpoints
            .iter()
            .filter(|(k, e)| self.usable(k, e, ms))
            .count();
        let mut fields = vec![("command", "appnet".to_owned())];
        if let Some(subnet) = self.subnet() {
            fields.push(("subnet", subnet.to_string()));
        }
        if let Some(t) = self.transit {
            fields.push(("transit", t.0.to_string()));
        }
        fields.push((
            "routes",
            self.programmed
                .as_ref()
                .map_or(0, |p| p.0.routes.len())
                .to_string(),
        ));
        fields.push(("endpoints", self.endpoints.len().to_string()));
        fields.push(("live", live.to_string()));
        vec![Request::Print(event_line("reply", &fields))]
    }

    /// `overview`: the apps the map wants and the boxes, as this box sees them (decision 0092),
    /// for a host that shows them; `placed`, the boxes the reconciler places an app on. Nothing is
    /// asked of another box.
    pub(crate) fn overview(&self, now: Time, placed: &dyn Fn(&str) -> Vec<NodeId>) -> Request {
        let ms = now.as_millis();
        let some = |items: Vec<String>| match items.is_empty() {
            true => "none".to_owned(),
            false => items.join(","),
        };
        let (mut apps, mut boxes) = (Vec::new(), Vec::new());
        if self.member {
            for (app, wanted) in &self.desired {
                let on: BTreeSet<&NodeId> = self
                    .endpoints
                    .iter()
                    .filter(|((a, ..), e)| a == app && e.kind() == Kind::Http)
                    .filter(|(k, e)| self.usable(k, e, ms))
                    .map(|((_, owner, _), _)| owner)
                    .collect();
                let list = |nodes: Vec<String>| nodes.join("+");
                let on = list(on.into_iter().map(NodeId::to_string).collect());
                let placed = placed(app.as_str());
                let placed = list(placed.iter().map(NodeId::to_string).collect());
                let label = self.localhost_label(app);
                apps.push(format!(
                    "{app}/{}/{}/{on}/{placed}",
                    label.as_deref().unwrap_or("-"),
                    wanted.replicas,
                ));
            }
            let others = self.members.iter().filter(|m| **m != self.id);
            for node in std::iter::once(&self.id).chain(others) {
                let state = match self.health.get(node) {
                    _ if *node == self.id => "up",
                    Some(Health::Up) => "up",
                    Some(Health::Suspect) => "suspect",
                    _ => "down",
                };
                let reserve = match self.fronts.in_reserve(node) {
                    true => "/reserve",
                    false => "",
                };
                let name = match self.fronts.name_of(node) {
                    Some(name) => format!("/name={}", item_text(name.as_bytes())),
                    None => String::new(),
                };
                boxes.push(format!("{node}/{state}{reserve}{name}"));
            }
        }
        Request::Print(event_line(
            "reply",
            &[
                ("command", "overview".to_owned()),
                ("boxes", some(boxes)),
                ("apps", some(apps)),
            ],
        ))
    }
}

impl Consumer for Net {
    fn channel(&self) -> Channel {
        Channel::NET
    }

    fn prefix(&self) -> &'static [u8] {
        PREFIX
    }

    fn words(&self) -> &'static [&'static str] {
        &[
            "endpoint-put",
            "endpoint-delete",
            "appnet",
            "front",
            "front-set",
            "front-delete",
            "contact",
        ]
    }

    fn command(
        &mut self,
        now: Time,
        words: &[&str],
        _random: &mut dyn FnMut(&mut [u8]),
    ) -> Vec<Request> {
        match words.first() {
            Some(&"appnet") => self.status(now),
            Some(&"front") => {
                let mut fields = vec![("command", "front".to_owned())];
                fields.extend(self.fronts.status());
                vec![Request::Print(event_line("reply", &fields))]
            }
            Some(&("front-set" | "front-delete")) => self.front_command(words),
            Some(&"contact") => self.contact_command(now, words),
            _ => self.endpoint_command(words),
        }
    }

    /// Nothing travels on this consumer's channel.
    fn link_up(&mut self, _now: Time, _peer: NodeId) -> Vec<Request> {
        Vec::new()
    }

    fn link_down(&mut self, _now: Time, _peer: NodeId) -> Vec<Request> {
        Vec::new()
    }

    fn message(&mut self, _now: Time, _peer: NodeId, _bytes: Vec<u8>) -> Vec<Request> {
        Vec::new()
    }

    fn hear(&mut self, now: Time, note: &Note) -> Vec<Request> {
        match note {
            Note::Mesh(mesh) => {
                self.mesh = Some(*mesh);
                self.refresh(now)
            }
            Note::Members(members) => {
                self.members = members.iter().copied().collect();
                self.told = true;
                self.member = self.members.contains(&self.id);
                self.refresh(now)
            }
            Note::Health(node, health) => {
                self.health.insert(*node, *health);
                self.refresh(now)
            }
            Note::Incarnation(node, incarnation) => {
                self.incarnations.insert(*node, *incarnation);
                self.refresh(now)
            }
            Note::Entries(entries) => self.entries(now, entries),
            Note::Written {
                asker,
                request,
                written,
            } if *asker == Channel::NET => self.written(now, *request, *written),
            _ => Vec::new(),
        }
    }

    fn tick(&mut self, now: Time) -> Vec<Request> {
        if self.program_due.is_some_and(|due| due <= now.as_millis()) {
            self.program_due = None;
            self.last_program = None;
        }
        let out = self.tunnels.tick(now);
        self.after_tunnels(now, out)
    }

    fn next_deadline(&self) -> Option<Time> {
        let eject = self.ejected.values().min().copied();
        let tunnels = self.tunnels.next_deadline().map(|t| t.as_millis());
        let front = self.fronts.next_deadline();
        [self.program_due, eject, tunnels, front]
            .into_iter()
            .flatten()
            .min()
            .map(Time::from_millis)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use bramble_keys::SecretKey;

    fn id(n: u8) -> NodeId {
        SecretKey::from_bytes(&[n; 32]).node_id()
    }

    fn mesh() -> MeshId {
        MeshId::from_bytes([7; 32])
    }

    fn transit(n: u8) -> Ipv6Addr {
        format!("fd00:1a::1:{n}").parse().unwrap()
    }

    fn t(ms: u64) -> Time {
        Time::from_millis(ms)
    }

    /// The entry the map holds once `writer` (its owner) wrote `value` under `key`, made by a
    /// replica of the writer's own, as the map makes it.
    fn entry(key: Vec<u8>, value: Option<Vec<u8>>, writer: NodeId) -> Entry {
        let zero = bramble_state::Time::from_millis(0);
        let (mut replica, _) = bramble_state::Replica::boot(
            bramble_state::Config::default(),
            writer,
            Vec::<(Vec<u8>, Vec<u8>)>::new(),
            zero,
        )
        .unwrap();
        replica.handle(zero, bramble_state::Input::Members(vec![writer]));
        let change = match value {
            Some(v) => Change::put(key.clone(), v),
            None => Change::delete(key.clone()),
        };
        replica.handle(
            zero,
            bramble_state::Input::Write {
                changes: vec![change],
                wall: bramble_state::Wall::NONE,
            },
        );
        replica.entries().find(|e| e.key() == key).unwrap().clone()
    }

    /// The map's entries for `n`'s network and its endpoints of `app`.
    fn net_entry(n: u8) -> Entry {
        let owner = id(n);
        let record = NetRecord::new(box_subnet(mesh().as_bytes(), &owner), transit(n)).unwrap();
        entry(
            bramble_appnet::net_key(&owner),
            Some(record.encode()),
            owner,
        )
    }

    fn ep_entry(n: u8, app: &str, replica: &str, host: u32) -> Entry {
        let owner = id(n);
        let address = box_subnet(mesh().as_bytes(), &owner).host(host).unwrap();
        let e = Endpoint::new(Kind::Http, address, 80, 1).unwrap();
        let key = bramble_appnet::endpoint_key(
            &owner,
            &Name::new(app).unwrap(),
            &Name::new(replica).unwrap(),
        );
        entry(key, Some(e.encode()), owner)
    }

    /// Box `n`'s reconciler endpoint of `app`, naming `template`, written in `incarnation`.
    fn managed_entry(n: u8, app: &str, template: TemplateId, incarnation: u64) -> Entry {
        let owner = id(n);
        let address = box_subnet(mesh().as_bytes(), &owner)
            .host(0x1_0000)
            .unwrap();
        let e = Endpoint::new(Kind::Http, address, 80, incarnation)
            .unwrap()
            .with_template(*template.as_bytes());
        let key = bramble_appnet::endpoint_key(
            &owner,
            &Name::new(app).unwrap(),
            &Name::new(bramble_appnet::MANAGED).unwrap(),
        );
        entry(key, Some(e.encode()), owner)
    }

    /// A Deployment of `app` whose image is `image`, as the map holds it, and its template.
    fn desired_entry(app: &str, image: &str) -> (Entry, TemplateId) {
        let text = format!(
            r#"{{"apiVersion":"apps/v1","kind":"Deployment","metadata":{{"name":"{app}"}},
            "spec":{{"replicas":2,"selector":{{"matchLabels":{{"app":"{app}"}}}},
            "template":{{"metadata":{{"labels":{{"app":"{app}"}}}},"spec":{{"containers":
            [{{"name":"main","image":"{image}","ports":[{{"containerPort":80}}]}}]}}}}}}}}"#
        );
        let template = Deployment::parse(text.as_bytes()).unwrap().template().id();
        let e = entry(
            bramble_apps::desired_key(app),
            Some(text.into_bytes()),
            id(1),
        );
        (e, template)
    }

    fn lines(requests: &[Request], kind: &str) -> Vec<String> {
        requests
            .iter()
            .filter_map(|r| match r {
                Request::Print(l) if l.starts_with(kind) => Some(l.clone()),
                _ => None,
            })
            .collect()
    }

    fn programs(requests: &[Request]) -> Vec<RouterPlan> {
        requests
            .iter()
            .filter_map(|r| match r {
                Request::Program(p) => Some(p.clone()),
                _ => None,
            })
            .collect()
    }

    /// Box 1 of three, a member, knowing the mesh and every box up, its router programmed long ago.
    fn three() -> Net {
        let mut net = three_now();
        net.last_program = None;
        net
    }

    /// The same, its router programmed at 0 ms.
    fn three_now() -> Net {
        let mut net = Net::new(id(1), Some((transit(1), 64)));
        net.hear(t(0), &Note::Mesh(mesh()));
        net.hear(t(0), &Note::Members(vec![id(1), id(2), id(3)]));
        for n in [2, 3] {
            net.hear(t(0), &Note::Health(id(n), Health::Up));
        }
        for n in [1, 2, 3] {
            net.hear(t(0), &Note::Incarnation(id(n), 1));
        }
        net
    }

    /// A box that has the way to the replicas of `web` on so many others, one or two: `web-1`, `web-2`.
    pub(crate) fn with_web(replicas: u8) -> Net {
        let mut net = three();
        let entries = (1..=replicas).flat_map(|n| {
            let replica = format!("web-{n}");
            [net_entry(n + 1), ep_entry(n + 1, "web", &replica, 0x100)]
        });
        net.hear(t(0), &Note::Entries(entries.collect()));
        net
    }

    #[test]
    fn a_box_with_a_way_out_has_its_router_before_it_is_a_member() {
        // A box in no mesh has no router to program, unless it goes out through its uplink: a
        // box that joins by a code meets at its relay before it is a member (decision 0090).
        let no_mesh = Note::Members(Vec::new());
        let mut alone = Net::new(id(1), Some((transit(1), 64)));
        assert!(programs(&alone.hear(t(0), &no_mesh)).is_empty());
        let mut out = Net::new(id(1), Some((transit(1), 64))).with_way_out(true);
        // As soon as the node has said that it is in none, and not before.
        assert_eq!(out.plan(), None);
        let plan = programs(&out.hear(t(0), &no_mesh)).pop().expect("a router");
        assert_eq!(plan.transit, (transit(1), 64));
        assert_eq!(plan.segment, None);
        assert!(plan.routes.is_empty() && plan.tunnel_routes.is_empty());
        // Without the link between boxes it cannot say.
        let mut unlinked = Net::new(id(1), None).with_way_out(true);
        assert!(programs(&unlinked.hear(t(0), &no_mesh)).is_empty());
    }

    #[test]
    fn a_member_with_a_way_out_has_one_router_from_its_start() {
        let mut net = Net::new(id(1), Some((transit(1), 64))).with_way_out(true);
        // Whatever comes before the members makes no router that the next instant replaces.
        let mut all = net.hear(t(0), &Note::Entries(vec![net_entry(1), net_entry(2)]));
        all.extend(net.hear(t(0), &Note::Mesh(mesh())));
        assert!(programs(&all).is_empty());
        all.extend(net.hear(t(0), &Note::Members(vec![id(1), id(2)])));
        for n in [1, 2] {
            all.extend(net.hear(t(0), &Note::Incarnation(id(n), 1)));
        }
        all.extend(net.hear(t(300), &Note::Health(id(2), Health::Up)));
        all.extend(net.tick(t(PROGRAM_GAP)));
        all.extend(net.tick(t(10 * PROGRAM_GAP)));
        let segment = box_subnet(mesh().as_bytes(), &id(1)).host(1).unwrap();
        let plans = programs(&all);
        assert!(!plans.is_empty());
        for plan in plans {
            assert_eq!(plan.segment, Some((segment, 96)));
        }
    }

    #[test]
    fn a_box_that_joins_or_leaves_has_its_other_router_at_once() {
        let mut net = Net::new(id(1), Some((transit(1), 64))).with_way_out(true);
        assert_eq!(
            programs(&net.hear(t(0), &Note::Members(Vec::new()))).len(),
            1
        );
        // Entered 20 ms after its start: no gap to wait out, one program.
        let mut out = net.hear(t(20), &Note::Mesh(mesh()));
        assert!(programs(&out).is_empty(), "not a member yet");
        out.extend(net.hear(t(20), &Note::Members(vec![id(1)])));
        let plans = programs(&out);
        assert_eq!(plans.len(), 1);
        assert!(plans[0].segment.is_some());
        assert!(programs(&net.tick(t(PROGRAM_GAP))).is_empty());
        // Out of the mesh again: the segment goes as soon as it came.
        let plans = programs(&net.hear(t(600), &Note::Members(Vec::new())));
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].segment, None);
    }

    #[test]
    fn a_member_publishes_its_network_once() {
        let mut net = Net::new(id(1), Some((transit(1), 64)));
        assert!(
            net.hear(t(0), &Note::Mesh(mesh())).is_empty(),
            "not a member yet"
        );
        let out = net.hear(t(0), &Note::Members(vec![id(1)]));
        let Some(Request::Tell(Note::Write {
            change, request, ..
        })) = out.first()
        else {
            panic!("no write: {out:?}");
        };
        assert_eq!(change.key(), bramble_appnet::net_key(&id(1)));
        let request = *request;
        // While the write is with the map, no second one.
        assert!(
            net.hear(t(1), &Note::Members(vec![id(1)]))
                .iter()
                .all(|r| !matches!(r, Request::Tell(_)))
        );
        let out = net.hear(
            t(2),
            &Note::Written {
                asker: Channel::NET,
                request,
                written: true,
            },
        );
        assert_eq!(lines(&out, "appnet-net").len(), 1);
        // The map now holds it: nothing more to write.
        let out = net.hear(t(3), &Note::Entries(vec![net_entry(1)]));
        assert!(out.iter().all(|r| !matches!(r, Request::Tell(_))));
    }

    #[test]
    fn routes_follow_the_members_their_networks_and_their_health() {
        let mut net = three();
        // Programmed at once when it became a member, with no route yet.
        assert_eq!(net.programmed.as_ref().map(|p| p.0.routes.len()), Some(0));
        let out = net.hear(
            t(1_000),
            &Note::Entries(vec![net_entry(1), net_entry(2), net_entry(3)]),
        );
        let plan = programs(&out).pop().expect("programmed");
        assert_eq!(plan.routes.len(), 2);
        assert_eq!(lines(&out, "route-added").len(), 2);
        let own = box_subnet(mesh().as_bytes(), &id(1));
        assert_eq!(plan.segment, Some((own.host(1).unwrap(), 96)));
        assert_eq!(plan.transit, (transit(1), 64));
        for (dst, via) in &plan.routes {
            assert!(*via == transit(2) || *via == transit(3));
            assert!(!dst.overlaps(&own));
        }
        // Box 3 seen down: its route goes, after the gap.
        let out = net.hear(t(1_100), &Note::Health(id(3), Health::Down));
        assert!(programs(&out).is_empty(), "within the gap");
        assert_eq!(net.next_deadline(), Some(t(1_500)));
        let out = net.tick(t(1_500));
        let plan = programs(&out).pop().expect("programmed after the gap");
        assert_eq!(
            plan.routes,
            vec![(box_subnet(mesh().as_bytes(), &id(2)), transit(2))]
        );
        assert_eq!(lines(&out, "route-removed").len(), 1);
        // Suspect is not down: still routed. Up again: back.
        let out = net.hear(t(2_000), &Note::Health(id(3), Health::Up));
        assert_eq!(programs(&out).pop().unwrap().routes.len(), 2);
        // The same table again is no program at all.
        assert!(programs(&net.hear(t(3_000), &Note::Health(id(2), Health::Suspect))).is_empty());
    }

    #[test]
    fn replicas_are_taken_in_turn_and_dead_ones_are_skipped() {
        let mut net = three();
        net.hear(
            t(10),
            &Note::Entries(vec![
                net_entry(1),
                net_entry(2),
                net_entry(3),
                ep_entry(2, "web", "web-1", 0x100),
                ep_entry(3, "web", "web-2", 0x100),
                ep_entry(3, "db", "db-1", 0x101),
            ]),
        );
        let web = Name::new("web").unwrap();
        let picks: Vec<NodeId> = (0..6)
            .map(|_| net.pick(t(20), &web, &[]).unwrap().owner)
            .collect();
        let (a, b) = (picks[0], picks[1]);
        assert_ne!(a, b);
        assert_eq!(picks, vec![a, b, a, b, a, b], "in turn");
        // A replica that failed is left out for EJECT_MS, then taken again.
        let out = net.eject(
            t(30),
            &web,
            a,
            &if a == id(2) {
                Name::new("web-1")
            } else {
                Name::new("web-2")
            }
            .unwrap(),
        );
        assert_eq!(lines(&out, "endpoint-live").len(), 1);
        assert!((0..4).all(|_| net.pick(t(40), &web, &[]).unwrap().owner == b));
        let out = net.tick(t(30 + EJECT_MS));
        assert_eq!(lines(&out, "endpoint-live").len(), 1);
        let both: BTreeSet<NodeId> = (0..2)
            .map(|_| net.pick(t(30 + EJECT_MS), &web, &[]).unwrap().owner)
            .collect();
        assert_eq!(both.len(), 2);
        // A box that is not up has no live replica.
        net.hear(t(10_000), &Note::Health(id(3), Health::Suspect));
        assert!((0..3).all(|_| net.pick(t(10_000), &web, &[]).unwrap().owner == id(2)));
        // Tried replicas are left out: none left.
        let tried = vec![(id(2), Name::new("web-1").unwrap())];
        assert_eq!(net.pick(t(10_000), &web, &tried), None);
        assert!(net.knows(&web));
        assert!(!net.knows(&Name::new("nope").unwrap()));
    }

    #[test]
    fn a_replica_of_another_box_is_live_once_there_is_a_way_to_it() {
        let mut net = three_now();
        let web = Name::new("web").unwrap();
        // The other box's records arrive within the gap of the last program: no way there yet.
        let entries = vec![net_entry(2), ep_entry(2, "web", "web-1", 0x100)];
        let out = net.hear(t(100), &Note::Entries(entries));
        assert!(programs(&out).is_empty());
        let said = lines(&out, "endpoint-live").concat();
        assert!(said.contains("live=no") && said.contains("reason=no-route"));
        assert_eq!(net.pick(t(100), &web, &[]), None);
        // The router has the route: live in that instant, and said.
        let out = net.tick(t(PROGRAM_GAP));
        assert_eq!(programs(&out).len(), 1);
        assert!(lines(&out, "endpoint-live").concat().contains("live=yes"));
        assert_eq!(net.pick(t(PROGRAM_GAP), &web, &[]).unwrap().owner, id(2));
    }

    #[test]
    fn the_only_replica_is_asked_again_though_it_failed() {
        let mut net = three();
        let (web, one) = (Name::new("web").unwrap(), Name::new("web-1").unwrap());
        let entries = vec![net_entry(2), ep_entry(2, "web", "web-1", 0x100)];
        net.hear(t(1_000), &Note::Entries(entries));
        net.eject(t(1_010), &web, id(2), &one);
        // Not within the request that it failed, but for the next.
        assert_eq!(net.pick(t(1_010), &web, &[(id(2), one)]), None);
        assert_eq!(net.pick(t(1_020), &web, &[]).unwrap().owner, id(2));
        // Another takes every request while it is left out.
        let entries = vec![net_entry(3), ep_entry(3, "web", "web-2", 0x100)];
        net.hear(t(2_000), &Note::Entries(entries));
        assert!((0..4).all(|_| net.pick(t(2_000), &web, &[]).unwrap().owner == id(3)));
        // A request the other could not answer is not sent on to one that failed.
        let tried = [(id(3), Name::new("web-2").unwrap())];
        assert_eq!(net.pick(t(2_000), &web, &tried), None);
    }

    /// Box `n`'s facts, stating `site` if any.
    fn facts_entry(n: u8, site: Option<&str>) -> Entry {
        let mut f = bramble_facts::Facts::new();
        if let Some(s) = site {
            f = f.with_site(bramble_facts::Site::new(s).unwrap());
        }
        entry(bramble_facts::key(&id(n)), Some(f.encode()), id(n))
    }

    /// Box 1 at `home`, with boxes 2 and 4 at home and 3 and 5 at the cabin, each running a
    /// replica of `web`.
    fn two_sites() -> Net {
        let mut net = Net::new(id(1), Some((transit(1), 64))).with_front(None, Some("home"));
        net.hear(t(0), &Note::Mesh(mesh()));
        net.hear(t(0), &Note::Members((1..=5).map(id).collect()));
        for n in 2..=5 {
            net.hear(t(0), &Note::Health(id(n), Health::Up));
        }
        for n in 1..=5 {
            net.hear(t(0), &Note::Incarnation(id(n), 1));
        }
        let mut entries = Vec::new();
        for n in 1..=5u8 {
            entries.push(net_entry(n));
            entries.push(facts_entry(
                n,
                Some(if n % 2 == 0 { "home" } else { "cabin" }),
            ));
        }
        entries[1] = facts_entry(1, Some("home"));
        for n in 2..=5u8 {
            entries.push(ep_entry(n, "web", &format!("web-{n}"), 0x100));
        }
        // Its router was programmed long ago: the routes are there at once.
        net.last_program = None;
        net.hear(t(10), &Note::Entries(entries));
        net
    }

    #[test]
    fn a_replica_at_this_site_is_preferred_and_shared_in_turn() {
        let mut net = two_sites();
        let web = Name::new("web").unwrap();
        let home: BTreeSet<NodeId> = [id(2), id(4)].into();
        // Both replicas at home, in turn; none at the cabin.
        let picks: Vec<NodeId> = (0..6)
            .map(|_| net.pick(t(20), &web, &[]).unwrap().owner)
            .collect();
        assert!(picks.iter().all(|p| home.contains(p)), "{picks:?}");
        assert_eq!(picks[0..2], picks[2..4]);
        assert_ne!(picks[0], picks[1]);
        // A retry goes to the other replica at home, then to the cabin.
        let first = net.pick(t(20), &web, &[]).unwrap();
        let tried = vec![(first.owner, first.replica.clone())];
        let second = net.pick(t(20), &web, &tried).unwrap();
        assert!(home.contains(&second.owner) && second.owner != first.owner);
        let tried = vec![(first.owner, first.replica), (second.owner, second.replica)];
        let third = net.pick(t(20), &web, &tried).unwrap();
        assert!([id(3), id(5)].contains(&third.owner));
        // One home replica failed here: the other takes every request, the cabin none.
        let out = net.eject(t(30), &web, id(2), &Name::new("web-2").unwrap());
        assert_eq!(lines(&out, "endpoint-live").len(), 1);
        assert!((0..4).all(|_| net.pick(t(40), &web, &[]).unwrap().owner == id(4)));
        // No box at home up: the cabin's replicas, in turn.
        net.hear(t(50), &Note::Health(id(4), Health::Suspect));
        let picks: BTreeSet<NodeId> = (0..4)
            .map(|_| net.pick(t(50), &web, &[]).unwrap().owner)
            .collect();
        assert_eq!(picks, [id(3), id(5)].into());
        // Home's box back: home again.
        net.hear(t(60), &Note::Health(id(4), Health::Up));
        assert!((0..2).all(|_| net.pick(t(60), &web, &[]).unwrap().owner == id(4)));
    }

    #[test]
    fn with_no_site_labels_every_replica_is_taken_in_turn() {
        let mut net = Net::new(id(1), Some((transit(1), 64))).with_front(None, None);
        net.hear(t(0), &Note::Mesh(mesh()));
        net.hear(t(0), &Note::Members((1..=3).map(id).collect()));
        for n in 1..=3 {
            net.hear(t(0), &Note::Health(id(n), Health::Up));
            net.hear(t(0), &Note::Incarnation(id(n), 1));
        }
        let mut entries = Vec::new();
        for n in 1..=3u8 {
            entries.push(net_entry(n));
            entries.push(facts_entry(n, None));
        }
        entries.push(ep_entry(2, "web", "web-1", 0x100));
        entries.push(ep_entry(3, "web", "web-2", 0x100));
        // Its router was programmed long ago: the routes are there at once.
        net.last_program = None;
        net.hear(t(10), &Note::Entries(entries));
        let web = Name::new("web").unwrap();
        let picks: BTreeSet<NodeId> = (0..4)
            .map(|_| net.pick(t(20), &web, &[]).unwrap().owner)
            .collect();
        assert_eq!(picks, [id(2), id(3)].into());
    }

    #[test]
    fn an_endpoint_outside_its_owners_subnet_is_never_live() {
        let mut net = three();
        // Box 2 publishes an address in box 3's subnet.
        let owner = id(2);
        let address = box_subnet(mesh().as_bytes(), &id(3)).host(5).unwrap();
        let e = Endpoint::new(Kind::Http, address, 80, 1).unwrap();
        let key = bramble_appnet::endpoint_key(
            &owner,
            &Name::new("web").unwrap(),
            &Name::new("evil").unwrap(),
        );
        let out = net.hear(
            t(10),
            &Note::Entries(vec![
                net_entry(2),
                net_entry(3),
                entry(key, Some(e.encode()), owner),
            ]),
        );
        assert!(
            lines(&out, "endpoint-live")
                .iter()
                .any(|l| l.contains("outside-its-subnet"))
        );
        assert_eq!(net.pick(t(20), &Name::new("web").unwrap(), &[]), None);
    }

    #[test]
    fn a_record_from_an_earlier_boot_is_never_live() {
        let mut net = three();
        net.hear(
            t(10),
            &Note::Entries(vec![
                net_entry(1),
                net_entry(2),
                net_entry(3),
                ep_entry(2, "web", "web-1", 0x100),
            ]),
        );
        let web = Name::new("web").unwrap();
        assert!(net.pick(t(20), &web, &[]).is_some());
        // Box 2 booted again: its record names a replica gone with the boot before.
        let out = net.hear(t(30), &Note::Incarnation(id(2), 2));
        assert!(
            lines(&out, "endpoint-live")
                .iter()
                .any(|l| l.contains("other-incarnation"))
        );
        assert_eq!(net.pick(t(40), &web, &[]), None);
        assert!(net.knows(&web), "still named: 503, not 404");
    }

    #[test]
    fn the_reconcilers_endpoints_follow_the_desired_template() {
        let mut net = three();
        let (v1, t1) = desired_entry("web", "pages:1");
        let (v2, t2) = desired_entry("web", "pages:2");
        let site = Name::new("web").unwrap();
        // Box 2 and box 3 run version 1, which the map does not want yet: their endpoints do
        // not count, and the app is unknown.
        net.hear(
            t(10),
            &Note::Entries(vec![
                net_entry(1),
                net_entry(2),
                net_entry(3),
                managed_entry(2, "web", t1, 1),
                managed_entry(3, "web", t1, 1),
            ]),
        );
        assert!(!net.knows(&site));
        assert_eq!(net.pick(t(10), &site, &[]), None);
        let owners = |net: &mut Net| -> BTreeSet<NodeId> {
            (0..4)
                .filter_map(|_| net.pick(t(20), &site, &[]).map(|p| p.owner))
                .collect()
        };
        net.hear(t(11), &Note::Entries(vec![v1]));
        assert!(net.knows(&site));
        assert_eq!(owners(&mut net), BTreeSet::from([id(2), id(3)]));
        // Version 2 wanted: until a replica of it is ready, version 1 takes every request.
        net.hear(t(13), &Note::Entries(vec![v2]));
        assert_eq!(owners(&mut net), BTreeSet::from([id(2), id(3)]));
        // Box 2's new replica is ready: only it, until box 3's is.
        net.hear(t(14), &Note::Entries(vec![managed_entry(2, "web", t2, 1)]));
        assert_eq!(owners(&mut net), BTreeSet::from([id(2)]));
        net.hear(t(15), &Note::Entries(vec![managed_entry(3, "web", t2, 1)]));
        assert_eq!(owners(&mut net), BTreeSet::from([id(2), id(3)]));
        // The app deleted: nothing is live and the app is unknown, whatever records are left.
        let gone = entry(bramble_apps::desired_key("web"), None, id(1));
        net.hear(t(16), &Note::Entries(vec![gone]));
        assert!(!net.knows(&site));
        assert_eq!(net.pick(t(16), &site, &[]), None);
    }

    #[test]
    fn endpoint_commands_are_checked_before_they_are_written() {
        let mut net = three();
        let subnet = box_subnet(mesh().as_bytes(), &id(1));
        let inside = subnet.host(0x100).unwrap();
        let mut random = |_: &mut [u8]| {};
        let out = net.command(
            t(1),
            &["endpoint-put", "web", "web-1", &inside.to_string(), "80"],
            &mut random,
        );
        assert!(
            matches!(out.first(), Some(Request::Tell(Note::Write { .. }))),
            "{out:?}"
        );
        for bad in [
            vec!["endpoint-put", "Web", "web-1", "fd00::1", "80"],
            vec!["endpoint-put", "web", "web-1", "fd00::1", "80"],
            vec!["endpoint-put", "web", "web-1", "x", "80"],
            vec!["endpoint-put", "web", "web-1", &inside.to_string(), "0"],
            vec!["endpoint-put", "web", "managed", &inside.to_string(), "80"],
            vec!["endpoint-delete", "web"],
        ] {
            let out = net.command(t(1), &bad, &mut random);
            assert!(
                lines(&out, "reply").iter().all(|l| l.contains("refused=")),
                "{bad:?}: {out:?}"
            );
        }
        let out = net.command(t(1), &["endpoint-delete", "web", "web-1"], &mut random);
        assert!(matches!(
            out.first(),
            Some(Request::Tell(Note::Write { .. }))
        ));
    }
}
