//! The machine: one node's reconciler.

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use bramble_keys::NodeId;
use bramble_state::{Change, Time};

use crate::deployment::dns_label;
use crate::place::{by_site, rank, reserve_last, walk};
use crate::{
    AppStatus, Config, DESIRED_PREFIX, Deployment, Endpoint, Error, Event, Health, Input, Output,
    Record, ReplicaEvent, ReplicaId, Reply, TemplateId, desired_key,
};

/// One node's reconciler: which apps the shared map wants, where they should run, and the
/// replicas this box runs. A sans-IO state machine: see the crate docs for the rules.
#[derive(Clone)]
pub struct Reconciler {
    config: Config,
    id: NodeId,
    /// This box's incarnation, which its endpoints carry.
    incarnation: u64,
    now: u64,
    /// The members, this node among them; empty while it is not one.
    members: BTreeSet<NodeId>,
    /// The members in reserve (decision 0031).
    reserve: BTreeSet<NodeId>,
    /// The site each member states, for those that state one.
    sites: BTreeMap<NodeId, Vec<u8>>,
    /// The members that state they run images by reference (decision 0070).
    runs_images: BTreeSet<NodeId>,
    /// Apps by reference this node said are placed nowhere, with the template it said it of.
    unplaced: BTreeMap<String, TemplateId>,
    /// Members believed `down`, and since when.
    down: BTreeMap<NodeId, u64>,
    /// Other members' incarnations, as gossip knows them.
    incarnations: BTreeMap<NodeId, u64>,
    /// Names with a value in the map, valid or not.
    named: BTreeSet<String>,
    /// The apps the map wants: its valid desired state.
    apps: BTreeMap<String, Deployment>,
    /// Other boxes' endpoints: per app, per box, the template of its ready replica and the
    /// incarnation of the box that published it.
    endpoints: BTreeMap<String, BTreeMap<NodeId, (TemplateId, u64)>>,
    /// Boxes this node has counted on to run an app while they had no endpoint for it: since
    /// when.
    missing: BTreeMap<(String, NodeId), u64>,
    /// This box's replicas.
    replicas: BTreeMap<ReplicaId, Local>,
    next_replica: u64,
    /// What this box has published per app, this boot.
    published: BTreeMap<String, (TemplateId, Vec<u8>)>,
    /// Apps whose endpoint this box has written this boot: its own records from before are
    /// withdrawn once, at first sight.
    written: BTreeSet<String>,
    /// Apps whose endpoint is published again, under a new incarnation of this box.
    republish: BTreeSet<String>,
    /// Failures in a row per app, of its current template, and when to start it again.
    backoff: BTreeMap<String, Backoff>,
    /// Apps this box runs as a stand-in.
    standing: BTreeSet<String>,
    /// Desired-state writes waiting for the map's answer.
    pending: BTreeMap<u64, Pending>,
}

#[derive(Clone)]
struct Local {
    app: String,
    template: TemplateId,
    /// Where it can be reached, once ready.
    address: Option<Vec<u8>>,
}

#[derive(Clone)]
struct Backoff {
    template: TemplateId,
    failures: u32,
    until: u64,
}

#[derive(Clone, Copy)]
enum Pending {
    Apply,
    Delete,
}

/// The outputs of one call, gathered by kind and put in the documented order at the end.
#[derive(Default)]
struct Out {
    endpoints: Vec<Output>,
    writes: Vec<Output>,
    stops: Vec<Output>,
    starts: Vec<Output>,
    replies: Vec<Output>,
    events: Vec<Output>,
}

impl Out {
    fn reply(&mut self, request: u64, reply: Reply) {
        self.replies.push(Output::Reply { request, reply });
    }

    fn event(&mut self, event: Event) {
        self.events.push(Output::Event(event));
    }
}

impl Reconciler {
    /// Boots the reconciler of node `id` in its `incarnation` (gossip's: raised at every boot
    /// and persisted). It keeps nothing on disk: what the box owes follows from the members,
    /// the desired state and the endpoints, which the host hands over next. The box runs no
    /// replica at boot (they are gone with the box), so its own endpoints from before are
    /// withdrawn when it sees them.
    ///
    /// Fails only with [`Error::Config`].
    pub fn boot(config: Config, id: NodeId, incarnation: u64, now: Time) -> Result<Self, Error> {
        config.check()?;
        Ok(Self {
            config,
            id,
            incarnation,
            now: now.as_millis(),
            members: BTreeSet::new(),
            reserve: BTreeSet::new(),
            sites: BTreeMap::new(),
            runs_images: BTreeSet::new(),
            unplaced: BTreeMap::new(),
            down: BTreeMap::new(),
            incarnations: BTreeMap::new(),
            named: BTreeSet::new(),
            apps: BTreeMap::new(),
            endpoints: BTreeMap::new(),
            missing: BTreeMap::new(),
            replicas: BTreeMap::new(),
            next_replica: 0,
            published: BTreeMap::new(),
            written: BTreeSet::new(),
            republish: BTreeSet::new(),
            backoff: BTreeMap::new(),
            standing: BTreeSet::new(),
            pending: BTreeMap::new(),
        })
    }

    /// Handles one input at time `now` and returns what to do, in order.
    pub fn handle(&mut self, now: Time, input: Input) -> Vec<Output> {
        self.now = self.now.max(now.as_millis());
        let mut out = Out::default();
        match input {
            Input::Tick => {}
            Input::Members(members) => self.on_members(members),
            Input::Reserve(reserve) => self.reserve = reserve.into_iter().collect(),
            Input::Sites(sites) => self.sites = sites.into_iter().collect(),
            Input::RunsImages(nodes) => self.runs_images = nodes.into_iter().collect(),
            Input::Health { node, health } => self.on_health(node, health),
            Input::Incarnation { node, incarnation } => self.on_incarnation(node, incarnation),
            Input::Desired(records) => self.on_desired(records, &mut out),
            Input::Endpoints(list) => {
                for e in list {
                    self.on_endpoint(e, &mut out);
                }
            }
            Input::Replica { replica, event } => self.on_replica(replica, event, &mut out),
            Input::Apply { request, text } => self.apply(request, text, &mut out),
            Input::Delete { request, name } => self.delete(request, name, &mut out),
            Input::Status { request, name } => {
                let reply = self.status(&name).map_or(Reply::NotFound, Reply::Status);
                out.reply(request, reply);
            }
            Input::Written { request, written } => {
                if let Some(p) = self.pending.remove(&request) {
                    let reply = match (written, p) {
                        (false, _) => Reply::Refused(Error::Map),
                        (true, Pending::Apply) => Reply::Applied,
                        (true, Pending::Delete) => Reply::Deleted,
                    };
                    out.reply(request, reply);
                }
            }
        }
        self.settle(&mut out);
        let Out {
            endpoints,
            writes,
            stops,
            starts,
            replies,
            events,
        } = out;
        [endpoints, writes, stops, starts, replies, events]
            .into_iter()
            .flatten()
            .collect()
    }

    /// When to call [`handle`](Self::handle) with [`Input::Tick`] if nothing else happens
    /// first: a box `down`, or without a ready replica, long enough to stand in for; or the end
    /// of a backoff.
    pub fn next_deadline(&self) -> Option<Time> {
        let now = self.now;
        if self.apps.is_empty() {
            // Nothing to stand in for: a box with no apps is never woken.
            return None;
        }
        let stand_in = self.config.stand_in;
        let down = self.down.values().map(|s| s.saturating_add(stand_in));
        let missing = self.missing.values().map(|s| s.saturating_add(stand_in));
        let backoff = self.backoff.values().map(|b| b.until);
        down.chain(missing)
            .chain(backoff)
            .filter(|t| *t > now)
            .min()
            .map(Time::from_millis)
    }

    /// This node's id.
    pub fn node_id(&self) -> NodeId {
        self.id
    }

    /// How the app `name` stands, as this node sees it now; `None` if its map wants no such
    /// app. What [`Input::Status`] answers, without a request.
    pub fn status(&self, name: &str) -> Option<AppStatus> {
        let d = self.apps.get(name)?;
        let template = d.template().id();
        let (_, placed) = self.placement(name, d.replicas());
        let mut ready = Vec::new();
        let mut older = Vec::new();
        let own = self
            .replicas
            .values()
            .filter(|l| l.app == name && l.address.is_some())
            .map(|l| l.template)
            .max_by_key(|t| *t == template);
        let others = self.endpoints.get(name).into_iter().flat_map(|e| e.keys());
        let all = others
            .filter_map(|n| Some((*n, self.endpoint(name, n)?)))
            .chain(own.map(|t| (self.id, t)));
        let mut all: Vec<(NodeId, TemplateId)> = all.collect();
        all.sort();
        for (n, t) in all {
            if t == template {
                ready.push(n);
            } else {
                older.push(n);
            }
        }
        Some(AppStatus {
            replicas: d.replicas(),
            template,
            placed,
            ready,
            older,
        })
    }

    // ---- Placement. ----

    fn long_down(&self, node: &NodeId) -> bool {
        self.down
            .get(node)
            .is_some_and(|s| self.now >= s.saturating_add(self.config.stand_in))
    }

    fn long_missing(&self, name: &str, node: &NodeId) -> bool {
        self.missing
            .get(&(name.to_string(), *node))
            .is_some_and(|s| self.now >= s.saturating_add(self.config.stand_in))
    }

    /// The members in placement order for the app `name`, those in reserve after the others,
    /// split by the site each states (one queue when none states one). For an app whose image
    /// is a reference, only the members that state they run images (decision 0070).
    fn ranked(&self, name: &str) -> Vec<VecDeque<NodeId>> {
        let by_reference = self
            .apps
            .get(name)
            .is_some_and(|d| d.template().image_ref().is_some());
        let ranked = if by_reference {
            rank(name, self.members.intersection(&self.runs_images))
        } else {
            rank(name, &self.members)
        };
        let ranked = reserve_last(ranked, &self.reserve);
        by_site(&ranked, &self.sites)
    }

    /// The chosen boxes of an app (the first `replicas` members in placement order,
    /// spread over sites), and the placed ones: the first `replicas` that this node does not
    /// skip, spread the same way. It skips a box it has seen `down`, or without an endpoint for
    /// the app, for the stand-in interval; it never skips itself.
    fn placement(&self, name: &str, replicas: u16) -> (Vec<NodeId>, Vec<NodeId>) {
        let want = usize::from(replicas);
        let chosen = walk(self.ranked(name), want, |_| true);
        let placed = walk(self.ranked(name), want, |b| {
            *b == self.id || !(self.long_down(b) || self.long_missing(name, b))
        });
        (chosen, placed)
    }

    /// Starts the clock on every box placement looks at that has no endpoint for the app, and
    /// stops it for those that have one. Returns the keys it looked at.
    fn watch(&mut self, name: &str, replicas: u16, seen: &mut BTreeSet<(String, NodeId)>) {
        let want = usize::from(replicas);
        let now = self.now;
        let queues = self.ranked(name);
        walk(queues, want, |b| {
            if *b == self.id {
                return true;
            }
            let key = (name.to_string(), *b);
            if self.endpoint(name, b).is_some() {
                self.missing.remove(&key);
            } else {
                self.missing.entry(key.clone()).or_insert(now);
            }
            seen.insert(key);
            !(self.long_down(b) || self.long_missing(name, b))
        });
    }

    // ---- Inputs. ----

    fn on_members(&mut self, members: Vec<NodeId>) {
        let mut set: BTreeSet<NodeId> = members.into_iter().collect();
        if !set.contains(&self.id) {
            set.clear();
        }
        let now = self.now;
        for m in &set {
            if *m != self.id && !self.members.contains(m) {
                self.down.entry(*m).or_insert(now);
            }
        }
        self.down.retain(|m, _| set.contains(m));
        self.incarnations.retain(|m, _| set.contains(m));
        self.members = set;
    }

    fn on_health(&mut self, node: NodeId, health: Health) {
        if node == self.id || !self.members.contains(&node) {
            return;
        }
        match health {
            Health::Down => {
                let now = self.now;
                self.down.entry(node).or_insert(now);
            }
            Health::Up | Health::Suspect => {
                self.down.remove(&node);
            }
        }
    }

    fn on_desired(&mut self, records: Vec<Record>, out: &mut Out) {
        for record in records {
            let Some(rest) = record.key.strip_prefix(DESIRED_PREFIX) else {
                continue;
            };
            let name = String::from_utf8_lossy(rest).into_owned();
            let valid_name = core::str::from_utf8(rest).is_ok_and(|n| dns_label(n, 63));
            let Some(value) = record.value else {
                self.named.remove(&name);
                self.apps.remove(&name);
                continue;
            };
            self.named.insert(name.clone());
            let parsed = if valid_name {
                Deployment::parse(&value).map_err(|e| e.to_string())
            } else {
                Err("not an app name".into())
            };
            match parsed {
                Ok(d) if d.name() == name => {
                    self.apps.insert(name, d);
                }
                Ok(d) => {
                    self.apps.remove(&name);
                    out.event(Event::Refused {
                        why: format!("its metadata.name is {:?}", d.name()),
                        app: name,
                    });
                }
                Err(why) => {
                    self.apps.remove(&name);
                    out.event(Event::Refused { app: name, why });
                }
            }
        }
    }

    fn on_incarnation(&mut self, node: NodeId, incarnation: u64) {
        if node != self.id {
            self.incarnations.insert(node, incarnation);
        } else if incarnation > self.incarnation {
            // This box learned it booted from older state: its endpoints are published again
            // under the new incarnation.
            self.incarnation = incarnation;
            self.republish = self.published.keys().cloned().collect();
        }
    }

    /// The template of `node`'s endpoint for the app, if it was published in the incarnation
    /// gossip knows `node` to be in now. A record from an earlier boot names a replica that
    /// is gone.
    fn endpoint(&self, name: &str, node: &NodeId) -> Option<TemplateId> {
        let (template, incarnation) = *self.endpoints.get(name)?.get(node)?;
        (self.incarnations.get(node) == Some(&incarnation)).then_some(template)
    }

    fn on_endpoint(&mut self, e: Endpoint, out: &mut Out) {
        let Endpoint {
            node,
            app,
            template,
            incarnation,
        } = e;
        if node == self.id {
            // A record of this box's from before this boot names a replica that is gone.
            if template.is_some()
                && incarnation != self.incarnation
                && self.written.insert(app.clone())
            {
                out.endpoints.push(Output::Withdraw { app });
            }
            return;
        }
        match template {
            Some(t) => {
                self.endpoints
                    .entry(app)
                    .or_default()
                    .insert(node, (t, incarnation));
            }
            None => {
                if let Some(e) = self.endpoints.get_mut(&app) {
                    e.remove(&node);
                    if e.is_empty() {
                        self.endpoints.remove(&app);
                    }
                }
            }
        }
    }

    fn on_replica(&mut self, replica: ReplicaId, event: ReplicaEvent, out: &mut Out) {
        let Some(local) = self.replicas.get_mut(&replica) else {
            return;
        };
        match event {
            ReplicaEvent::Started => {}
            ReplicaEvent::Ready { address } => {
                if local.address.is_none() {
                    out.event(Event::Ready {
                        app: local.app.clone(),
                        template: local.template,
                    });
                }
                local.address = Some(address);
                let app = local.app.clone();
                let template = local.template;
                if self
                    .backoff
                    .get(&app)
                    .is_some_and(|b| b.template == template)
                {
                    self.backoff.remove(&app);
                }
            }
            ReplicaEvent::Failed => {
                let Some(local) = self.replicas.remove(&replica) else {
                    return;
                };
                let current = self.apps.get(&local.app).map(|d| d.template().id());
                if current != Some(local.template) {
                    return;
                }
                let b = self.backoff.entry(local.app.clone()).or_insert(Backoff {
                    template: local.template,
                    failures: 0,
                    until: 0,
                });
                if b.template != local.template {
                    b.template = local.template;
                    b.failures = 0;
                }
                b.failures = b.failures.saturating_add(1);
                let doublings = b.failures.saturating_sub(1).min(32);
                let wait = self
                    .config
                    .backoff
                    .saturating_mul(1u64 << doublings)
                    .min(self.config.backoff_max);
                b.until = self.now.saturating_add(wait);
                let failures = b.failures;
                out.event(Event::Failed {
                    app: local.app.clone(),
                    template: local.template,
                    failures,
                });
                if failures == self.config.give_up {
                    out.event(Event::CannotRun {
                        app: local.app,
                        template: local.template,
                    });
                }
            }
        }
    }

    fn apply(&mut self, request: u64, text: Vec<u8>, out: &mut Out) {
        if !self.members.contains(&self.id) {
            out.reply(request, Reply::Refused(Error::NotMember));
            return;
        }
        match Deployment::parse(&text) {
            Err(why) => out.reply(request, Reply::Refused(Error::Invalid(why))),
            Ok(d) => {
                let change = Change::put(desired_key(d.name()), text);
                self.pending.insert(request, Pending::Apply);
                out.writes.push(Output::Write { request, change });
            }
        }
    }

    fn delete(&mut self, request: u64, name: String, out: &mut Out) {
        if !dns_label(&name, 63) {
            out.reply(request, Reply::Refused(Error::Name));
        } else if !self.members.contains(&self.id) {
            out.reply(request, Reply::Refused(Error::NotMember));
        } else if !self.named.contains(&name) {
            out.reply(request, Reply::NotFound);
        } else {
            self.pending.insert(request, Pending::Delete);
            let change = Change::delete(desired_key(&name));
            out.writes.push(Output::Write { request, change });
        }
    }

    // ---- What this box runs. ----

    /// Brings this box's replicas and endpoints in line with what it owes, app by app.
    fn settle(&mut self, out: &mut Out) {
        let mut names: BTreeSet<String> = self.apps.keys().cloned().collect();
        names.extend(self.replicas.values().map(|l| l.app.clone()));
        names.extend(self.published.keys().cloned());
        let mut seen = BTreeSet::new();
        for name in names {
            self.settle_app(&name, out, &mut seen);
        }
        self.missing.retain(|k, _| seen.contains(k));
        let apps = &self.apps;
        self.backoff.retain(|name, b| {
            apps.get(name)
                .is_some_and(|d| d.template().id() == b.template)
        });
    }

    fn locals(&self, name: &str) -> Vec<(ReplicaId, TemplateId, bool)> {
        self.replicas
            .iter()
            .filter(|(_, l)| l.app == name)
            .map(|(id, l)| (*id, l.template, l.address.is_some()))
            .collect()
    }

    fn stop(&mut self, replica: ReplicaId, out: &mut Out) {
        if self.replicas.remove(&replica).is_some() {
            out.stops.push(Output::Stop { replica });
        }
    }

    fn settle_app(&mut self, name: &str, out: &mut Out, seen: &mut BTreeSet<(String, NodeId)>) {
        let wanted = if self.members.contains(&self.id) {
            self.apps
                .get(name)
                .map(|d| (d.replicas(), d.template().clone()))
        } else {
            None
        };
        let Some((replicas, template)) = wanted else {
            // Not wanted (deleted, refused, or this node is no member): everything stops.
            self.publish_best(name, None, out);
            for (id, _, _) in self.locals(name) {
                self.stop(id, out);
            }
            self.standing.remove(name);
            self.unplaced.remove(name);
            return;
        };
        let current = template.id();
        // An app by reference that no member runs images for is placed nowhere: said once.
        let nowhere = replicas > 0
            && template.image_ref().is_some()
            && !self.members.iter().any(|m| self.runs_images.contains(m));
        if !nowhere {
            self.unplaced.remove(name);
        } else if self.unplaced.get(name) != Some(&current) {
            self.unplaced.insert(name.to_string(), current);
            out.event(Event::Unplaced {
                app: name.to_string(),
                template: current,
            });
        }
        self.watch(name, replicas, seen);
        let (chosen, placed) = self.placement(name, replicas);
        let locals = self.locals(name);
        if placed.contains(&self.id) {
            if chosen.contains(&self.id) {
                self.standing.remove(name);
            } else if self.standing.insert(name.to_string()) {
                out.event(Event::StandIn {
                    app: name.to_string(),
                });
            }
            let has_current = locals.iter().any(|(_, t, _)| *t == current);
            let current_ready = locals.iter().any(|(_, t, r)| *t == current && *r);
            let may_start = self
                .backoff
                .get(name)
                .is_none_or(|b| b.template != current || self.now >= b.until);
            // A replica of an older template stops once this box's replica of the current one
            // is ready; one that is not ready serves nothing and stops at once.
            for (id, t, ready) in &locals {
                if *t != current && (current_ready || !*ready) {
                    // The endpoint moves to the current replica first (outputs are ordered).
                    self.stop(*id, out);
                }
            }
            if !has_current && may_start {
                let replica = ReplicaId::from_u64(self.next_replica);
                self.next_replica = self.next_replica.saturating_add(1);
                self.replicas.insert(
                    replica,
                    Local {
                        app: name.to_string(),
                        template: current,
                        address: None,
                    },
                );
                out.starts.push(Output::Start {
                    replica,
                    app: name.to_string(),
                    template,
                });
            }
        } else {
            // Not owed here: what is not ready stops at once; what is ready stops once every
            // box placed for the app has a ready replica of the current template, as this
            // node's map and health say.
            for (id, _, ready) in &locals {
                if !*ready {
                    self.stop(*id, out);
                }
            }
            let covered = placed
                .iter()
                .all(|b| !self.down.contains_key(b) && self.endpoint(name, b) == Some(current));
            let ready: Vec<ReplicaId> = locals
                .iter()
                .filter(|(_, _, r)| *r)
                .map(|(id, _, _)| *id)
                .collect();
            if covered && !ready.is_empty() {
                self.publish_best(name, None, out);
                for id in ready {
                    self.stop(id, out);
                }
                out.event(Event::StepBack {
                    app: name.to_string(),
                });
            }
            if self.locals(name).is_empty() {
                self.standing.remove(name);
            }
        }
        self.publish_best(name, Some(current), out);
    }

    /// Publishes this box's best ready replica of the app (of the current template if there is
    /// one, else the lowest-numbered ready one), or withdraws its endpoint if it has none.
    /// With `current` `None`, withdraws.
    fn publish_best(&mut self, name: &str, current: Option<TemplateId>, out: &mut Out) {
        let best = current.and_then(|c| {
            let ready = self
                .replicas
                .values()
                .filter(|l| l.app == name)
                .filter_map(|l| l.address.as_ref().map(|a| (l.template, a)));
            let mut best: Option<(TemplateId, &Vec<u8>)> = None;
            for (t, a) in ready {
                if best.is_none() || (t == c && best.is_some_and(|(b, _)| b != c)) {
                    best = Some((t, a));
                }
            }
            best.map(|(t, a)| (t, a.clone()))
        });
        match best {
            Some((template, address)) => {
                let again = self.republish.remove(name);
                if again || self.published.get(name) != Some(&(template, address.clone())) {
                    self.written.insert(name.to_string());
                    self.published
                        .insert(name.to_string(), (template, address.clone()));
                    out.endpoints.push(Output::Publish {
                        app: name.to_string(),
                        template,
                        incarnation: self.incarnation,
                        address,
                    });
                }
            }
            None => {
                self.republish.remove(name);
                if self.published.remove(name).is_some() {
                    self.written.insert(name.to_string());
                    out.endpoints.push(Output::Withdraw {
                        app: name.to_string(),
                    });
                }
            }
        }
    }
}
