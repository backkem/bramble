//! The machine: one node's part of the object store.

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec::Vec;
use core::fmt;

use bramble_membership::NodeId;
use bramble_state::{Change, Time};

use crate::index::{check_key, decode_value, encode_value, index_key, object_key};
use crate::list::page;
use crate::message::{
    self, HEADER, MAX_MESSAGE, Message, OFFER_ITEM, PIECE, STATUS_ITEM, Want, answer_cost,
};
use crate::place::{by_site, rank, reserve_last, walk};
use crate::{
    Config, ContentType, Error, Event, Health, IndexRecord, Input, List, Listing, Named,
    ObjectHash, Output, Reply,
};

/// Fetch messages a node keeps unanswered on one link, and fetches it serves at once per link.
pub(crate) const WINDOW: usize = 2;
/// Copies being fetched at once, and the bytes they may add up to (one is always allowed).
const MAX_TRANSFERS: usize = 64;
const TRANSFER_BYTES: u64 = 4 << 20;
/// Gets waiting at once.
const MAX_GETS: usize = 64;
/// Peers remembered per object as holding it, while this node lacks it.
const MAX_HINTS: usize = 8;
/// Objects not in the index yet for which such peers are remembered.
const MAX_EARLY: usize = 4_096;
/// Hashes per offer, and items per status, that fit one message.
const OFFERS: usize = (MAX_MESSAGE - HEADER) / OFFER_ITEM;
const STATUSES: usize = (MAX_MESSAGE - HEADER) / STATUS_ITEM;

/// One node's part of the object store: which objects it holds and owes, its links and its
/// transfers. A sans-IO state machine: see the crate docs for the rules.
#[derive(Clone)]
pub struct Store {
    config: Config,
    id: NodeId,
    now: u64,
    /// The members, this node among them; empty while it is not one.
    members: BTreeSet<NodeId>,
    /// The members in reserve (decision 0031).
    reserve: BTreeSet<NodeId>,
    /// The site each member states, for those that state one.
    sites: BTreeMap<NodeId, Vec<u8>>,
    /// Members believed `down`, and since when.
    down: BTreeMap<NodeId, u64>,
    /// Members `down` for at least the stand-in interval.
    long_down: BTreeSet<NodeId>,
    /// Members passed over now (decision 0063): reported `down`, or not heard of for
    /// [`Config::unheard`] since this node learned of them.
    missing: BTreeSet<NodeId>,
    /// The members the **covering** boxes skip: the missing ones that are not long down, as of
    /// the last instant that has passed, and none while this box is out of touch.
    covered: BTreeSet<NodeId>,
    /// The instant of a change to health not yet taken into `covered`.
    health_at: Option<u64>,
    /// The index: object key to the current object, its size and its content type.
    index: BTreeMap<Vec<u8>, Named>,
    /// Every object the index refers to or this box holds.
    objects: BTreeMap<ObjectHash, Obj>,
    /// Held objects nothing refers to, by the moment the grace period ends.
    garbage: BTreeSet<(u64, ObjectHash)>,
    /// Peers that offered objects this node does not know of yet.
    early: BTreeMap<ObjectHash, BTreeSet<NodeId>>,
    links: BTreeMap<NodeId, Link>,
    transfers: BTreeMap<ObjectHash, Transfer>,
    /// Objects this node should hold and lacks, not being fetched yet.
    want: BTreeSet<ObjectHash>,
    /// Objects this node should hold and no linked peer had; tried again on a change.
    stalled: BTreeSet<ObjectHash>,
    /// Puts and deletes waiting for their index write.
    pending: BTreeMap<u64, Pending>,
    /// Object keys stored here, by object, until the object is safe.
    safe_wait: BTreeMap<ObjectHash, Vec<Vec<u8>>>,
    /// Gets waiting for a read or a transfer: what the index named when each was asked.
    gets: BTreeMap<u64, Named>,
    reads: BTreeMap<u64, ReadFor>,
    next_read: u64,
    /// Objects to look at again before the call ends, or all of them.
    dirty: BTreeSet<ObjectHash>,
    all_dirty: bool,
}

#[derive(Clone)]
struct Obj {
    /// How many index keys name this object.
    refs: u32,
    /// Its size, as the index says.
    size: u32,
    /// The node that last wrote an index entry naming it.
    origin: Option<NodeId>,
    /// Its size on this box's disk, if held.
    disk: Option<u32>,
    /// While held and named by no key: since when.
    unref_since: Option<u64>,
    /// Peers that said they hold it, while this box lacks it.
    hints: BTreeSet<NodeId>,
}

impl Obj {
    fn new(size: u32) -> Self {
        Self {
            refs: 0,
            size,
            origin: None,
            disk: None,
            unref_since: None,
            hints: BTreeSet::new(),
        }
    }
}

#[derive(Clone, Default)]
struct Link {
    /// Objects the peer said it holds, over this link.
    holds: BTreeSet<ObjectHash>,
    /// Objects the peer said it lacks; not offered again until something changes.
    lacks: BTreeSet<ObjectHash>,
    /// Objects this box holds and told the peer it did not, not being a holder of them then; it
    /// tells the peer once it is one.
    denied: BTreeSet<ObjectHash>,
    /// Objects offered and not answered yet, and when. An offer unanswered for the patience
    /// (the peer did not count this node a member yet, say) is made again.
    asked: BTreeMap<ObjectHash, u64>,
    /// When each unanswered fetch was sent, oldest first.
    fetches: VecDeque<u64>,
    /// Fetches from the peer being answered, in order.
    serving: VecDeque<Serve>,
}

#[derive(Clone)]
struct Serve {
    seq: u64,
    items: Vec<(ObjectHash, u32, Slot)>,
}

#[derive(Clone)]
enum Slot {
    Waiting,
    Ready(Option<Vec<u8>>),
}

#[derive(Clone)]
enum ReadFor {
    Get(u64),
    Serve { peer: NodeId, seq: u64, item: usize },
}

#[derive(Clone)]
enum Pending {
    Put { key: Vec<u8>, hash: ObjectHash },
    Delete,
}

#[derive(Clone)]
struct Transfer {
    size: u32,
    /// The bytes so far, from the start.
    buf: Vec<u8>,
    /// How far pieces have been asked for from the current source.
    requested: u32,
    source: Option<NodeId>,
    /// Peers that lacked it, or gave bytes that did not match.
    tried: BTreeSet<NodeId>,
    /// Whether this box keeps it.
    keep: bool,
    /// Gets waiting for it.
    gets: Vec<u64>,
}

/// The outputs of one call, gathered by kind and put in the documented order at the end.
#[derive(Default)]
struct Out {
    disk: Vec<Output>,
    reads: Vec<Output>,
    index: Vec<Output>,
    replies: Vec<Output>,
    sends: Vec<Output>,
    events: Vec<Event>,
    offers: BTreeMap<NodeId, BTreeSet<ObjectHash>>,
    notes: BTreeMap<NodeId, BTreeSet<ObjectHash>>,
}

impl Out {
    fn reply(&mut self, request: u64, reply: Reply) {
        self.replies.push(Output::Reply { request, reply });
    }

    fn send(&mut self, peer: NodeId, bytes: Vec<u8>) {
        self.sends.push(Output::Send { peer, bytes });
    }
}

fn len32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn len64(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

impl Store {
    /// Boots the store of node `id`, which holds these objects on its disk (hash and size, in
    /// any order). Nothing else is needed: what the node owes follows from its objects and the
    /// index, which the host hands over next ([`Input::Index`]), with the members.
    ///
    /// Fails only with [`Error::Config`].
    pub fn boot<I>(config: Config, id: NodeId, held: I, now: Time) -> Result<Self, Error>
    where
        I: IntoIterator<Item = (ObjectHash, u32)>,
    {
        config.check()?;
        let mut objects = BTreeMap::new();
        for (hash, size) in held {
            let mut obj = Obj::new(size);
            obj.disk = Some(size);
            objects.insert(hash, obj);
        }
        Ok(Self {
            config,
            id,
            now: now.as_millis(),
            members: BTreeSet::new(),
            reserve: BTreeSet::new(),
            sites: BTreeMap::new(),
            down: BTreeMap::new(),
            long_down: BTreeSet::new(),
            missing: BTreeSet::new(),
            covered: BTreeSet::new(),
            health_at: None,
            index: BTreeMap::new(),
            objects,
            garbage: BTreeSet::new(),
            early: BTreeMap::new(),
            links: BTreeMap::new(),
            transfers: BTreeMap::new(),
            want: BTreeSet::new(),
            stalled: BTreeSet::new(),
            pending: BTreeMap::new(),
            safe_wait: BTreeMap::new(),
            gets: BTreeMap::new(),
            reads: BTreeMap::new(),
            next_read: 0,
            dirty: BTreeSet::new(),
            all_dirty: true,
        })
    }

    /// Handles one input at time `now` and returns what to do, in order.
    pub fn handle(&mut self, now: Time, input: Input) -> Vec<Output> {
        self.now = self.now.max(now.as_millis());
        let mut out = Out::default();
        self.take_health();
        self.run_timers();
        match input {
            Input::Tick => {}
            Input::Members(members) => self.on_members(members),
            Input::Reserve(reserve) => self.on_reserve(reserve),
            Input::Sites(sites) => self.on_sites(sites),
            Input::Health { node, health } => self.on_health(node, health),
            Input::PeerUp(peer) => self.peer_up(peer),
            Input::PeerDown(peer) => self.peer_down(peer),
            Input::Message { peer, bytes } => self.message(peer, &bytes, &mut out),
            Input::Index(records) => self.on_index(records),
            Input::Indexed { request, written } => self.on_indexed(request, written, &mut out),
            Input::Loaded { read, bytes } => self.on_loaded(read, bytes, &mut out),
            Input::Put {
                request,
                key,
                bytes,
                content_type,
            } => self.put(request, key, bytes, content_type, &mut out),
            Input::Get { request, key } => self.get(request, &key, &mut out),
            Input::Delete { request, key } => self.delete(request, key, &mut out),
            Input::Stat { request, key } => self.stat(request, &key, &mut out),
            Input::List { request, list } => {
                let reply = match self.list(&list) {
                    Ok(listing) => Reply::Listed(listing),
                    Err(e) => Reply::Refused(e),
                };
                out.reply(request, reply);
            }
        }
        self.settle(&mut out);
        self.finish(out)
    }

    /// When to call [`handle`](Self::handle) with [`Input::Tick`] if nothing else happens
    /// first: the end of a grace period, a holder `down` long enough to stand in for, a member
    /// not heard of for long enough to pass over, the instant after a change to health (to take
    /// it in), or a fetch unanswered for the patience.
    pub fn next_deadline(&self) -> Option<Time> {
        let grace = self.garbage.first().map(|(t, _)| *t);
        let stand_in = self
            .down
            .iter()
            .filter(|(m, _)| !self.long_down.contains(*m))
            .map(|(_, since)| since.saturating_add(self.config.stand_in))
            .min();
        let unheard = self
            .down
            .iter()
            .filter(|(m, _)| !self.missing.contains(*m))
            .map(|(_, since)| since.saturating_add(self.config.unheard))
            .min();
        let patience = self
            .links
            .values()
            .flat_map(|l| l.fetches.front().into_iter().chain(l.asked.values()))
            .map(|t| t.saturating_add(self.config.patience))
            .min();
        // The instant after a change to health, to take it in.
        let health = self.health_at.map(|t| t.saturating_add(1));
        [grace, stand_in, unheard, health, patience]
            .into_iter()
            .flatten()
            .min()
            .map(Time::from_millis)
    }

    /// This node's id.
    pub fn node_id(&self) -> NodeId {
        self.id
    }

    /// Whether this box holds the object, as far as the machine knows.
    pub fn holds(&self, hash: &ObjectHash) -> bool {
        self.objects.get(hash).is_some_and(|o| o.disk.is_some())
    }

    /// The objects this box holds, as far as the machine knows, ascending by hash.
    pub fn held(&self) -> impl Iterator<Item = &ObjectHash> + '_ {
        self.objects
            .iter()
            .filter(|(_, o)| o.disk.is_some())
            .map(|(h, _)| h)
    }

    /// What the index names under `key` now.
    pub fn current(&self, key: &[u8]) -> Option<&Named> {
        self.index.get(key)
    }

    /// One page of the current objects under a prefix, as this node's index names them now:
    /// what [`Input::List`] answers, without a request. Fails with [`Error::List`] if the
    /// request is out of range ([`List`]).
    ///
    /// The work is bounded by the page: at most `limit + 1` searches of the index, however
    /// large it is and however many keys a common prefix rolls up.
    pub fn list(&self, list: &List) -> Result<Listing, Error> {
        list.check()?;
        Ok(page(&self.index, list))
    }

    // ---- Placement. ----

    /// The boxes that hold `hash`, each once, in this order: the first `copies` members in
    /// placement order, those in reserve after the others, spread over sites (chosen); the first
    /// `copies` of them that have not been `down` for the stand-in interval, spread the same way
    /// (active); and the first `copies` that are not missing now (covering, decision 0063).
    fn holders(&self, hash: &ObjectHash) -> Vec<NodeId> {
        let copies = usize::from(self.config.copies);
        let ranked = reserve_last(rank(hash, &self.members), &self.reserve);
        let mut holders = walk(by_site(&ranked, &self.sites), copies, |_| true);
        let mut add = |boxes: Vec<NodeId>| {
            for b in boxes {
                if !holders.contains(&b) {
                    holders.push(b);
                }
            }
        };
        if !self.long_down.is_empty() {
            add(walk(by_site(&ranked, &self.sites), copies, |m| {
                !self.long_down.contains(m)
            }));
        }
        if !self.covered.is_empty() {
            add(walk(by_site(&ranked, &self.sites), copies, |m| {
                !self.covered.contains(m) && !self.long_down.contains(m)
            }));
        }
        holders
    }

    /// Takes the changes to health of an instant that has passed into `covered`: the missing
    /// members that are not long down, if this box is in touch, with some other member not
    /// `down` in its view. A box that sees every other member `down` (it slept, it is cut off
    /// alone, it has just booted) covers for nobody: its view is what is stale, and it could
    /// fetch nothing anyway; the first heartbeat it hears names every member it can reach.
    /// Reports of one instant are taken together, as gossip makes them (a box that wakes hears
    /// every member `down`, then every one `up`, each in one call), so a view that is half
    /// updated never moves a copy.
    fn take_health(&mut self) {
        if self.health_at.is_none_or(|t| t >= self.now) {
            return;
        }
        self.health_at = None;
        let in_touch = self
            .members
            .iter()
            .any(|m| *m != self.id && !self.down.contains_key(m));
        let covered: BTreeSet<NodeId> = if in_touch {
            self.missing
                .iter()
                .filter(|m| !self.long_down.contains(*m))
                .copied()
                .collect()
        } else {
            BTreeSet::new()
        };
        if covered != self.covered {
            self.covered = covered;
            self.changed_view();
        }
    }

    /// Whether this box is a holder of `hash` in its own view.
    fn is_holder(&self, hash: &ObjectHash) -> bool {
        self.holders(hash).contains(&self.id)
    }

    fn is_member(&self, peer: &NodeId) -> bool {
        self.members.contains(peer)
    }

    // ---- Members, health, links. ----

    fn changed_view(&mut self) {
        self.all_dirty = true;
        // What peers said they hold was said in the view before: a holder then may have let its
        // copy go since, for this box's own confirmation. Counting it after this box leaves
        // placement would let both copies go (decision 0031, finding 1). Asked again.
        for link in self.links.values_mut() {
            link.lacks.clear();
            link.holds.clear();
            link.asked.clear();
        }
        for t in self.transfers.values_mut() {
            t.tried.clear();
        }
        let stalled = core::mem::take(&mut self.stalled);
        self.want.extend(stalled);
    }

    fn on_members(&mut self, members: Vec<NodeId>) {
        let mut set: BTreeSet<NodeId> = members.into_iter().collect();
        if !set.contains(&self.id) {
            set.clear();
        }
        if set == self.members {
            return;
        }
        let now = self.now;
        for m in &set {
            if *m != self.id && !self.members.contains(m) {
                self.down.entry(*m).or_insert(now);
            }
        }
        self.down.retain(|m, _| set.contains(m));
        self.long_down.retain(|m| set.contains(m));
        self.missing.retain(|m| set.contains(m));
        self.health_at = Some(now);
        for (peer, link) in &mut self.links {
            if !set.contains(peer) {
                *link = Link::default();
            }
        }
        self.members = set;
        self.changed_view();
    }

    fn on_reserve(&mut self, reserve: Vec<NodeId>) {
        let set: BTreeSet<NodeId> = reserve.into_iter().collect();
        if set != self.reserve {
            self.reserve = set;
            self.changed_view();
        }
    }

    fn on_sites(&mut self, sites: Vec<(NodeId, Vec<u8>)>) {
        let sites: BTreeMap<NodeId, Vec<u8>> = sites.into_iter().collect();
        if sites != self.sites {
            self.sites = sites;
            self.changed_view();
        }
    }

    fn on_health(&mut self, node: NodeId, health: Health) {
        if node == self.id || !self.members.contains(&node) {
            return;
        }
        self.health_at = Some(self.now);
        match health {
            Health::Down => {
                let now = self.now;
                self.down.entry(node).or_insert(now);
                // Heard of, and `down`: passed over once this instant has passed (decision
                // 0063).
                self.missing.insert(node);
            }
            Health::Up | Health::Suspect => {
                self.down.remove(&node);
                self.missing.remove(&node);
                if self.long_down.remove(&node) {
                    self.changed_view();
                }
            }
        }
    }

    fn peer_up(&mut self, peer: NodeId) {
        if peer == self.id {
            return;
        }
        self.forget_link(&peer);
        self.links.insert(peer, Link::default());
        // A peer met again may have what it lacked before.
        for t in self.transfers.values_mut() {
            t.tried.remove(&peer);
        }
        self.all_dirty = true;
        let stalled = core::mem::take(&mut self.stalled);
        self.want.extend(stalled);
    }

    fn peer_down(&mut self, peer: NodeId) {
        self.forget_link(&peer);
        self.links.remove(&peer);
    }

    /// Transfers from `peer` resume elsewhere, from where they got to.
    fn forget_link(&mut self, peer: &NodeId) {
        for t in self.transfers.values_mut() {
            if t.source == Some(*peer) {
                t.source = None;
                t.requested = len32(t.buf.len());
            }
        }
    }

    fn run_timers(&mut self) {
        let now = self.now;
        let stand_in = self.config.stand_in;
        let newly: Vec<NodeId> = self
            .down
            .iter()
            .filter(|(m, since)| {
                !self.long_down.contains(*m) && now >= since.saturating_add(stand_in)
            })
            .map(|(m, _)| *m)
            .collect();
        let unheard = self.config.unheard;
        let passed: Vec<NodeId> = self
            .down
            .iter()
            .filter(|(m, since)| !self.missing.contains(*m) && now >= since.saturating_add(unheard))
            .map(|(m, _)| *m)
            .collect();
        if !passed.is_empty() {
            self.missing.extend(passed);
            self.health_at = Some(now);
        }
        if !newly.is_empty() {
            self.long_down.extend(newly);
            self.health_at = Some(now);
            self.changed_view();
        }
        while let Some(&(at, hash)) = self.garbage.first() {
            if at > now {
                break;
            }
            self.garbage.pop_first();
            self.dirty.insert(hash);
        }
        let patience = self.config.patience;
        for link in self.links.values_mut() {
            let expired: Vec<ObjectHash> = link
                .asked
                .iter()
                .filter(|(_, at)| now >= at.saturating_add(patience))
                .map(|(h, _)| *h)
                .collect();
            for hash in expired {
                link.asked.remove(&hash);
                self.dirty.insert(hash);
            }
        }
        let late: Vec<NodeId> = self
            .links
            .iter()
            .filter(|(_, l)| {
                l.fetches
                    .front()
                    .is_some_and(|t| now >= t.saturating_add(patience))
            })
            .map(|(p, _)| *p)
            .collect();
        for peer in late {
            if let Some(link) = self.links.get_mut(&peer) {
                link.fetches.clear();
            }
            for t in self.transfers.values_mut() {
                if t.source == Some(peer) {
                    t.tried.insert(peer);
                    t.source = None;
                    t.requested = len32(t.buf.len());
                }
            }
        }
    }

    // ---- The index. ----

    fn on_index(&mut self, records: Vec<IndexRecord>) {
        let max = self.config.max_object;
        for record in records {
            let Some(key) = object_key(&record.key) else {
                continue;
            };
            let new = record
                .value
                .as_deref()
                .and_then(|v| decode_value(v, max).ok());
            // The whole entry is replaced, content type and all: last-writer-wins settled it
            // as one value, so a change of type alone is a change like any other.
            let old = self.index.get(key).map(|n| n.hash);
            if let Some(hash) = old {
                self.unref(hash);
            }
            match new {
                Some(named) => {
                    let (hash, size) = (named.hash, named.size);
                    self.index.insert(key.to_vec(), named);
                    self.reference(hash, size, record.writer);
                }
                None => {
                    self.index.remove(key);
                }
            }
        }
    }

    fn reference(&mut self, hash: ObjectHash, size: u32, writer: NodeId) {
        let early = self.early.remove(&hash);
        let obj = self.objects.entry(hash).or_insert_with(|| Obj::new(size));
        obj.refs = obj.refs.saturating_add(1);
        obj.size = size;
        obj.origin = Some(writer);
        if let Some(early) = early {
            obj.hints.extend(early.into_iter().take(MAX_HINTS));
        }
        if let Some(since) = obj.unref_since.take() {
            self.garbage
                .remove(&(since.saturating_add(self.config.grace), hash));
        }
        self.dirty.insert(hash);
    }

    fn unref(&mut self, hash: ObjectHash) {
        if let Some(obj) = self.objects.get_mut(&hash) {
            obj.refs = obj.refs.saturating_sub(1);
        }
        self.dirty.insert(hash);
    }

    // ---- Requests. ----

    fn put(
        &mut self,
        request: u64,
        key: Vec<u8>,
        bytes: Vec<u8>,
        content_type: ContentType,
        out: &mut Out,
    ) {
        let Ok(map_key) = index_key(&key) else {
            out.reply(request, Reply::Refused(Error::Key));
            return;
        };
        let size = match u32::try_from(bytes.len()) {
            Ok(n) if n <= self.config.max_object => n,
            _ => {
                out.reply(request, Reply::Refused(Error::TooLarge));
                return;
            }
        };
        let hash = ObjectHash::of(&bytes);
        let obj = self.objects.entry(hash).or_insert_with(|| Obj::new(size));
        if obj.disk.is_none() {
            obj.disk = Some(size);
            if let Some(t) = self.transfers.remove(&hash) {
                for get in t.gets {
                    self.found(get, bytes.clone(), out);
                }
            }
            self.want.remove(&hash);
            self.stalled.remove(&hash);
            out.disk.push(Output::Keep { hash, bytes });
        }
        self.dirty.insert(hash);
        let named = Named {
            hash,
            size,
            content_type,
        };
        out.index.push(Output::Index {
            request,
            change: Change::put(map_key, encode_value(&named)),
        });
        self.pending.insert(request, Pending::Put { key, hash });
    }

    fn delete(&mut self, request: u64, key: Vec<u8>, out: &mut Out) {
        let Ok(map_key) = index_key(&key) else {
            out.reply(request, Reply::Refused(Error::Key));
            return;
        };
        if !self.index.contains_key(&key) {
            out.reply(request, Reply::NotFound);
            return;
        }
        out.index.push(Output::Index {
            request,
            change: Change::delete(map_key),
        });
        self.pending.insert(request, Pending::Delete);
    }

    fn on_indexed(&mut self, request: u64, written: bool, out: &mut Out) {
        let Some(pending) = self.pending.remove(&request) else {
            return;
        };
        if !written {
            out.reply(request, Reply::Refused(Error::Index));
            return;
        }
        match pending {
            Pending::Put { key, hash } => {
                out.reply(request, Reply::Stored(hash));
                self.safe_wait.entry(hash).or_default().push(key);
                self.dirty.insert(hash);
            }
            Pending::Delete => out.reply(request, Reply::Deleted),
        }
    }

    fn get(&mut self, request: u64, key: &[u8], out: &mut Out) {
        if check_key(key).is_err() {
            out.reply(request, Reply::Refused(Error::Key));
            return;
        }
        if self.gets.len() >= MAX_GETS {
            out.reply(request, Reply::Refused(Error::Busy));
            return;
        }
        let Some(named) = self.index.get(key).cloned() else {
            out.reply(request, Reply::NotFound);
            return;
        };
        let (hash, size) = (named.hash, named.size);
        self.gets.insert(request, named);
        if self.holds(&hash) {
            let read = self.read_id();
            self.reads.insert(read, ReadFor::Get(request));
            out.reads.push(Output::Read {
                read,
                hash,
                offset: 0,
                len: size,
            });
        } else {
            self.get_remote(request, hash, size, out);
        }
    }

    /// What the index names under `key`, at once: no read, no fetch.
    fn stat(&mut self, request: u64, key: &[u8], out: &mut Out) {
        if check_key(key).is_err() {
            out.reply(request, Reply::Refused(Error::Key));
            return;
        }
        let reply = match self.index.get(key) {
            Some(named) => Reply::Named(named.clone()),
            None => Reply::NotFound,
        };
        out.reply(request, reply);
    }

    /// Answers get `request` with `bytes`, which match the hash it was asked for, and the
    /// content type the index named with it.
    fn found(&mut self, request: u64, bytes: Vec<u8>, out: &mut Out) {
        if let Some(named) = self.gets.remove(&request) {
            let reply = Reply::Found {
                hash: named.hash,
                content_type: named.content_type,
                bytes,
            };
            out.reply(request, reply);
        }
    }

    fn read_id(&mut self) -> u64 {
        let id = self.next_read;
        self.next_read = self.next_read.wrapping_add(1);
        id
    }

    /// Fetches an object for a get: joins a transfer of it, or starts one (kept, if this box
    /// should hold it).
    fn get_remote(&mut self, request: u64, hash: ObjectHash, size: u32, out: &mut Out) {
        if let Some(t) = self.transfers.get_mut(&hash) {
            t.gets.push(request);
            return;
        }
        let keep = self.is_mine(&hash);
        if keep {
            self.want.remove(&hash);
            self.stalled.remove(&hash);
        }
        self.transfers.insert(
            hash,
            Transfer {
                size,
                buf: Vec::new(),
                requested: 0,
                source: None,
                tried: BTreeSet::new(),
                keep,
                gets: alloc::vec![request],
            },
        );
        self.choose_source(hash, out);
    }

    fn is_mine(&self, hash: &ObjectHash) -> bool {
        self.is_holder(hash)
    }

    fn on_loaded(&mut self, read: u64, bytes: Option<Vec<u8>>, out: &mut Out) {
        let Some(purpose) = self.reads.remove(&read) else {
            return;
        };
        match purpose {
            ReadFor::Get(request) => {
                let Some((hash, size)) = self.gets.get(&request).map(|n| (n.hash, n.size)) else {
                    return;
                };
                match bytes {
                    Some(b) if ObjectHash::of(&b) == hash => self.found(request, b, out),
                    _ => {
                        // The copy here is gone or damaged: let it go, and fetch the object.
                        self.lose_copy(hash, out);
                        self.get_remote(request, hash, size, out);
                    }
                }
            }
            ReadFor::Serve { peer, seq, item } => {
                let Some(link) = self.links.get_mut(&peer) else {
                    return;
                };
                let Some(serve) = link.serving.iter_mut().find(|s| s.seq == seq) else {
                    return;
                };
                let Some((hash, _, slot)) = serve.items.get_mut(item) else {
                    return;
                };
                let hash = *hash;
                let bytes = bytes.filter(|b| !b.is_empty() && len32(b.len()) <= PIECE);
                let missing = bytes.is_none();
                *slot = Slot::Ready(bytes);
                if missing && self.holds(&hash) {
                    // The disk does not have it after all.
                    if let Some(obj) = self.objects.get_mut(&hash) {
                        obj.disk = None;
                    }
                    self.dirty.insert(hash);
                }
                self.flush(peer, out);
            }
        }
    }

    /// The copy on this disk is gone or does not match its hash: drop what is there.
    fn lose_copy(&mut self, hash: ObjectHash, out: &mut Out) {
        if let Some(obj) = self.objects.get_mut(&hash)
            && obj.disk.take().is_some()
        {
            out.disk.push(Output::Drop(hash));
            self.dirty.insert(hash);
        }
    }

    // ---- Messages. ----

    fn message(&mut self, peer: NodeId, bytes: &[u8], out: &mut Out) {
        if !self.links.contains_key(&peer) || !self.is_member(&peer) {
            return;
        }
        let Ok(message) = Message::decode(bytes) else {
            return;
        };
        match message {
            Message::Offer(hashes) => self.on_offer(peer, hashes, out),
            Message::Status(items) => self.on_status(peer, items),
            Message::Fetch(wants) => self.on_fetch(peer, wants, out),
            Message::Data(items) => self.on_data(peer, items, out),
        }
    }

    /// The peer holds these: say which this box holds and keeps, and remember the peer as a
    /// source for the others.
    ///
    /// The peer counts "held" toward letting its own copy go, so a box says it only of a copy it
    /// is a holder of in its own view: a copy it will let go itself is "not held" (decision 0031,
    /// finding 1). It says "held" once it becomes a holder of it.
    fn on_offer(&mut self, peer: NodeId, hashes: Vec<ObjectHash>, out: &mut Out) {
        let mut items = Vec::with_capacity(hashes.len());
        let grace = self.config.grace;
        let now = self.now;
        for hash in hashes {
            let held = self.holds(&hash);
            let keeps = held && self.is_holder(&hash);
            items.push((hash, keeps));
            if held
                && !keeps
                && let Some(link) = self.links.get_mut(&peer)
            {
                link.denied.insert(hash);
            }
            match self.objects.get_mut(&hash) {
                Some(obj) => {
                    if held {
                        // A copy confirmed is kept a full grace period more, even if nothing
                        // here names it yet: the index entry that does may be on its way.
                        if let Some(since) = obj.unref_since {
                            obj.unref_since = Some(now);
                            self.garbage.remove(&(since.saturating_add(grace), hash));
                            self.garbage.insert((now.saturating_add(grace), hash));
                        }
                    } else if obj.hints.len() < MAX_HINTS {
                        obj.hints.insert(peer);
                    }
                    // An offer is no confirmation: the peer offers what it holds and is not a
                    // holder of, and lets it go once the holders have it. Two boxes leaving
                    // placement at once counted each other's offer and both let go (decision
                    // 0031, finding 1). Only a status answering this box's offer confirms.
                    if let Some(link) = self.links.get_mut(&peer) {
                        link.lacks.remove(&hash);
                    }
                    if let Some(t) = self.transfers.get_mut(&hash) {
                        t.tried.remove(&peer);
                    }
                    if self.stalled.remove(&hash) {
                        self.want.insert(hash);
                    }
                    self.dirty.insert(hash);
                }
                None => {
                    if self.early.len() < MAX_EARLY || self.early.contains_key(&hash) {
                        let hints = self.early.entry(hash).or_default();
                        if hints.len() < MAX_HINTS {
                            hints.insert(peer);
                        }
                    }
                }
            }
        }
        out.send(peer, message::status(&items));
    }

    fn on_status(&mut self, peer: NodeId, items: Vec<(ObjectHash, bool)>) {
        for (hash, held) in items {
            let Some(obj) = self.objects.get_mut(&hash) else {
                continue;
            };
            if held && obj.disk.is_none() && obj.hints.len() < MAX_HINTS {
                obj.hints.insert(peer);
            }
            let Some(link) = self.links.get_mut(&peer) else {
                return;
            };
            link.asked.remove(&hash);
            if held {
                link.holds.insert(hash);
                link.lacks.remove(&hash);
                if let Some(t) = self.transfers.get_mut(&hash) {
                    t.tried.remove(&peer);
                }
                if self.stalled.remove(&hash) {
                    self.want.insert(hash);
                }
            } else {
                link.lacks.insert(hash);
                link.holds.remove(&hash);
            }
            self.dirty.insert(hash);
        }
    }

    /// Answers a fetch, once every piece has been read from disk. A peer keeps at most
    /// [`WINDOW`] fetches unanswered; more are dropped.
    fn on_fetch(&mut self, peer: NodeId, wants: Vec<Want>, out: &mut Out) {
        let Some(link) = self.links.get(&peer) else {
            return;
        };
        if link.serving.len() >= WINDOW {
            return;
        }
        // Ids are never reused, so a read answered after its link was replaced fills nothing.
        let seq = self.read_id();
        let mut items = Vec::with_capacity(wants.len());
        let mut reads = Vec::new();
        for (n, want) in wants.into_iter().enumerate() {
            let disk = self.objects.get(&want.hash).and_then(|o| o.disk);
            match disk {
                Some(size) if want.offset < size => {
                    let len = want.len.min(size.saturating_sub(want.offset));
                    reads.push((n, want.hash, want.offset, len));
                    items.push((want.hash, want.offset, Slot::Waiting));
                }
                _ => items.push((want.hash, want.offset, Slot::Ready(None))),
            }
        }
        for (item, hash, offset, len) in reads {
            let read = self.read_id();
            self.reads.insert(read, ReadFor::Serve { peer, seq, item });
            out.reads.push(Output::Read {
                read,
                hash,
                offset,
                len,
            });
        }
        if let Some(link) = self.links.get_mut(&peer) {
            link.serving.push_back(Serve { seq, items });
        }
        self.flush(peer, out);
    }

    /// Sends every answer at the front of the peer's queue whose pieces are all read.
    fn flush(&mut self, peer: NodeId, out: &mut Out) {
        let Some(link) = self.links.get_mut(&peer) else {
            return;
        };
        while link.serving.front().is_some_and(|s| {
            s.items
                .iter()
                .all(|(_, _, slot)| matches!(slot, Slot::Ready(_)))
        }) {
            let Some(serve) = link.serving.pop_front() else {
                break;
            };
            let items: Vec<(ObjectHash, u32, Option<Vec<u8>>)> = serve
                .items
                .into_iter()
                .map(|(hash, offset, slot)| match slot {
                    Slot::Ready(bytes) => (hash, offset, bytes),
                    Slot::Waiting => (hash, offset, None),
                })
                .collect();
            out.send(peer, message::data(&items));
        }
    }

    fn on_data(
        &mut self,
        peer: NodeId,
        items: Vec<(ObjectHash, u32, Option<Vec<u8>>)>,
        out: &mut Out,
    ) {
        if let Some(link) = self.links.get_mut(&peer) {
            link.fetches.pop_front();
        }
        let mut done = Vec::new();
        for (hash, offset, bytes) in items {
            let Some(t) = self.transfers.get_mut(&hash) else {
                continue;
            };
            let have = len64(t.buf.len());
            match bytes {
                None => {
                    if t.source == Some(peer) {
                        t.tried.insert(peer);
                        t.source = None;
                        t.requested = len32(t.buf.len());
                    }
                }
                Some(bytes) => {
                    let start = u64::from(offset);
                    let end = start.saturating_add(len64(bytes.len()));
                    if start <= have && end > have && end <= u64::from(t.size) {
                        // Content addressed: any source's bytes at an offset are the same, so
                        // the part not held yet is taken whoever sent it.
                        let skip = usize::try_from(have.saturating_sub(start)).unwrap_or(0);
                        t.buf
                            .extend_from_slice(bytes.get(skip..).unwrap_or_default());
                        t.requested = t.requested.max(len32(t.buf.len()));
                    } else if start > have && t.source == Some(peer) {
                        t.requested = len32(t.buf.len());
                    }
                }
            }
            if len64(t.buf.len()) == u64::from(t.size) {
                done.push(hash);
            }
        }
        for hash in done {
            self.complete(hash, out);
        }
    }

    /// A transfer has every byte: check them, then keep the object and answer the gets, or
    /// start again from another source.
    fn complete(&mut self, hash: ObjectHash, out: &mut Out) {
        let Some(mut t) = self.transfers.remove(&hash) else {
            return;
        };
        if ObjectHash::of(&t.buf) != hash {
            if let Some(source) = t.source.take() {
                t.tried.insert(source);
            }
            t.buf.clear();
            t.requested = 0;
            self.transfers.insert(hash, t);
            self.choose_source(hash, out);
            return;
        }
        for get in &t.gets {
            self.found(*get, t.buf.clone(), out);
        }
        let keep = t.keep
            && self
                .objects
                .get(&hash)
                .is_some_and(|o| o.refs > 0 && o.disk.is_none());
        if !keep {
            return;
        }
        let Some(obj) = self.objects.get_mut(&hash) else {
            return;
        };
        obj.disk = Some(t.size);
        let mut notify: BTreeSet<NodeId> = core::mem::take(&mut obj.hints);
        notify.extend(obj.origin);
        notify.extend(t.source);
        out.disk.push(Output::Keep { hash, bytes: t.buf });
        out.events.push(Event::Replicated(hash));
        for peer in notify {
            if peer != self.id && self.links.contains_key(&peer) && self.is_member(&peer) {
                out.notes.entry(peer).or_default().insert(hash);
            }
        }
        self.dirty.insert(hash);
    }

    // ---- Transfers. ----

    /// Picks the next source for a transfer that has none: peers that said they hold it, then
    /// its holders in placement order, then the node that wrote it to the index, then any
    /// linked member. With none left, its gets are answered `Unavailable` and a copy this box
    /// owes waits for a change.
    fn choose_source(&mut self, hash: ObjectHash, out: &mut Out) {
        let Some(t) = self.transfers.get(&hash) else {
            return;
        };
        if t.source.is_some() {
            return;
        }
        if t.size == 0 {
            self.complete(hash, out);
            return;
        }
        let tried = t.tried.clone();
        let mut order: Vec<NodeId> = Vec::new();
        if let Some(obj) = self.objects.get(&hash) {
            order.extend(obj.hints.iter().copied());
            order.extend(self.holders(&hash));
            order.extend(obj.origin);
        }
        order.extend(self.links.keys().copied());
        let pick = order.into_iter().find(|p| {
            *p != self.id && self.links.contains_key(p) && self.is_member(p) && !tried.contains(p)
        });
        match pick {
            Some(peer) => {
                if let Some(t) = self.transfers.get_mut(&hash) {
                    t.source = Some(peer);
                    t.requested = len32(t.buf.len());
                }
                self.stalled.remove(&hash);
            }
            None => {
                let Some(t) = self.transfers.get_mut(&hash) else {
                    return;
                };
                for get in core::mem::take(&mut t.gets) {
                    self.gets.remove(&get);
                    out.reply(get, Reply::Unavailable(hash));
                }
                // A copy this box owes keeps the bytes it has, until a source turns up; one
                // with none waits among the stalled, without a transfer.
                let keep = t.keep;
                if !keep || t.buf.is_empty() {
                    self.transfers.remove(&hash);
                }
                if keep && self.stalled.insert(hash) {
                    out.events.push(Event::Unavailable(hash));
                }
            }
        }
    }

    /// Starts transfers of copies this box owes, within the bounds.
    fn start_transfers(&mut self, out: &mut Out) {
        loop {
            let kept: Vec<u64> = self
                .transfers
                .values()
                .filter(|t| t.keep)
                .map(|t| u64::from(t.size))
                .collect();
            if kept.len() >= MAX_TRANSFERS {
                return;
            }
            let Some(hash) = self.want.pop_first() else {
                return;
            };
            let Some(obj) = self.objects.get(&hash) else {
                continue;
            };
            if obj.refs == 0 || obj.disk.is_some() {
                continue;
            }
            if let Some(t) = self.transfers.get_mut(&hash) {
                t.keep = true;
                continue;
            }
            let size = obj.size;
            let total: u64 = kept.iter().sum();
            if !kept.is_empty() && total.saturating_add(u64::from(size)) > TRANSFER_BYTES {
                self.want.insert(hash);
                return;
            }
            self.transfers.insert(
                hash,
                Transfer {
                    size,
                    buf: Vec::new(),
                    requested: 0,
                    source: None,
                    tried: BTreeSet::new(),
                    keep: true,
                    gets: Vec::new(),
                },
            );
            self.choose_source(hash, out);
        }
    }

    /// Sends fetches for the transfers with a source, within each link's window.
    fn pump(&mut self, out: &mut Out) {
        let budget = MAX_MESSAGE.saturating_sub(HEADER);
        let peers: Vec<NodeId> = self.links.keys().copied().collect();
        for peer in peers {
            loop {
                if self
                    .links
                    .get(&peer)
                    .is_none_or(|l| l.fetches.len() >= WINDOW)
                {
                    break;
                }
                let mut wants = Vec::new();
                let mut cost = 0usize;
                'fill: for (hash, t) in &mut self.transfers {
                    if t.source != Some(peer) {
                        continue;
                    }
                    while t.requested < t.size {
                        let left = budget.saturating_sub(cost).saturating_sub(answer_cost(0));
                        let room = len32(left).min(PIECE);
                        if room == 0 || wants.len() >= usize::from(u16::MAX) {
                            break 'fill;
                        }
                        let len = room.min(t.size.saturating_sub(t.requested));
                        wants.push(Want {
                            hash: *hash,
                            offset: t.requested,
                            len,
                        });
                        cost = cost.saturating_add(answer_cost(len));
                        t.requested = t.requested.saturating_add(len);
                    }
                }
                if wants.is_empty() {
                    break;
                }
                let now = self.now;
                if let Some(link) = self.links.get_mut(&peer) {
                    link.fetches.push_back(now);
                }
                out.send(peer, message::fetch(&wants));
            }
        }
    }

    // ---- Looking at objects again. ----

    /// After every input: looks again at every object that may need something, then starts
    /// transfers, sends fetches, offers and confirmations.
    fn settle(&mut self, out: &mut Out) {
        // A round can mark objects again (an empty object kept at once, say): a few rounds
        // settle them, and anything left is looked at by the next call.
        for round in 0..4 {
            if round > 0 && !self.all_dirty && self.dirty.is_empty() {
                break;
            }
            let hashes: Vec<ObjectHash> = if core::mem::take(&mut self.all_dirty) {
                self.dirty.clear();
                self.objects.keys().copied().collect()
            } else {
                core::mem::take(&mut self.dirty).into_iter().collect()
            };
            for hash in hashes {
                self.sweep(hash, out);
            }
            let sourceless: Vec<ObjectHash> = self
                .transfers
                .iter()
                .filter(|(_, t)| t.source.is_none())
                .map(|(h, _)| *h)
                .collect();
            for hash in sourceless {
                self.choose_source(hash, out);
            }
            self.start_transfers(out);
        }
        self.pump(out);
        for (peer, hashes) in core::mem::take(&mut out.offers) {
            let hashes: Vec<ObjectHash> = hashes.into_iter().collect();
            for chunk in hashes.chunks(OFFERS) {
                out.send(peer, message::offer(chunk));
            }
        }
        for (peer, hashes) in core::mem::take(&mut out.notes) {
            let items: Vec<(ObjectHash, bool)> = hashes.into_iter().map(|h| (h, true)).collect();
            for chunk in items.chunks(STATUSES) {
                out.send(peer, message::status(chunk));
            }
        }
    }

    /// What one object needs now.
    fn sweep(&mut self, hash: ObjectHash, out: &mut Out) {
        let member = !self.members.is_empty();
        let Some(obj) = self.objects.get(&hash) else {
            return;
        };
        let held = obj.disk.is_some();
        let since = obj.unref_since;
        if obj.refs == 0 {
            self.want.remove(&hash);
            self.stalled.remove(&hash);
            if let Some(t) = self.transfers.get_mut(&hash) {
                t.keep = false;
                if t.gets.is_empty() {
                    self.transfers.remove(&hash);
                }
            }
            if !held {
                self.forget(hash);
                return;
            }
            let grace = self.config.grace;
            let now = self.now;
            match since {
                None => {
                    if let Some(obj) = self.objects.get_mut(&hash) {
                        obj.unref_since = Some(now);
                    }
                    self.garbage.insert((now.saturating_add(grace), hash));
                }
                Some(since) if member && now >= since.saturating_add(grace) => {
                    self.drop_copy(hash, out);
                }
                Some(_) => {}
            }
            return;
        }
        let mut holders = self.holders(&hash);
        let mine = holders.contains(&self.id);
        if !held {
            if mine {
                if !self.transfers.get(&hash).is_some_and(|t| t.keep)
                    && !self.stalled.contains(&hash)
                {
                    self.want.insert(hash);
                }
            } else {
                self.want.remove(&hash);
                self.stalled.remove(&hash);
                if let Some(t) = self.transfers.get_mut(&hash) {
                    t.keep = false;
                    if t.gets.is_empty() {
                        self.transfers.remove(&hash);
                    }
                }
            }
            return;
        }
        self.want.remove(&hash);
        self.stalled.remove(&hash);
        if mine {
            // Held, and a holder of it now: tell the peers it said otherwise to.
            for (peer, link) in &mut self.links {
                if link.denied.remove(&hash) {
                    out.notes.entry(*peer).or_default().insert(hash);
                }
            }
        }
        holders.retain(|h| *h != self.id);
        let waiting = self.safe_wait.contains_key(&hash);
        let mut confirmed = 0usize;
        for peer in &holders {
            let Some(link) = self.links.get_mut(peer) else {
                continue;
            };
            if link.holds.contains(&hash) {
                confirmed = confirmed.saturating_add(1);
            } else if (!mine || waiting)
                && !link.asked.contains_key(&hash)
                && !link.lacks.contains(&hash)
            {
                link.asked.insert(hash, self.now);
                out.offers.entry(*peer).or_default().insert(hash);
            }
        }
        let copies = usize::from(self.config.copies);
        if waiting && confirmed.saturating_add(1) >= copies {
            for key in self.safe_wait.remove(&hash).unwrap_or_default() {
                out.events.push(Event::Safe { key, hash });
            }
        }
        if member && !mine && confirmed >= copies {
            self.drop_copy(hash, out);
        }
    }

    fn drop_copy(&mut self, hash: ObjectHash, out: &mut Out) {
        let Some(obj) = self.objects.get_mut(&hash) else {
            return;
        };
        if obj.disk.take().is_none() {
            return;
        }
        if let Some(since) = obj.unref_since.take() {
            self.garbage
                .remove(&(since.saturating_add(self.config.grace), hash));
        }
        let unreferenced = obj.refs == 0;
        out.disk.push(Output::Drop(hash));
        out.events.push(Event::Dropped(hash));
        for link in self.links.values_mut() {
            link.denied.remove(&hash);
        }
        self.safe_wait.remove(&hash);
        if unreferenced {
            self.forget(hash);
        }
    }

    /// Forgets an object nothing refers to and this box does not hold.
    fn forget(&mut self, hash: ObjectHash) {
        self.objects.remove(&hash);
        self.safe_wait.remove(&hash);
        for link in self.links.values_mut() {
            link.holds.remove(&hash);
            link.denied.remove(&hash);
            link.lacks.remove(&hash);
            link.asked.remove(&hash);
        }
    }

    /// Puts one call's outputs in order.
    fn finish(&mut self, out: Out) -> Vec<Output> {
        let mut outputs = out.disk;
        outputs.extend(out.reads);
        outputs.extend(out.index);
        outputs.extend(out.replies);
        outputs.extend(out.sends);
        outputs.extend(out.events.into_iter().map(Output::Event));
        outputs
    }
}

impl fmt::Debug for Store {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Store")
            .field("id", &self.id)
            .field("index", &self.index.len())
            .field(
                "held",
                &self.objects.values().filter(|o| o.disk.is_some()).count(),
            )
            .field("transfers", &self.transfers.len())
            .field("waiting", &self.want.len())
            .field("stalled", &self.stalled.len())
            .field("links", &self.links.len())
            .finish_non_exhaustive()
    }
}
