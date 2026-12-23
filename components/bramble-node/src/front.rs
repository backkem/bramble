//! Whether this box holds its site's front (decisions 0023 and 0030), and what that front is.
//! Part of the app network ([`crate::net`]), which hands it the mesh, the members, their health
//! and the shared map's entries; it asks the fabric for the front through `bramble:node/fabric`
//! (`Request::Front`) and follows what the front says it holds.
//!
//! - **Who may.** A member whose node facts carry the front field (`bramble-facts`, tag 2): this
//!   box when its config sets `front`, the relay target. Its site is its site label; boxes that
//!   state none are one site.
//! - **Who holds it** (decision 0035): [`bramble_appnet::front_holder`] over the site's boxes
//!   that may, from this box's view: of those `up` (this box counting as `up`), the ones not in
//!   reserve if any is, else the ones in reserve; of those, the one whose **front claim** is
//!   oldest, else the first in the ranking. A claim is a box's owned key `front` in the map,
//!   live while it names its owner's incarnation as gossip knows it now. Every box decides alone;
//!   nothing is elected and no message is added: the claims ride the map.
//! - **Claims.** This box writes its claim when it asks the fabric for its front and holds no
//!   live claim, and deletes any claim of its own when it holds no front. So the holder keeps the
//!   front while it is up: a box that comes back finds a live claim and leaves the front where it
//!   is, two boxes that both took the front while they could not hear each other (a cable pulled
//!   inside a site) settle on the one that took it first, and a box in reserve lets go as soon as
//!   a box of its site that is not in reserve is up.
//! - **When this box may take it.** A box that has just become a member (at boot, or when it
//!   joins) sees every other member `down` until it hears it. It does not take its site's front
//!   until it has seen every other box of its site that may hold it `up` once since, or until
//!   [`SETTLE_MS`] (gossip's `suspect`) has passed: so a box that boots does not take the front
//!   from a holder it has not heard yet. Nor does it take a front it does not hold while a box of
//!   its site that may hold it has been `up` in its view for less than [`CLAIM_WAIT_MS`]: the
//!   time for that box's claim to reach this box's map by repair, after the link came up.
//! - **What the front is.** The site's service address (the shared key `front/<site>`), the
//!   front's MAC (derived from the mesh and the site), this box's relay target, and the LAN
//!   names of every app the map wants whose first port is TCP: an app's stated name or its own
//!   ([`bramble_apps::Deployment::lan_name`]). Two apps with one LAN name: the app whose name
//!   sorts first has it. A site with no service address has no front.
//!
//! Events: `front-holder` (`site`, `node`, or `node=none`: who holds this box's site's front, in
//! this box's view, when that changes), `front-take` and `front-change` (`site`, `address`,
//! `mac`, `names`: this box asks the fabric for its front), `front-release` (`site`, `holder`:
//! this box removes its front), `front-named` (`app`, `name`: the name the front holds for an
//! app, from the front itself), `front-failed` (`reason`: the fabric refused), `front-claim` and
//! `front-unclaim` (`written`: the map took this box's claim, or its deletion).

use std::collections::{BTreeMap, BTreeSet};
use std::net::{Ipv4Addr, SocketAddrV4};

use bramble_access::hook::MeshId;
use bramble_appnet::{
    Candidate, FrontClaim, ServiceAddress, claim_key, claim_owner, front_holder, front_key,
    front_mac, front_site,
};
use bramble_apps::{Deployment, Protocol};
use bramble_facts::Facts;
use bramble_gossip::Health;
use bramble_keys::NodeId;
use bramble_state::Entry;

use crate::consumer::Request;
use crate::lines::event_line;

/// How long a box that has just become a member waits before it takes its site's front, if it
/// has not heard every other box of its site that may hold it, in ms: gossip's `suspect`, the
/// time in which a live holder is heard.
pub const SETTLE_MS: u64 = 5_000;

/// How long a box of the site must have been `up` in this box's view before this box takes a
/// front it does not hold, in ms: time for that box's front claim to arrive by the map's repair
/// once the link is up (a few round trips on a LAN, a few across sites).
pub const CLAIM_WAIT_MS: u64 = 2_000;

/// The box's front as the node asks the fabric for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontPlan {
    /// The site's service address.
    pub address: Ipv4Addr,
    /// The LAN's prefix length.
    pub length: u8,
    /// The front's MAC.
    pub mac: [u8; 6],
    /// Where it passes each connection: this box's layer 7 router.
    pub relay: SocketAddrV4,
    /// The LAN names it answers, in ascending order.
    pub names: Vec<String>,
}

/// A site's label as text in event lines: `-` for the boxes that state none.
fn site_text(site: &[u8]) -> String {
    if site.is_empty() {
        "-".to_owned()
    } else {
        String::from_utf8_lossy(site).into_owned()
    }
}

fn mac_text(m: &[u8; 6]) -> String {
    m.iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// This box's side of its site's front.
pub(crate) struct Fronts {
    id: NodeId,
    /// Where this box's front relays to: set if the box may hold its site's front.
    relay: Option<SocketAddrV4>,
    /// This box's site label's bytes; empty if it states none.
    site: Vec<u8>,
    /// Every box's facts, as the map holds them.
    facts: BTreeMap<NodeId, Facts>,
    /// Every site's service address, by site.
    addresses: BTreeMap<Vec<u8>, ServiceAddress>,
    /// The LAN name of every app the map wants with an HTTP endpoint, by app.
    lan: BTreeMap<String, String>,
    /// When this box became a member in this boot, in ms.
    member_since: Option<u64>,
    /// The end of its settle time, until this box has decided once after it.
    settle_until: Option<u64>,
    /// The members seen `up` since then.
    heard: BTreeSet<NodeId>,
    /// What this box last asked the fabric for; `None` before it asked anything.
    asked: Option<Option<FrontPlan>>,
    /// Who holds the site's front, as last printed.
    holder: Option<Option<NodeId>>,
    /// The names the front holds, by the LAN name it was asked for.
    held: BTreeMap<String, String>,
    /// Every box's front claim the map holds, with the counter of its version (lower is older).
    claims: BTreeMap<NodeId, (FrontClaim, u64)>,
    /// A write of this box's claim (or its deletion) is with the map.
    claiming: bool,
    /// Since when each member has been `up` in this box's view, in ms.
    up_since: BTreeMap<NodeId, u64>,
    /// When the last of the site's boxes that came up has been up for [`CLAIM_WAIT_MS`], while
    /// that keeps this box from taking the front.
    claim_wait_until: Option<u64>,
}

/// What the app network knows that the front's rule reads.
pub(crate) struct View<'a> {
    pub(crate) now_ms: u64,
    pub(crate) mesh: Option<&'a MeshId>,
    pub(crate) member: bool,
    pub(crate) members: &'a BTreeSet<NodeId>,
    pub(crate) health: &'a BTreeMap<NodeId, Health>,
    /// Every member's incarnation as gossip knows it now, this box's own among them.
    pub(crate) incarnations: &'a BTreeMap<NodeId, u64>,
}

impl Fronts {
    /// This box's side: `relay` if it may hold its site's front, `site` its label if it states
    /// one.
    pub(crate) fn new(id: NodeId, relay: Option<SocketAddrV4>, site: Option<&str>) -> Fronts {
        Fronts {
            id,
            relay,
            site: site.map(|s| s.as_bytes().to_vec()).unwrap_or_default(),
            facts: BTreeMap::new(),
            addresses: BTreeMap::new(),
            lan: BTreeMap::new(),
            member_since: None,
            settle_until: None,
            heard: BTreeSet::new(),
            asked: None,
            holder: None,
            held: BTreeMap::new(),
            claims: BTreeMap::new(),
            claiming: false,
            up_since: BTreeMap::new(),
            claim_wait_until: None,
        }
    }

    /// Takes what an entry of the map says, if it is the front's to read: facts, a service
    /// address, desired state. Returns whether it was.
    pub(crate) fn entry(&mut self, entry: &Entry) -> bool {
        let key = entry.key();
        if let Some(owner) = bramble_facts::owner_of(key) {
            match entry.value().map(Facts::decode) {
                Some(Ok(f)) => {
                    self.facts.insert(owner, f);
                }
                _ => {
                    self.facts.remove(&owner);
                }
            }
            true
        } else if let Some(owner) = claim_owner(key) {
            match entry.value().map(FrontClaim::decode) {
                Some(Ok(c)) => {
                    self.claims.insert(owner, (c, entry.version().counter()));
                }
                _ => {
                    self.claims.remove(&owner);
                }
            }
            true
        } else if let Some(site) = front_site(key) {
            match entry.value().map(ServiceAddress::decode) {
                Some(Ok(a)) => {
                    self.addresses.insert(site.to_vec(), a);
                }
                _ => {
                    self.addresses.remove(site);
                }
            }
            true
        } else {
            false
        }
    }

    /// Takes an app's desired state as it is now: its Deployment, or none (deleted, refused).
    pub(crate) fn desired(&mut self, app: &str, deployment: Option<&Deployment>) {
        let http = deployment.filter(|d| {
            d.template()
                .ports()
                .first()
                .is_some_and(|p| p.protocol == Protocol::Tcp)
        });
        match http {
            Some(d) => {
                self.lan.insert(app.to_owned(), d.lan_name().to_owned());
            }
            None => {
                self.lan.remove(app);
            }
        }
    }

    /// The LAN names the front answers, each with its app: the first app by name keeps a name
    /// two apps state.
    fn names(&self) -> BTreeMap<String, String> {
        let mut names = BTreeMap::new();
        for (app, name) in &self.lan {
            names.entry(name.clone()).or_insert_with(|| app.clone());
        }
        names
    }

    /// The app a visitor's `Host` names on a LAN: `<name>.local`, the name an app's LAN name is
    /// held as by this box's front or the LAN name itself.
    pub(crate) fn app_of_lan_name(&self, label: &str) -> Option<String> {
        let names = self.names();
        let asked = self
            .held
            .iter()
            .find(|(_, held)| held.strip_suffix(".local") == Some(label))
            .map(|(asked, _)| asked.as_str())
            .unwrap_or(label);
        names.get(asked).cloned()
    }

    /// The LAN name `app` states, if it serves HTTP.
    pub(crate) fn lan_name(&self, app: &str) -> Option<&str> {
        self.lan.get(app).map(String::as_str)
    }

    /// The name `node`'s facts state, for a list a person reads (decision 0093).
    pub(crate) fn name_of(&self, node: &NodeId) -> Option<&bramble_facts::Name> {
        self.facts.get(node)?.name()
    }

    /// Whether `node`'s facts say that it comes and goes (decision 0031).
    pub(crate) fn in_reserve(&self, node: &NodeId) -> bool {
        self.facts.get(node).is_some_and(Facts::reserve)
    }

    /// The name this box's front holds for each app, by app: empty while it holds none.
    pub(crate) fn held_by_app(&self) -> BTreeMap<String, String> {
        self.names()
            .into_iter()
            .filter_map(|(name, app)| Some((app, self.held.get(&name)?.clone())))
            .collect()
    }

    /// Whether `node` is at this box's site: it is this box, or its facts in the map state this
    /// box's site label (or, for a box that states none, state none either). A box whose facts
    /// the map does not hold is not.
    pub(crate) fn at_this_site(&self, node: &NodeId) -> bool {
        *node == self.id
            || self.facts.get(node).is_some_and(|f| {
                f.site().map(|s| s.as_bytes()).unwrap_or_default() == self.site.as_slice()
            })
    }

    /// The candidates of this box's site, as this box sees them.
    fn candidates(&self, v: &View<'_>) -> Vec<Candidate> {
        let mut out = Vec::new();
        for node in v.members {
            let (front, site, reserve) = if *node == self.id {
                let own = self.facts.get(node);
                (
                    self.relay.is_some(),
                    self.site.clone(),
                    own.is_some_and(Facts::reserve),
                )
            } else {
                let Some(f) = self.facts.get(node) else {
                    continue;
                };
                (
                    f.front(),
                    f.site().map(|s| s.as_bytes().to_vec()).unwrap_or_default(),
                    f.reserve(),
                )
            };
            if !front || site != self.site {
                continue;
            }
            let up = *node == self.id || v.health.get(node) == Some(&Health::Up);
            out.push(Candidate {
                node: *node,
                reserve,
                up,
                claim: self.live_claim(v, node),
            });
        }
        out
    }

    /// The counter of `node`'s front claim, if the map holds one that names its incarnation now.
    fn live_claim(&self, v: &View<'_>, node: &NodeId) -> Option<u64> {
        let (claim, counter) = self.claims.get(node)?;
        (v.incarnations.get(node) == Some(&claim.incarnation())).then_some(*counter)
    }

    /// When this box should decide again if nothing else happens: the end of its settle time, or
    /// of the wait for a site's box's claim.
    pub(crate) fn next_deadline(&self) -> Option<u64> {
        let ends = [self.settle_until, self.claim_wait_until];
        ends.into_iter()
            .flatten()
            .min()
            .filter(|_| self.relay.is_some())
    }

    /// The write of this box's front claim the map should get now, if any: its claim when it has
    /// asked the fabric for a front and the map holds no live claim of its own; the claim's
    /// deletion when it has not, the map holds one, and the claim is dead or another box holds
    /// the front. One at a time.
    pub(crate) fn claim_write(&mut self, v: &View<'_>) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
        if self.claiming || !v.member {
            return None;
        }
        let holding = matches!(self.asked, Some(Some(_)));
        let incarnation = v.incarnations.get(&self.id).copied()?;
        let mine = self.claims.get(&self.id).map(|(c, _)| c.incarnation());
        let holder = self.holder == Some(Some(self.id));
        let value = match (holding, mine) {
            (true, Some(i)) if i == incarnation => return None,
            (true, _) => Some(FrontClaim::new(incarnation).encode()),
            // Still the holder by its live claim, and not asking for the front only for now (no
            // service address yet, say): the claim stays.
            (false, Some(i)) if i == incarnation && holder => return None,
            (false, Some(_)) => None,
            (false, None) => return None,
        };
        self.claiming = true;
        Some((claim_key(&self.id), value))
    }

    /// The map answered this box's claim write: written or not. Until the entry follows, a claim
    /// written counts as the newest.
    pub(crate) fn claim_written(&mut self, value: Option<Vec<u8>>, written: bool) {
        self.claiming = false;
        if !written {
            return;
        }
        match value.as_deref().map(FrontClaim::decode) {
            Some(Ok(c)) => {
                // The entry may have come first, with its counter.
                if self.claims.get(&self.id).is_none_or(|(held, _)| *held != c) {
                    self.claims.insert(self.id, (c, u64::MAX));
                }
            }
            _ => {
                self.claims.remove(&self.id);
            }
        }
    }

    /// Decides again from `v`: who holds the site's front, and whether this box asks the fabric
    /// for one. Returns the requests and lines that follow.
    pub(crate) fn decide(&mut self, v: &View<'_>) -> Vec<Request> {
        let mut out = Vec::new();
        if !v.member {
            self.member_since = None;
            self.settle_until = None;
            self.heard.clear();
        } else if self.member_since.is_none() {
            self.member_since = Some(v.now_ms);
            self.settle_until = Some(v.now_ms.saturating_add(SETTLE_MS));
        }
        if self.settle_until.is_some_and(|end| v.now_ms >= end) {
            self.settle_until = None;
        }
        for (node, health) in v.health {
            if *health == Health::Up {
                self.heard.insert(*node);
                self.up_since.entry(*node).or_insert(v.now_ms);
            }
        }
        self.up_since
            .retain(|node, _| v.health.get(node) == Some(&Health::Up));
        let holder = match (v.member, v.mesh) {
            (true, Some(mesh)) => {
                let candidates = self.candidates(v);
                Some(front_holder(mesh.as_bytes(), &self.site, &candidates))
            }
            _ => None,
        };
        if let Some(holder) = holder
            && self.holder != Some(holder)
        {
            self.holder = Some(holder);
            out.push(Request::Print(event_line(
                "front-holder",
                &[
                    ("site", site_text(&self.site)),
                    (
                        "node",
                        holder.map_or_else(|| "none".to_owned(), |h| h.to_string()),
                    ),
                ],
            )));
        }
        let Some(relay) = self.relay else {
            return out;
        };
        let settled = self.member_since.is_some_and(|since| {
            v.now_ms >= since.saturating_add(SETTLE_MS)
                || v.mesh.is_some_and(|_| {
                    self.candidates(v)
                        .iter()
                        .filter(|c| c.node != self.id)
                        .all(|c| self.heard.contains(&c.node))
                })
        });
        // A box of the site that came up lately may hold a claim this box's map has not had
        // yet: this box does not take a front it does not hold until such a box has been up for
        // CLAIM_WAIT_MS. Only boxes whose claim could count against this one's: a box in
        // reserve waits for none if this one is not.
        let holding = matches!(self.asked, Some(Some(_)));
        let candidates = self.candidates(v);
        let reserve = candidates.iter().any(|c| c.node == self.id && c.reserve);
        self.claim_wait_until = candidates
            .iter()
            .filter(|c| c.node != self.id && c.up && (reserve || !c.reserve))
            .filter_map(|c| self.up_since.get(&c.node))
            .map(|since| since.saturating_add(CLAIM_WAIT_MS))
            .filter(|end| *end > v.now_ms && !holding)
            .max();
        let may_take = holding || self.claim_wait_until.is_none();
        let address = self.addresses.get(&self.site).copied();
        let want = match (holder, v.mesh, address) {
            (Some(Some(h)), Some(mesh), Some(address)) if h == self.id && settled && may_take => {
                Some(FrontPlan {
                    address: address.address(),
                    length: address.length(),
                    mac: front_mac(mesh.as_bytes(), &self.site),
                    relay,
                    names: self.names().into_keys().collect(),
                })
            }
            _ => None,
        };
        if self.asked.as_ref() == Some(&want) {
            return out;
        }
        let before = self.asked.replace(want.clone()).flatten();
        match (&before, &want) {
            (_, Some(plan)) => out.push(Request::Print(event_line(
                if before.is_some() {
                    "front-change"
                } else {
                    "front-take"
                },
                &[
                    ("site", site_text(&self.site)),
                    ("address", format!("{}/{}", plan.address, plan.length)),
                    ("mac", mac_text(&plan.mac)),
                    ("names", plan.names.join(",")),
                ],
            ))),
            (Some(_), None) => {
                self.held.clear();
                out.push(Request::Print(event_line(
                    "front-release",
                    &[
                        ("site", site_text(&self.site)),
                        (
                            "holder",
                            holder
                                .flatten()
                                .map_or_else(|| "none".to_owned(), |h| h.to_string()),
                        ),
                    ],
                )));
            }
            // The first ask after boot is a removal: a front left from an earlier boot goes.
            (None, None) => {}
        }
        out.push(Request::Front(want));
        out
    }

    /// The front said it holds `held` for the LAN name `asked`.
    pub(crate) fn named(&mut self, asked: String, held: String) -> Vec<Request> {
        if !matches!(self.asked, Some(Some(_))) || self.held.get(&asked) == Some(&held) {
            return Vec::new();
        }
        let app = self.names().get(&asked).cloned().unwrap_or_default();
        self.held.insert(asked, held.clone());
        vec![Request::Print(event_line(
            "front-named",
            &[("app", app), ("name", held)],
        ))]
    }

    /// The `front` command's reply: this box's site, its service address, who holds its front,
    /// and the names this box's front holds.
    pub(crate) fn status(&self) -> Vec<(&'static str, String)> {
        let mut fields = vec![("site", site_text(&self.site))];
        if let Some(a) = self.addresses.get(&self.site) {
            fields.push(("address", format!("{}/{}", a.address(), a.length())));
        }
        fields.push((
            "holder",
            self.holder
                .flatten()
                .map_or_else(|| "none".to_owned(), |h| h.to_string()),
        ));
        fields.push((
            "mine",
            if matches!(self.asked, Some(Some(_))) {
                "yes"
            } else {
                "no"
            }
            .to_owned(),
        ));
        let names: Vec<String> = self
            .names()
            .iter()
            .map(|(name, app)| {
                let held = self
                    .held
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| format!("{name}.local"));
                format!("{app}:{held}")
            })
            .collect();
        fields.push(("names", names.join(",")));
        fields
    }

    /// The shared key and value an owner's `front-set <site> <address>/<length>` writes, or why
    /// not.
    pub(crate) fn set_command(words: &[&str]) -> Result<(Vec<u8>, Option<Vec<u8>>), String> {
        let usage = "usage: front-set <site, or - for none> <ipv4 address>/<length>, or \
                     front-delete <site>";
        let site = match words.get(1) {
            Some(&"-") => &b""[..],
            Some(s) => s.as_bytes(),
            None => return Err(usage.to_owned()),
        };
        let key =
            front_key(site).ok_or_else(|| format!("{}: not a site label", site_text(site)))?;
        match (words.first(), words.get(2), words.len()) {
            (Some(&"front-delete"), None, 2) => Ok((key, None)),
            (Some(&"front-set"), Some(a), 3) => {
                let parsed = a
                    .split_once('/')
                    .and_then(|(a, l)| ServiceAddress::new(a.parse().ok()?, l.parse().ok()?));
                let address = parsed.ok_or_else(|| {
                    format!("{a}: not an address a host on a LAN can have, like 10.0.0.250/24")
                })?;
                Ok((key, Some(address.encode())))
            }
            _ => Err(usage.to_owned()),
        }
    }
}

#[cfg(test)]
mod tests;
