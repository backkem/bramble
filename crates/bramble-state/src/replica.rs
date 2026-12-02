//! The machine: one node's replica of the map, its links and its repair session.

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

use bramble_membership::NodeId;

use crate::entry::{Layout, Raw, encoded_len, entry_hash, key_hash, layout, stored};
use crate::message::{
    ANSWER_HEADER, Item, LEAF_PART, LIST_HEADER, MAX_MESSAGE, Message, OutPart, Part, SPLIT_PART,
    Summary, answer, ask, push, root,
};
use crate::tree::{Acc, Branch, MAX_DEPTH, nibble};
use crate::{
    Change, Config, Entry, Error, Event, Input, MAX_VALUE, MapDigest, Output, Reply, Time, Version,
    Wall,
};

/// The most keys a node holds. Past this it takes no new keys from peers and refuses local
/// writes that add keys; versions of keys it holds still go in.
pub const MAX_ENTRIES: usize = 1 << 20;

/// An asker holding at most this many entries in a branch lists them (a leaf item) rather than
/// sending its children's digests (a split item).
pub(crate) const LEAF: u64 = 1;

/// The most branches a repair session keeps waiting to be asked about. More are dropped; the
/// session then gains something or the peer's root differs, so another session finds them.
const MAX_QUEUE: usize = 8_192;

/// How many writer ids that are neither this node's nor a member's are kept once checked.
const MAX_WRITERS: usize = 1_024;

/// The replica of the shared map on one node, with its links and repair. A sans-IO state
/// machine: see the crate docs for the rules.
#[derive(Clone)]
pub struct Replica {
    config: Config,
    id: NodeId,
    now: Time,
    /// The clock: the greatest counter of any version this node has taken in or written.
    clock: u64,
    /// Every entry, by key hash.
    entries: BTreeMap<[u8; 32], Held>,
    /// Digests of the top of the tree, kept as entries change: the root, the 16 branches of
    /// depth 1, the 256 of depth 2.
    root: Acc,
    one: [Acc; 16],
    two: Vec<Acc>,
    /// The members, by id bytes. Empty unless this node is one of them.
    members: BTreeMap<[u8; 32], NodeId>,
    /// Writer ids already checked that are not members: this node's, and others up to a bound.
    writers: BTreeMap<[u8; 32], NodeId>,
    links: BTreeMap<NodeId, Link>,
    session: Option<Session>,
    /// The peer of the last session, so that the next one goes round to another.
    last_peer: Option<NodeId>,
    /// When the root was last announced, and whether a change waits to be announced.
    announced: Option<Time>,
    dirty: bool,
}

#[derive(Clone)]
struct Held {
    entry: Entry,
    hash: [u8; 32],
}

/// What this node knows about one link.
#[derive(Clone, Default)]
struct Link {
    /// The peer's map digest, as it last told us.
    theirs: Option<MapDigest>,
    /// The digest we last told the peer.
    told: Option<MapDigest>,
    /// Whether a session with this peer may teach us something.
    stale: bool,
}

/// A repair session with one peer: branches to ask about, and the ask awaiting its answer.
#[derive(Clone)]
struct Session {
    peer: NodeId,
    queue: VecDeque<Branch>,
    /// The branches of the open ask, and whether each was a split item.
    open: Option<Vec<(Branch, bool)>>,
    asked: Time,
    gained: bool,
    /// Whether every branch that differed was followed to the end (none dropped).
    whole: bool,
    /// Whether the peer sent an answer that made no progress.
    stuck: bool,
    /// The peer's digest when the session started.
    start: Option<MapDigest>,
}

/// The outputs of one call, gathered by kind and put in the documented order at the end.
#[derive(Default)]
struct Out {
    stores: Vec<Output>,
    reply: Option<Reply>,
    sends: Vec<Output>,
    events: Vec<Event>,
    changed: bool,
}

impl Out {
    fn send(&mut self, peer: NodeId, bytes: Vec<u8>) {
        self.sends.push(Output::Send { peer, bytes });
    }
}

/// An answer's part with its entries' writers checked.
enum Checked {
    Split(u16),
    Leaf {
        complete: bool,
        entries: Vec<(Entry, [u8; 32])>,
    },
}

impl Replica {
    /// Boots the replica of node `id` from the records of its keyed store, in any order.
    ///
    /// A record that does not decode, whose key is not its entry's, or whose entry breaks a
    /// rule (an owned key by another writer, a writer that is no node id) is answered with
    /// [`Output::Forget`]; so are records past [`MAX_ENTRIES`]. Nothing else is output. Fails
    /// only with [`Error::Config`].
    pub fn boot<I>(
        config: Config,
        id: NodeId,
        stored: I,
        now: Time,
    ) -> Result<(Self, Vec<Output>), Error>
    where
        I: IntoIterator<Item = (Vec<u8>, Vec<u8>)>,
    {
        config.check()?;
        let mut writers = BTreeMap::new();
        writers.insert(*id.as_bytes(), id);
        let mut replica = Self {
            config,
            id,
            now,
            clock: 0,
            entries: BTreeMap::new(),
            root: Acc::default(),
            one: [Acc::default(); 16],
            two: alloc::vec![Acc::default(); 256],
            members: BTreeMap::new(),
            writers,
            links: BTreeMap::new(),
            session: None,
            last_peer: None,
            announced: None,
            dirty: false,
        };
        let mut out = Out::default();
        for (key, bytes) in stored {
            let entry = Raw::decode_stored(&bytes)
                .ok()
                .filter(|raw| raw.key == key)
                .and_then(|raw| replica.check(raw));
            let kept = match entry {
                Some((entry, hash)) => {
                    replica.clock = replica.clock.max(entry.version().counter());
                    let kh = key_hash(entry.key());
                    match replica.entries.get(&kh) {
                        Some(held) => {
                            if entry.beats(&held.entry) {
                                replica.place(kh, entry, hash);
                            }
                            true
                        }
                        None if replica.entries.len() < MAX_ENTRIES => {
                            replica.place(kh, entry, hash);
                            true
                        }
                        None => false,
                    }
                }
                None => false,
            };
            if !kept {
                out.stores.push(Output::Forget(key));
            }
        }
        let outputs = replica.finish(out);
        Ok((replica, outputs))
    }

    /// Handles one input at time `now` and returns what to do, in order.
    pub fn handle(&mut self, now: Time, input: Input) -> Vec<Output> {
        self.now = self.now.max(now);
        let mut out = Out::default();
        self.run_timers(&mut out);
        match input {
            Input::Tick => {}
            Input::Members(members) => self.on_members(members, &mut out),
            Input::PeerUp(peer) => self.peer_up(peer, &mut out),
            Input::PeerDown(peer) => self.peer_down(peer, &mut out),
            Input::Message { peer, bytes } => self.message(peer, &bytes, &mut out),
            Input::Write { changes, wall } => self.write(changes, wall, &mut out),
        }
        if out.changed {
            if self.announce_due() {
                self.announce(&mut out);
            } else {
                self.dirty = true;
            }
        }
        self.finish(out)
    }

    /// When to call [`handle`](Self::handle) with [`Input::Tick`] if nothing else happens
    /// first: the next announcement of a change, or the moment an open ask is given up.
    pub fn next_deadline(&self) -> Option<Time> {
        let announce = self
            .announced
            .filter(|_| self.dirty)
            .map(|t| t.plus(self.config.announce));
        let patience = self
            .session
            .as_ref()
            .filter(|s| s.open.is_some())
            .map(|s| s.asked.plus(self.config.patience));
        match (announce, patience) {
            (Some(a), Some(p)) => Some(a.min(p)),
            (a, p) => a.or(p),
        }
    }

    /// This node's id.
    pub fn node_id(&self) -> NodeId {
        self.id
    }

    /// The entry under `key`, if any. A deleted key has an entry whose value is `None` (a
    /// tombstone).
    pub fn get(&self, key: &[u8]) -> Option<&Entry> {
        self.entries.get(&key_hash(key)).map(|h| &h.entry)
    }

    /// Every entry, tombstones included, in the order of their key hashes.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values().map(|h| &h.entry)
    }

    /// How many keys the map holds, tombstones included.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the map holds no key at all.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The digest of the whole map. Nodes holding the same entries have the same digest.
    pub fn digest(&self) -> MapDigest {
        MapDigest::from_bytes(self.root.xor)
    }

    // ---- The map. ----

    fn count(&self) -> u64 {
        self.root.count
    }

    fn is_member(&self, peer: &NodeId) -> bool {
        self.members.contains_key(peer.as_bytes())
    }

    /// The node id that `bytes` name: this node, a member, a writer checked before, or bytes
    /// that check out as a node id now. `None` if they are no node id.
    fn writer(&mut self, bytes: &[u8; 32]) -> Option<NodeId> {
        if let Some(id) = self.members.get(bytes).or_else(|| self.writers.get(bytes)) {
            return Some(*id);
        }
        let id = NodeId::from_bytes(*bytes).ok()?;
        if self.writers.len() < MAX_WRITERS {
            self.writers.insert(*bytes, id);
        }
        Some(id)
    }

    fn check(&mut self, raw: Raw) -> Option<(Entry, [u8; 32])> {
        let writer = self.writer(&raw.writer)?;
        Some((
            Entry::new(raw.key, Version::new(raw.counter, writer), raw.value),
            raw.hash,
        ))
    }

    fn check_all(&mut self, raws: Vec<Raw>) -> Option<Vec<(Entry, [u8; 32])>> {
        raws.into_iter().map(|raw| self.check(raw)).collect()
    }

    /// Puts `entry` in place under its key hash and keeps the top digests up to date.
    fn place(&mut self, kh: [u8; 32], entry: Entry, hash: [u8; 32]) {
        let one = usize::from(nibble(&kh, 0));
        let two = usize::from(kh.first().copied().unwrap_or(0));
        if let Some(old) = self.entries.insert(kh, Held { entry, hash }) {
            self.root.remove(&old.hash);
            if let Some(a) = self.one.get_mut(one) {
                a.remove(&old.hash);
            }
            if let Some(a) = self.two.get_mut(two) {
                a.remove(&old.hash);
            }
        }
        self.root.add(&hash);
        if let Some(a) = self.one.get_mut(one) {
            a.add(&hash);
        }
        if let Some(a) = self.two.get_mut(two) {
            a.add(&hash);
        }
    }

    /// Takes in an entry from a peer: the clock moves past its counter, and it goes in if it
    /// beats what is held. Returns whether the map changed.
    fn merge(&mut self, entry: Entry, hash: [u8; 32], out: &mut Out) -> bool {
        self.clock = self.clock.max(entry.version().counter());
        let kh = key_hash(entry.key());
        match self.entries.get(&kh) {
            Some(held) if !entry.beats(&held.entry) => return false,
            None if self.entries.len() >= MAX_ENTRIES => return false,
            _ => {}
        }
        self.keep(kh, entry, hash, out);
        true
    }

    /// Places an entry that won, stores it, and reports the change.
    fn keep(&mut self, kh: [u8; 32], entry: Entry, hash: [u8; 32], out: &mut Out) {
        let key = entry.key().to_vec();
        out.stores.push(Output::Store {
            key: key.clone(),
            bytes: stored(&entry.encode()),
        });
        out.events.push(Event::Changed(key));
        out.changed = true;
        self.place(kh, entry, hash);
    }

    // ---- Local writes. ----

    fn write(&mut self, changes: Vec<Change>, wall: Wall, out: &mut Out) {
        let reply = match self.try_write(changes, wall, out) {
            Ok(versions) => Reply::Written(versions),
            Err(e) => Reply::Refused(e),
        };
        out.reply = Some(reply);
    }

    fn try_write(
        &mut self,
        changes: Vec<Change>,
        wall: Wall,
        out: &mut Out,
    ) -> Result<Vec<Version>, Error> {
        let mut new_keys = BTreeSet::new();
        for change in &changes {
            match layout(change.key())? {
                Layout::Owned(owner) if owner != *self.id.as_bytes() => {
                    return Err(Error::NotOwner);
                }
                _ => {}
            }
            if change.value().is_some_and(|v| v.len() > MAX_VALUE) {
                return Err(Error::Value);
            }
            let kh = key_hash(change.key());
            if !self.entries.contains_key(&kh) {
                new_keys.insert(kh);
            }
        }
        if self.entries.len().saturating_add(new_keys.len()) > MAX_ENTRIES {
            return Err(Error::Full);
        }
        // The first change takes the greater of the clock plus one and the reading's floor, the
        // next ones the counters after it: the clock moves to just below the first.
        let n = u64::try_from(changes.len()).map_err(|_| Error::Exhausted)?;
        let base = self.clock.max(wall.floor().saturating_sub(1));
        base.checked_add(n).ok_or(Error::Exhausted)?;
        self.clock = base;
        let mut versions = Vec::with_capacity(changes.len());
        let mut pushed = Vec::with_capacity(changes.len());
        for change in changes {
            self.clock = self.clock.saturating_add(1);
            let version = Version::new(self.clock, self.id);
            let (key, value) = change.into_parts();
            let entry = Entry::new(key, version, value);
            let encoded = entry.encode();
            let hash = entry_hash(&encoded);
            self.keep(key_hash(entry.key()), entry, hash, out);
            versions.push(version);
            pushed.push(encoded);
        }
        let peers: Vec<NodeId> = self.member_peers().collect();
        for batch in batches(&pushed) {
            let bytes = push(batch);
            for peer in &peers {
                out.send(*peer, bytes.clone());
            }
        }
        Ok(versions)
    }

    fn member_peers(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.links
            .keys()
            .filter(|p| self.members.contains_key(p.as_bytes()))
            .copied()
    }

    // ---- Members and links. ----

    fn on_members(&mut self, members: Vec<NodeId>, out: &mut Out) {
        let mut map: BTreeMap<[u8; 32], NodeId> =
            members.into_iter().map(|m| (*m.as_bytes(), m)).collect();
        if !map.contains_key(self.id.as_bytes()) {
            map.clear();
        }
        let old = core::mem::replace(&mut self.members, map);
        let own = self.digest();
        let count = self.count();
        for (peer, link) in &mut self.links {
            let was = old.contains_key(peer.as_bytes());
            let is = self.members.contains_key(peer.as_bytes());
            if was && !is {
                *link = Link::default();
            } else if is && !was {
                *link = Link::default();
                link.told = Some(own);
                out.send(*peer, root(&own, count, true));
            }
        }
        if self
            .session
            .as_ref()
            .is_some_and(|s| !self.members.contains_key(s.peer.as_bytes()))
        {
            self.drop_session();
        }
        self.maybe_start(out);
    }

    fn peer_up(&mut self, peer: NodeId, out: &mut Out) {
        if peer == self.id {
            return;
        }
        let mut link = Link::default();
        if self.is_member(&peer) {
            let own = self.digest();
            link.told = Some(own);
            out.send(peer, root(&own, self.count(), true));
        }
        self.links.insert(peer, link);
        if self.session.as_ref().is_some_and(|s| s.peer == peer) {
            self.drop_session();
        }
        self.maybe_start(out);
    }

    fn peer_down(&mut self, peer: NodeId, out: &mut Out) {
        if self.links.remove(&peer).is_none() {
            return;
        }
        if self.session.as_ref().is_some_and(|s| s.peer == peer) {
            self.drop_session();
        }
        self.maybe_start(out);
    }

    // ---- Announcing the root. ----

    fn announce_due(&self) -> bool {
        self.announced
            .is_none_or(|t| self.now >= t.plus(self.config.announce))
    }

    /// Tells every member peer the map's digest, unless it was the last thing told.
    fn announce(&mut self, out: &mut Out) {
        let own = self.digest();
        let count = self.count();
        for (peer, link) in &mut self.links {
            if self.members.contains_key(peer.as_bytes()) && link.told != Some(own) {
                link.told = Some(own);
                out.send(*peer, root(&own, count, false));
            }
        }
        self.announced = Some(self.now);
        self.dirty = false;
    }

    fn run_timers(&mut self, out: &mut Out) {
        if self.dirty && self.announce_due() {
            self.announce(out);
        }
        let patience = self.config.patience;
        let given_up = self
            .session
            .as_ref()
            .is_some_and(|s| s.open.is_some() && self.now >= s.asked.plus(patience));
        if given_up {
            // Given up, not settled: the peer is worth asking again if it still differs.
            let own = self.digest();
            if let Some(s) = self.session.take() {
                self.last_peer = Some(s.peer);
                if let Some(link) = self.links.get_mut(&s.peer) {
                    link.stale = link.theirs.is_some_and(|t| t != own);
                }
            }
            self.maybe_start(out);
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
            Message::Root { digest, reply, .. } => self.on_root(peer, digest, reply, out),
            Message::Push(raws) => {
                // Every writer must be a node id, or the message is dropped whole.
                let Some(entries) = self.check_all(raws) else {
                    return;
                };
                for (entry, hash) in entries {
                    self.merge(entry, hash, out);
                }
            }
            Message::Ask(items) => {
                let bytes = self.answer(&items);
                out.send(peer, bytes);
            }
            Message::Answer { digest, parts, .. } => self.on_answer(peer, digest, parts, out),
        }
    }

    /// A peer's root. One sent as the peer began to count this node a member asks for this
    /// node's root in reply: whatever this node sent before may have reached the peer while
    /// it did not, and been dropped.
    fn on_root(&mut self, peer: NodeId, digest: MapDigest, reply: bool, out: &mut Out) {
        let own = self.digest();
        let count = self.count();
        if let Some(link) = self.links.get_mut(&peer) {
            link.theirs = Some(digest);
            link.stale = digest != own;
            if reply {
                link.told = Some(own);
                out.send(peer, root(&own, count, false));
            }
        }
        self.maybe_start(out);
    }

    /// The digest and count of a branch, and of each of its children.
    fn split(&self, branch: &Branch) -> (Acc, [Acc; 16]) {
        match branch.depth() {
            0 => (self.root, self.one),
            1 => {
                let i = branch.index();
                let mut children = [Acc::default(); 16];
                let from = i.saturating_mul(16);
                if let Some(level) = self.two.get(from..from.saturating_add(16)) {
                    children.copy_from_slice(level);
                }
                (self.one.get(i).copied().unwrap_or_default(), children)
            }
            depth => {
                let (lo, hi) = branch.range();
                let mut total = Acc::default();
                let mut children = [Acc::default(); 16];
                for (kh, held) in self.entries.range(lo..=hi) {
                    total.add(&held.hash);
                    if depth < MAX_DEPTH
                        && let Some(c) = children.get_mut(usize::from(nibble(kh, depth)))
                    {
                        c.add(&held.hash);
                    }
                }
                (total, children)
            }
        }
    }

    /// How many entries a branch holds.
    fn count_in(&self, branch: &Branch) -> u64 {
        match branch.depth() {
            0 => self.root.count,
            1 => self.one.get(branch.index()).map_or(0, |a| a.count),
            2 => self.two.get(branch.index()).map_or(0, |a| a.count),
            _ => {
                let (lo, hi) = branch.range();
                let n = self.entries.range(lo..=hi).count();
                u64::try_from(n).unwrap_or(u64::MAX)
            }
        }
    }

    /// What this node asks about `branch`: its entries' summaries if it holds few there,
    /// otherwise its children's short digests.
    fn item_for(&self, branch: Branch) -> Item {
        if branch.depth() >= MAX_DEPTH || self.count_in(&branch) <= LEAF {
            let (lo, hi) = branch.range();
            let summaries = self
                .entries
                .range(lo..=hi)
                .map(|(kh, held)| Summary {
                    key_hash: *kh,
                    counter: held.entry.version().counter(),
                    writer: *held.entry.version().writer().as_bytes(),
                })
                .collect();
            Item::Leaf { branch, summaries }
        } else {
            let (_, children) = self.split(&branch);
            Item::Split {
                branch,
                children: children.map(|c| (c.count > 0).then(|| c.short())),
            }
        }
    }

    /// The one answer to an ask: for each item in order, the children that differ (where this
    /// node holds entries) or the entries the asker lacks, as many as fit in one message.
    fn answer(&self, items: &[Item]) -> Vec<u8> {
        let mut size = ANSWER_HEADER;
        let mut parts = Vec::new();
        for item in items {
            match item {
                Item::Split { branch, children } => {
                    let next = size.saturating_add(SPLIT_PART);
                    if next > MAX_MESSAGE {
                        break;
                    }
                    size = next;
                    let (_, mine) = self.split(branch);
                    let mut bits = 0u16;
                    for (n, (m, theirs)) in mine.iter().zip(children).enumerate() {
                        if m.count > 0 && *theirs != Some(m.short()) {
                            bits |= 1 << n;
                        }
                    }
                    parts.push(OutPart::Split(bits));
                }
                Item::Leaf { branch, summaries } => {
                    let next = size.saturating_add(LEAF_PART);
                    if next > MAX_MESSAGE {
                        break;
                    }
                    size = next;
                    let (lo, hi) = branch.range();
                    let mut entries = Vec::new();
                    let mut complete = true;
                    for (kh, held) in self.entries.range(lo..=hi) {
                        let version = held.entry.version();
                        let needed = match summaries.binary_search_by(|s| s.key_hash.cmp(kh)) {
                            Ok(i) => summaries.get(i).is_some_and(|s| {
                                version.cmp_raw(s.counter, &s.writer) == Ordering::Greater
                            }),
                            Err(_) => true,
                        };
                        if !needed {
                            continue;
                        }
                        let next = size.saturating_add(held.entry.encoded_len());
                        if next > MAX_MESSAGE || entries.len() >= usize::from(u16::MAX) {
                            complete = false;
                            break;
                        }
                        size = next;
                        entries.push(held.entry.encode());
                    }
                    parts.push(OutPart::Leaf { complete, entries });
                    if !complete {
                        break;
                    }
                }
            }
        }
        answer(&self.digest(), self.count(), &parts)
    }

    fn on_answer(&mut self, peer: NodeId, digest: MapDigest, parts: Vec<Part>, out: &mut Out) {
        // Every writer must be a node id, or the message is dropped whole.
        let mut checked = Vec::with_capacity(parts.len());
        for part in parts {
            checked.push(match part {
                Part::Split(bits) => Checked::Split(bits),
                Part::Leaf { complete, entries } => {
                    let Some(entries) = self.check_all(entries) else {
                        return;
                    };
                    Checked::Leaf { complete, entries }
                }
            });
        }
        if let Some(link) = self.links.get_mut(&peer) {
            link.theirs = Some(digest);
        }
        let open = match &self.session {
            Some(s) if s.peer == peer => s.open.clone(),
            _ => None,
        };
        let Some(open) = open else {
            // A late answer, to an ask given up: its entries are as good as any.
            for part in checked {
                if let Checked::Leaf { entries, .. } = part {
                    for (entry, hash) in entries {
                        self.merge(entry, hash, out);
                    }
                }
            }
            return;
        };
        let matches = checked.len() <= open.len()
            && checked.iter().zip(&open).all(|(part, (_, split))| {
                matches!(
                    (part, split),
                    (Checked::Split(_), true) | (Checked::Leaf { .. }, false)
                )
            });
        if !matches {
            // Not an answer to our ask: dropped; the ask is given up after the patience.
            return;
        }
        let Some(mut session) = self.session.take() else {
            return;
        };
        session.open = None;
        // An answer makes progress if it settles some item or brings some entry. One that does
        // not (which an honest peer never sends) ends the session: what it left open is
        // dropped, and not asked again until the peer's digest moves.
        let progress = checked.iter().any(|part| match part {
            Checked::Split(_) => true,
            Checked::Leaf { complete, entries } => *complete || !entries.is_empty(),
        });
        let mut parts = checked.into_iter();
        for (branch, _) in open {
            let mut next = Vec::new();
            match parts.next() {
                Some(Checked::Split(bits)) => {
                    next.extend(
                        (0..16u8)
                            .filter(|n| bits & (1 << n) != 0)
                            .filter_map(|n| branch.child(n)),
                    );
                }
                Some(Checked::Leaf { complete, entries }) => {
                    for (entry, hash) in entries {
                        if self.merge(entry, hash, out) {
                            session.gained = true;
                        }
                    }
                    // Cut to fit: ask again.
                    if !complete {
                        next.push(branch);
                    }
                }
                // Not reached before the answer was full: ask again.
                None => next.push(branch),
            }
            if !progress {
                session.whole = false;
                session.stuck = true;
                next.clear();
            }
            for b in next {
                if session.queue.len() < MAX_QUEUE {
                    session.queue.push_back(b);
                } else {
                    session.whole = false;
                }
            }
        }
        self.session = Some(session);
        self.next_ask(out);
    }

    // ---- Repair sessions. ----

    fn drop_session(&mut self) {
        if let Some(s) = self.session.take() {
            self.last_peer = Some(s.peer);
        }
    }

    /// Starts a session with the next member peer, round from the last one, whose digest
    /// differs and that may teach this node something. One session at a time.
    fn maybe_start(&mut self, out: &mut Out) {
        if self.session.is_some() {
            return;
        }
        let own = self.digest();
        let candidate = |(peer, link): (&NodeId, &Link)| {
            (link.stale
                && link.theirs.is_some_and(|t| t != own)
                && self.members.contains_key(peer.as_bytes()))
            .then_some(*peer)
        };
        let after = self.last_peer.and_then(|last| {
            self.links
                .range((
                    core::ops::Bound::Excluded(last),
                    core::ops::Bound::Unbounded,
                ))
                .find_map(candidate)
        });
        let Some(peer) = after.or_else(|| self.links.iter().find_map(candidate)) else {
            return;
        };
        let start = self.links.get_mut(&peer).and_then(|link| {
            link.stale = false;
            link.theirs
        });
        self.session = Some(Session {
            peer,
            queue: VecDeque::from([Branch::ROOT]),
            open: None,
            asked: self.now,
            gained: false,
            whole: true,
            stuck: false,
            start,
        });
        self.next_ask(out);
    }

    /// Sends the next ask of the session, or ends it if nothing is left to ask.
    fn next_ask(&mut self, out: &mut Out) {
        let Some(mut session) = self.session.take() else {
            return;
        };
        let mut items = Vec::new();
        let mut size = LIST_HEADER;
        while let Some(branch) = session.queue.front().copied() {
            let item = self.item_for(branch);
            let next = size.saturating_add(item.encoded_len());
            if next > MAX_MESSAGE || items.len() >= usize::from(u16::MAX) {
                break;
            }
            size = next;
            items.push(item);
            session.queue.pop_front();
        }
        if items.is_empty() {
            self.end_session(session, out);
            return;
        }
        session.open = Some(items.iter().map(|i| (i.branch(), i.is_split())).collect());
        session.asked = self.now;
        out.send(session.peer, ask(&items));
        self.session = Some(session);
    }

    /// After a session: the peer is worth another one only if it still differs and this one
    /// gained something or the peer's digest moved meanwhile. A whole session against a peer
    /// whose digest did not move has brought this node everything that map holds, so every
    /// other peer that announced the same digest has nothing more for it either. Then the next
    /// session starts.
    fn end_session(&mut self, session: Session, out: &mut Out) {
        self.last_peer = Some(session.peer);
        let own = self.digest();
        let mut settled = None;
        if let Some(link) = self.links.get_mut(&session.peer) {
            let differs = link.theirs.is_some_and(|t| t != own);
            let moved = link.theirs != session.start;
            // A session that dropped branches (its queue was full) is worth another, unless
            // the peer stopped making progress.
            let dropped = !session.whole && !session.stuck;
            link.stale = differs && (session.gained || moved || dropped);
            if session.whole && !moved {
                settled = session.start;
            }
        }
        if let Some(digest) = settled {
            for link in self.links.values_mut() {
                if link.theirs == Some(digest) {
                    link.stale = false;
                }
            }
        }
        self.maybe_start(out);
    }

    /// Puts one call's outputs in order: stores and forgets, the reply, sends, events.
    fn finish(&mut self, out: Out) -> Vec<Output> {
        let mut outputs = out.stores;
        outputs.extend(out.reply.map(Output::Reply));
        outputs.extend(out.sends);
        outputs.extend(out.events.into_iter().map(Output::Event));
        outputs
    }
}

/// Splits encoded entries into runs that each fit one push message.
fn batches(entries: &[Vec<u8>]) -> Vec<&[Vec<u8>]> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut size = LIST_HEADER;
    for (i, entry) in entries.iter().enumerate() {
        let next = size.saturating_add(entry.len());
        let count = i.saturating_sub(start);
        if (next > MAX_MESSAGE || count >= usize::from(u16::MAX)) && i > start {
            out.extend(entries.get(start..i));
            start = i;
            size = LIST_HEADER.saturating_add(entry.len());
        } else {
            size = next;
        }
    }
    if start < entries.len() {
        out.extend(entries.get(start..));
    }
    out
}

// The largest entry fits one answer with room to spare, so every answer makes progress.
const _: () = assert!(
    encoded_len(crate::MAX_KEY, Some(MAX_VALUE)).saturating_add(ANSWER_HEADER + LEAF_PART)
        <= MAX_MESSAGE
);

impl fmt::Debug for Replica {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Replica")
            .field("id", &self.id)
            .field("entries", &self.entries.len())
            .field("clock", &self.clock)
            .field("digest", &self.digest())
            .field("members", &self.members.len())
            .field("links", &self.links.len())
            .finish_non_exhaustive()
    }
}
