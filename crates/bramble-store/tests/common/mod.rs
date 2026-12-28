//! Shared test helpers: a small deterministic network of stores, each with an object disk and a
//! small last-writer-wins index standing in for the shared map, and a hand encoder for messages
//! written from `docs/protocol.md`, independent of the crate.
#![allow(dead_code, reason = "each test binary uses a different part")]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use bramble_keys::{NodeId, SecretKey};
use bramble_state::Time;
use bramble_store::{
    Config, ContentType, Event, Health, IndexRecord, Input, List, ObjectHash, Output, Reply, Store,
    index_key,
};
use proptest::test_runner::Config as ProptestConfig;
use sha2::{Digest as _, Sha256};

/// `cases` cases unless `PROPTEST_CASES` says otherwise. No failure files: the wasm runs have
/// no file system, and failing seeds are printed anyway.
pub(crate) fn config(cases: u32) -> ProptestConfig {
    let cases = match std::env::var("PROPTEST_CASES") {
        Ok(_) => ProptestConfig::default().cases,
        Err(_) => cases,
    };
    ProptestConfig {
        cases,
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

pub(crate) fn id_of(i: usize) -> NodeId {
    SecretKey::from_bytes(&[u8::try_from(i + 1).unwrap(); 32]).node_id()
}

pub(crate) fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// An object's bytes, made from a name and a size, so tests can name objects briefly.
pub(crate) fn object(name: &str, size: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(size);
    let mut block = sha256(name.as_bytes());
    while out.len() < size {
        out.extend_from_slice(&block);
        block = sha256(&block);
    }
    out.truncate(size);
    out
}

/// Placement as `docs/protocol.md` states it, computed here independently: rank the eligible
/// nodes by SHA-256("bramble-store place" 00 ‖ hash ‖ node id), highest first.
pub(crate) fn ranked(hash: &ObjectHash, nodes: &[NodeId]) -> Vec<NodeId> {
    let mut scored: Vec<([u8; 32], NodeId)> = nodes
        .iter()
        .map(|n| {
            let mut h = Sha256::new();
            h.update(b"bramble-store place\0");
            h.update(hash.as_bytes());
            h.update(n.as_bytes());
            (h.finalize().into(), *n)
        })
        .collect();
    scored.sort_by(|a, b| b.cmp(a));
    scored.into_iter().map(|(_, n)| n).collect()
}

/// A version in the stand-in map: (counter, writer bytes); the greater wins, then the value.
type Version = (u64, [u8; 32]);

/// One message on a directed link: for the store, or an index entry for the stand-in map.
#[derive(Clone, Debug)]
pub(crate) enum Msg {
    Store(Vec<u8>),
    Index {
        key: Vec<u8>,
        version: Version,
        value: Option<Vec<u8>>,
    },
}

/// One slot: a store (or none while crashed), its object disk, and its copy of the index.
pub(crate) struct Slot {
    pub(crate) store: Option<Store>,
    pub(crate) id: NodeId,
    pub(crate) disk: BTreeMap<ObjectHash, Vec<u8>>,
    pub(crate) map: BTreeMap<Vec<u8>, (Version, Option<Vec<u8>>)>,
    pub(crate) clock: u64,
    /// How many bytes the object disk takes in all; a keep past it fails.
    pub(crate) quota: Option<u64>,
}

/// A network of stores with a controllable clock and links that can be cut.
///
/// Every node is a member and up unless the test says otherwise. Delivery has no delay: each
/// directed link is a queue, and each node has a local queue for the answers its host gives
/// (reads, index writes). The network picks which non-empty queue goes next using `noise`, so
/// order is kept per queue and any interleaving across queues can be produced.
pub(crate) struct Net {
    pub(crate) now: u64,
    pub(crate) config: Config,
    pub(crate) slots: Vec<Slot>,
    up: BTreeSet<(usize, usize)>,
    queues: BTreeMap<(usize, usize), VecDeque<Msg>>,
    local: BTreeMap<usize, VecDeque<Input>>,
    pub(crate) replies: BTreeMap<u64, (usize, Reply)>,
    /// The parts each get of a large object was handed, in order.
    pub(crate) parts: BTreeMap<u64, Vec<u8>>,
    /// Gets whose consumer does not ask for the next part by itself.
    pub(crate) held_back: BTreeSet<u64>,
    /// Whether the disk answers a keep in the call that made it (as the node's does), or later,
    /// in an order the noise picks (so a crash can come between a keep and its answer).
    pub(crate) keep_later: bool,
    pub(crate) events: Vec<(usize, Event)>,
    /// Bytes sent on the store channel, and object bytes in data items.
    pub(crate) sent: u64,
    pub(crate) messages: u64,
    /// Every store message sent: sender and bytes, in order.
    pub(crate) log: Vec<(usize, Vec<u8>)>,
    noise: Vec<u32>,
    cursor: usize,
    next_request: u64,
    writes: u64,
}

pub(crate) fn pair(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

impl Net {
    pub(crate) fn new(n: usize) -> Self {
        Self::with_config(n, Config::default())
    }

    pub(crate) fn with_config(n: usize, config: Config) -> Self {
        let mut net = Self {
            now: 0,
            config,
            slots: Vec::new(),
            up: BTreeSet::new(),
            queues: BTreeMap::new(),
            local: BTreeMap::new(),
            replies: BTreeMap::new(),
            parts: BTreeMap::new(),
            held_back: BTreeSet::new(),
            keep_later: false,
            events: Vec::new(),
            sent: 0,
            messages: 0,
            log: Vec::new(),
            noise: Vec::new(),
            cursor: 0,
            next_request: 1,
            writes: 0,
        };
        for i in 0..n {
            net.slots.push(Slot {
                store: None,
                id: id_of(i),
                disk: BTreeMap::new(),
                map: BTreeMap::new(),
                clock: 0,
                quota: None,
            });
        }
        for i in 0..n {
            net.boot(i);
        }
        net
    }

    pub(crate) fn with_noise(mut self, noise: Vec<u32>) -> Self {
        self.noise = noise;
        self
    }

    pub(crate) fn ids(&self) -> Vec<NodeId> {
        self.slots.iter().map(|s| s.id).collect()
    }

    pub(crate) fn len(&self) -> usize {
        self.slots.len()
    }

    pub(crate) fn store(&self, i: usize) -> &Store {
        self.slots[i].store.as_ref().unwrap()
    }

    fn index_of(&self, id: &NodeId) -> Option<usize> {
        self.slots.iter().position(|s| s.id == *id)
    }

    /// Boots node `i` from its disk and its map, as a member that sees every other node up.
    pub(crate) fn boot(&mut self, i: usize) {
        let held: Vec<(ObjectHash, u32)> = self.slots[i]
            .disk
            .iter()
            .map(|(h, b)| (*h, u32::try_from(b.len()).unwrap()))
            .collect();
        let store = Store::boot(
            self.config,
            self.slots[i].id,
            held,
            Time::from_millis(self.now),
        )
        .unwrap();
        self.slots[i].store = Some(store);
        let ids = self.ids();
        self.apply(i, Input::Members(ids.clone()));
        for (j, id) in ids.iter().enumerate() {
            if j != i {
                self.apply(
                    i,
                    Input::Health {
                        node: *id,
                        health: Health::Up,
                    },
                );
            }
        }
        let records: Vec<IndexRecord> = self.slots[i]
            .map
            .iter()
            .map(|(k, ((_, w), v))| IndexRecord {
                key: k.clone(),
                value: v.clone(),
                writer: NodeId::from_bytes(*w).unwrap(),
            })
            .collect();
        self.apply(i, Input::Index(records));
    }

    /// Node `i` crashes: its memory is gone; its disk and map stay.
    pub(crate) fn crash(&mut self, i: usize) {
        self.slots[i].store = None;
        self.local.remove(&i);
        let links: Vec<(usize, usize)> = self
            .up
            .iter()
            .filter(|&&(a, b)| a == i || b == i)
            .copied()
            .collect();
        for (a, b) in links {
            self.disconnect(a, b);
        }
    }

    /// Hands `input` to node `i` (if it runs) and carries out its outputs.
    pub(crate) fn apply(&mut self, i: usize, input: Input) -> Vec<Output> {
        let now = Time::from_millis(self.now);
        let Some(store) = self.slots[i].store.as_mut() else {
            return Vec::new();
        };
        let held = |s: &Store| (s.held().copied().collect::<Vec<_>>(), s.held_changes());
        let (was, count) = held(store);
        let outputs = store.handle(now, input);
        let (is, counted) = held(store);
        assert!(
            is == was || counted != count,
            "held changed and its count did not"
        );
        self.route(i, outputs.clone());
        outputs
    }

    fn route(&mut self, i: usize, outputs: Vec<Output>) {
        let mut answers = Vec::new();
        for output in outputs {
            match output {
                Output::Keep { hash, bytes } => {
                    assert_eq!(
                        ObjectHash::from_bytes(sha256(&bytes)),
                        hash,
                        "kept wrong bytes"
                    );
                    let used: u64 = self.slots[i].disk.values().map(|b| b.len() as u64).sum();
                    let fits = self.slots[i]
                        .quota
                        .is_none_or(|q| used + bytes.len() as u64 <= q);
                    let answer = if fits {
                        self.slots[i].disk.insert(hash, bytes);
                        Input::Kept(hash)
                    } else {
                        Input::KeepFailed(hash)
                    };
                    if self.keep_later {
                        self.local.entry(i).or_default().push_back(answer);
                    } else {
                        answers.push(answer);
                    }
                }
                Output::Drop(hash) => {
                    self.slots[i].disk.remove(&hash);
                }
                Output::Read {
                    read,
                    hash,
                    offset,
                    len,
                } => {
                    let bytes = self.slots[i].disk.get(&hash).and_then(|b| {
                        let start = usize::try_from(offset).unwrap();
                        let end = (start + usize::try_from(len).unwrap()).min(b.len());
                        b.get(start..end).map(<[u8]>::to_vec)
                    });
                    self.local
                        .entry(i)
                        .or_default()
                        .push_back(Input::Loaded { read, bytes });
                }
                Output::Index { request, change } => {
                    // Versions follow the order writes are made in, across the whole network,
                    // so the index a script ends with does not depend on delivery order.
                    self.writes += 1;
                    self.slots[i].clock = self.slots[i].clock.max(self.writes);
                    let version = (self.slots[i].clock, *self.slots[i].id.as_bytes());
                    let key = change.key().to_vec();
                    let value = change.value().map(<[u8]>::to_vec);
                    self.merge(i, key.clone(), version, value.clone());
                    for j in 0..self.len() {
                        if j != i && self.up.contains(&pair(i, j)) {
                            self.queues
                                .entry((i, j))
                                .or_default()
                                .push_back(Msg::Index {
                                    key: key.clone(),
                                    version,
                                    value: value.clone(),
                                });
                        }
                    }
                    self.local.entry(i).or_default().push_back(Input::Indexed {
                        request,
                        written: true,
                    });
                }
                Output::Send { peer, bytes } => {
                    self.sent += bytes.len() as u64;
                    self.messages += 1;
                    self.log.push((i, bytes.clone()));
                    if let Some(j) = self.index_of(&peer)
                        && self.up.contains(&pair(i, j))
                    {
                        self.queues
                            .entry((i, j))
                            .or_default()
                            .push_back(Msg::Store(bytes));
                    }
                }
                Output::Reply { request, reply } => {
                    self.replies.insert(request, (i, reply));
                }
                Output::Part { request, bytes } => {
                    self.parts
                        .entry(request)
                        .or_default()
                        .extend_from_slice(&bytes);
                    if !self.held_back.contains(&request) {
                        self.local
                            .entry(i)
                            .or_default()
                            .push_back(Input::GetMore { request });
                    }
                }
                Output::Event(event) => self.events.push((i, event)),
                _ => unreachable!("an output this harness does not know"),
            }
        }
        for answer in answers {
            self.apply(i, answer);
        }
    }

    /// Takes an index entry into node `i`'s map; if it wins, the store is told.
    fn merge(&mut self, i: usize, key: Vec<u8>, version: Version, value: Option<Vec<u8>>) {
        let slot = &mut self.slots[i];
        slot.clock = slot.clock.max(version.0);
        let new = (version, value.clone());
        if slot.map.get(&key).is_some_and(|held| *held >= new) {
            return;
        }
        slot.map.insert(key.clone(), new);
        let record = IndexRecord {
            key,
            value,
            writer: NodeId::from_bytes(version.1).unwrap(),
        };
        self.apply(i, Input::Index(vec![record]));
    }

    pub(crate) fn connect(&mut self, a: usize, b: usize) {
        if a == b || self.up.contains(&pair(a, b)) {
            return;
        }
        if self.slots[a].store.is_none() || self.slots[b].store.is_none() {
            return;
        }
        self.up.insert(pair(a, b));
        let (ia, ib) = (self.slots[a].id, self.slots[b].id);
        self.apply(a, Input::PeerUp(ib));
        self.apply(b, Input::PeerUp(ia));
        // The stand-in map repairs by sending its whole content each way.
        for (from, to) in [(a, b), (b, a)] {
            let entries: Vec<Msg> = self.slots[from]
                .map
                .iter()
                .map(|(k, (v, val))| Msg::Index {
                    key: k.clone(),
                    version: *v,
                    value: val.clone(),
                })
                .collect();
            self.queues.entry((from, to)).or_default().extend(entries);
        }
    }

    pub(crate) fn connect_all(&mut self) {
        for a in 0..self.len() {
            for b in a + 1..self.len() {
                self.connect(a, b);
            }
        }
    }

    pub(crate) fn disconnect(&mut self, a: usize, b: usize) {
        if !self.up.remove(&pair(a, b)) {
            return;
        }
        self.queues.remove(&(a, b));
        self.queues.remove(&(b, a));
        let (ia, ib) = (self.slots[a].id, self.slots[b].id);
        self.apply(a, Input::PeerDown(ib));
        self.apply(b, Input::PeerDown(ia));
    }

    fn pick(&mut self, n: usize) -> usize {
        let r = self.noise.get(self.cursor).copied().unwrap_or(0) as usize;
        self.cursor += 1;
        r % n
    }

    /// Delivers one queued message or local answer, chosen by the noise. False if none.
    pub(crate) fn step(&mut self) -> bool {
        #[derive(Clone, Copy)]
        enum Q {
            Link(usize, usize),
            Local(usize),
        }
        let mut ready: Vec<Q> = self
            .queues
            .iter()
            .filter(|(_, q)| !q.is_empty())
            .map(|(&(a, b), _)| Q::Link(a, b))
            .collect();
        ready.extend(
            self.local
                .iter()
                .filter(|(_, q)| !q.is_empty())
                .map(|(&i, _)| Q::Local(i)),
        );
        if ready.is_empty() {
            return false;
        }
        let k = self.pick(ready.len());
        match ready[k] {
            Q::Link(a, b) => {
                let msg = self.queues.get_mut(&(a, b)).unwrap().pop_front().unwrap();
                let from = self.slots[a].id;
                match msg {
                    Msg::Store(bytes) => {
                        self.apply(b, Input::Message { peer: from, bytes });
                    }
                    Msg::Index {
                        key,
                        version,
                        value,
                    } => {
                        self.merge(b, key.clone(), version, value.clone());
                        // Spread on, as the shared map would.
                        for c in 0..self.len() {
                            if c != a && c != b && self.up.contains(&pair(b, c)) {
                                let held = self.slots[c].map.get(&key);
                                if held.is_none_or(|h| *h < (version, value.clone())) {
                                    self.queues
                                        .entry((b, c))
                                        .or_default()
                                        .push_back(Msg::Index {
                                            key: key.clone(),
                                            version,
                                            value: value.clone(),
                                        });
                                }
                            }
                        }
                    }
                }
            }
            Q::Local(i) => {
                let input = self.local.get_mut(&i).unwrap().pop_front().unwrap();
                self.apply(i, input);
            }
        }
        true
    }

    /// Delivers until nothing is queued, with no time passing.
    pub(crate) fn settle(&mut self) {
        let mut n = 0;
        while self.step() {
            n += 1;
            assert!(n < 5_000_000, "the network does not settle");
        }
    }

    /// Lets `ms` pass in steps, ticking every store at its deadline and settling between.
    pub(crate) fn advance(&mut self, ms: u64) {
        let end = self.now + ms;
        loop {
            self.settle();
            let next = (0..self.len())
                .filter_map(|i| self.slots[i].store.as_ref()?.next_deadline())
                .map(Time::as_millis)
                .filter(|&t| t <= end)
                .min();
            match next {
                Some(t) => {
                    self.now = self.now.max(t);
                    for i in 0..self.len() {
                        let due = self.slots[i]
                            .store
                            .as_ref()
                            .and_then(Store::next_deadline)
                            .is_some_and(|d| d.as_millis() <= self.now);
                        if due {
                            self.apply(i, Input::Tick);
                        }
                    }
                }
                None => break,
            }
        }
        self.now = end;
        for i in 0..self.len() {
            self.apply(i, Input::Tick);
        }
        self.settle();
    }

    fn request(&mut self) -> u64 {
        let r = self.next_request;
        self.next_request += 1;
        r
    }

    pub(crate) fn put(&mut self, i: usize, key: &str, bytes: Vec<u8>) -> u64 {
        self.put_typed(i, key, bytes, ContentType::DEFAULT)
    }

    /// A put with a content type.
    pub(crate) fn put_typed(&mut self, i: usize, key: &str, bytes: Vec<u8>, kind: &str) -> u64 {
        let request = self.request();
        self.apply(
            i,
            Input::Put {
                request,
                key: key.as_bytes().to_vec(),
                bytes,
                content_type: ContentType::new(kind).unwrap(),
            },
        );
        request
    }

    /// One page of node `i`'s listing, answered in the same call.
    pub(crate) fn list(&mut self, i: usize, list: List) -> Reply {
        let request = self.request();
        self.apply(i, Input::List { request, list });
        self.replies
            .remove(&request)
            .expect("a listing is answered at once")
            .1
    }

    pub(crate) fn get(&mut self, i: usize, key: &str) -> u64 {
        let request = self.request();
        self.apply(
            i,
            Input::Get {
                request,
                key: key.as_bytes().to_vec(),
            },
        );
        request
    }

    pub(crate) fn delete(&mut self, i: usize, key: &str) -> u64 {
        let request = self.request();
        self.apply(
            i,
            Input::Delete {
                request,
                key: key.as_bytes().to_vec(),
            },
        );
        request
    }

    /// What node `i`'s index names under `key`: a stat, answered in the same call.
    pub(crate) fn stat(&mut self, i: usize, key: &str) -> Reply {
        let request = self.request();
        self.apply(
            i,
            Input::Stat {
                request,
                key: key.as_bytes().to_vec(),
            },
        );
        self.replies
            .remove(&request)
            .expect("a stat is answered at once")
            .1
    }

    /// A get at node `i`, carried to its reply.
    pub(crate) fn read(&mut self, i: usize, key: &str) -> Reply {
        let request = self.get(i, key);
        self.settle();
        self.replies.remove(&request).expect("a get is answered").1
    }

    /// A get at node `i` carried to its end: the last reply, and the bytes it gave (a
    /// `Found`'s, or the parts of a large object).
    pub(crate) fn read_all(&mut self, i: usize, key: &str) -> (Reply, Vec<u8>) {
        let request = self.get(i, key);
        self.settle();
        let reply = self.replies.remove(&request).expect("a get is answered").1;
        let bytes = match &reply {
            Reply::Found { bytes, .. } => bytes.clone(),
            _ => self.parts.remove(&request).unwrap_or_default(),
        };
        (reply, bytes)
    }

    /// The nodes whose disks hold every file of an object with these bytes.
    pub(crate) fn whole_on(&self, bytes: &[u8]) -> BTreeSet<usize> {
        let (files, _) = files_of(bytes);
        (0..self.len())
            .filter(|i| files.keys().all(|f| self.slots[*i].disk.contains_key(f)))
            .collect()
    }

    pub(crate) fn reply(&self, request: u64) -> Option<&Reply> {
        self.replies.get(&request).map(|(_, r)| r)
    }

    /// The object node `i`'s index names under `key`.
    pub(crate) fn current(&self, i: usize, key: &str) -> Option<ObjectHash> {
        let map_key = index_key(key.as_bytes()).unwrap();
        let (_, value) = self.slots[i].map.get(&map_key)?;
        let value = value.as_ref()?;
        read_index_value(value).map(|(h, _, _)| ObjectHash::from_bytes(h))
    }

    /// Every current object under node `i`'s index as the stand-in map holds it, read by the
    /// document's rules: key, hash, size and content type, in key order.
    pub(crate) fn entries(&self, i: usize) -> Vec<(Vec<u8>, ObjectHash, u64, String)> {
        self.slots[i]
            .map
            .iter()
            .filter_map(|(k, (_, v))| {
                let key = k.strip_prefix(b"store/".as_slice())?.to_vec();
                let (h, size, kind) = read_index_value(v.as_ref()?)?;
                Some((key, ObjectHash::from_bytes(h), size, kind))
            })
            .collect()
    }

    /// Every object the index names, as node 0 holds it.
    pub(crate) fn current_objects(&self) -> BTreeSet<ObjectHash> {
        self.slots[0]
            .map
            .values()
            .filter_map(|(_, v)| v.as_ref())
            .map(|v| ObjectHash::from_bytes(v[1..33].try_into().unwrap()))
            .collect()
    }

    /// Which nodes' disks hold each object.
    pub(crate) fn placement(&self) -> BTreeMap<ObjectHash, BTreeSet<usize>> {
        let mut out: BTreeMap<ObjectHash, BTreeSet<usize>> = BTreeMap::new();
        for (i, slot) in self.slots.iter().enumerate() {
            for hash in slot.disk.keys() {
                out.entry(*hash).or_default().insert(i);
            }
        }
        out
    }

    pub(crate) fn safe(&self) -> BTreeSet<ObjectHash> {
        self.events
            .iter()
            .filter_map(|(_, e)| match e {
                Event::Safe { hash, .. } => Some(*hash),
                _ => None,
            })
            .collect()
    }

    /// The nodes that should hold `hash`: the first `copies` in placement order.
    pub(crate) fn chosen(&self, hash: &ObjectHash) -> BTreeSet<usize> {
        let ids = self.ids();
        ranked(hash, &ids)
            .into_iter()
            .take(usize::from(self.config.copies))
            .map(|id| self.index_of(&id).unwrap())
            .collect()
    }
}

// ---- A hand encoder, from `docs/protocol.md` ("Store"). ----

pub(crate) fn offer(hashes: &[[u8; 32]]) -> Vec<u8> {
    let mut out = vec![1, 1];
    out.extend_from_slice(&(hashes.len() as u16).to_be_bytes());
    for h in hashes {
        out.extend_from_slice(h);
    }
    out
}

pub(crate) fn status(items: &[([u8; 32], bool)]) -> Vec<u8> {
    let mut out = vec![1, 2];
    out.extend_from_slice(&(items.len() as u16).to_be_bytes());
    for (h, held) in items {
        out.extend_from_slice(h);
        out.push(u8::from(*held));
    }
    out
}

pub(crate) fn fetch(items: &[([u8; 32], u32, u32)]) -> Vec<u8> {
    let mut out = vec![1, 3];
    out.extend_from_slice(&(items.len() as u16).to_be_bytes());
    for (h, offset, len) in items {
        out.extend_from_slice(h);
        out.extend_from_slice(&offset.to_be_bytes());
        out.extend_from_slice(&len.to_be_bytes());
    }
    out
}

/// One data item: hash, offset, and the bytes if present.
pub(crate) type DataItem<'a> = ([u8; 32], u32, Option<&'a [u8]>);

pub(crate) fn data(items: &[DataItem<'_>]) -> Vec<u8> {
    let mut out = vec![1, 4];
    out.extend_from_slice(&(items.len() as u16).to_be_bytes());
    for (h, offset, bytes) in items {
        out.extend_from_slice(h);
        out.extend_from_slice(&offset.to_be_bytes());
        match bytes {
            None => out.push(0),
            Some(b) => {
                out.push(1);
                out.extend_from_slice(&(b.len() as u32).to_be_bytes());
                out.extend_from_slice(b);
            }
        }
    }
    out
}

/// An index value, version 2: hash, size, content type, and `fields` (tag, bytes) after it.
pub(crate) fn index_value_with(
    hash: &[u8; 32],
    size: u32,
    kind: &str,
    fields: &[(u8, &[u8])],
) -> Vec<u8> {
    let mut out = vec![2];
    out.extend_from_slice(hash);
    out.extend_from_slice(&size.to_be_bytes());
    out.push(kind.len() as u8);
    out.extend_from_slice(kind.as_bytes());
    out.push(fields.len() as u8);
    for (tag, bytes) in fields {
        out.push(*tag);
        out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        out.extend_from_slice(bytes);
    }
    out
}

/// An index value as this version writes it: no fields.
pub(crate) fn index_value(hash: &[u8; 32], size: u32, kind: &str) -> Vec<u8> {
    index_value_with(hash, size, kind, &[])
}

/// Whether `kind` is a content type by the document's rules: 1 to 255 bytes of printable
/// ASCII, `token "/" token *( *SP ";" *SP token "=" ( token / quoted-string ) )`.
pub(crate) fn valid_content_type(kind: &[u8]) -> bool {
    fn tchar(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
    }
    fn token(s: &[u8]) -> usize {
        s.iter().take_while(|b| tchar(**b)).count()
    }
    if kind.is_empty() || kind.len() > 255 || kind.iter().any(|b| !(0x20..=0x7e).contains(b)) {
        return false;
    }
    let t = token(kind);
    if t == 0 || kind.get(t) != Some(&b'/') {
        return false;
    }
    let mut s = &kind[t + 1..];
    let st = token(s);
    if st == 0 {
        return false;
    }
    s = &s[st..];
    while !s.is_empty() {
        while s.first() == Some(&b' ') {
            s = &s[1..];
        }
        if s.first() != Some(&b';') {
            return false;
        }
        s = &s[1..];
        while s.first() == Some(&b' ') {
            s = &s[1..];
        }
        let n = token(s);
        if n == 0 || s.get(n) != Some(&b'=') {
            return false;
        }
        s = &s[n + 1..];
        if s.first() == Some(&b'"') {
            let mut i = 1;
            loop {
                match s.get(i) {
                    None => return false,
                    Some(b'"') => break,
                    Some(b'\\') if s.get(i + 1).is_some() => i += 2,
                    Some(b'\\') => return false,
                    Some(_) => i += 1,
                }
            }
            s = &s[i + 1..];
        } else {
            let v = token(s);
            if v == 0 {
                return false;
            }
            s = &s[v..];
        }
    }
    true
}

/// An index value, version 3: hash, size, root, content type, no fields.
pub(crate) fn index_value_v3(hash: &[u8; 32], size: u64, root: &[u8; 32], kind: &str) -> Vec<u8> {
    let mut out = vec![3];
    out.extend_from_slice(hash);
    out.extend_from_slice(&size.to_be_bytes());
    out.extend_from_slice(root);
    out.push(kind.len() as u8);
    out.extend_from_slice(kind.as_bytes());
    out.push(0);
    out
}

pub(crate) fn refusals(items: &[([u8; 32], bool)]) -> Vec<u8> {
    let mut out = status(items);
    out[1] = 5;
    out
}

/// A chunk: 1 MiB.
pub(crate) const CHUNK: usize = 1 << 20;

/// The files an object is kept as, by the document's rules: an object of at most one chunk is
/// its own file; a larger one is its chunks and its lists of 32-byte hashes, 32,768 to a list,
/// up to one list, the root. Each file once, with its bytes; and the root.
pub(crate) fn files_of(bytes: &[u8]) -> (BTreeMap<ObjectHash, Vec<u8>>, Option<ObjectHash>) {
    let mut files = BTreeMap::new();
    if bytes.len() <= CHUNK {
        files.insert(ObjectHash::from_bytes(sha256(bytes)), bytes.to_vec());
        return (files, None);
    }
    let mut level: Vec<[u8; 32]> = Vec::new();
    for chunk in bytes.chunks(CHUNK) {
        let h = sha256(chunk);
        files.insert(ObjectHash::from_bytes(h), chunk.to_vec());
        level.push(h);
    }
    loop {
        let mut up = Vec::new();
        for group in level.chunks(32_768) {
            let list: Vec<u8> = group.concat();
            let h = sha256(&list);
            files.insert(ObjectHash::from_bytes(h), list);
            up.push(h);
        }
        if up.len() == 1 {
            return (files, Some(ObjectHash::from_bytes(up[0])));
        }
        level = up;
    }
}

/// An index value read by the document's rules: the hash, size and content type, or `None`
/// for a value that is no entry.
pub(crate) fn read_index_value(v: &[u8]) -> Option<([u8; 32], u64, String)> {
    let hash: [u8; 32] = v.get(1..33)?.try_into().ok()?;
    let (size, at) = match *v.first()? {
        2 => {
            let size = u32::from_be_bytes(v.get(33..37)?.try_into().ok()?);
            if size as usize > CHUNK {
                return None;
            }
            (u64::from(size), 37)
        }
        3 => {
            let size = u64::from_be_bytes(v.get(33..41)?.try_into().ok()?);
            if size <= CHUNK as u64 {
                return None;
            }
            v.get(41..73)?;
            (size, 73)
        }
        _ => return None,
    };
    let len = usize::from(*v.get(at)?);
    let kind = v.get(at + 1..at + 1 + len)?;
    if !valid_content_type(kind) {
        return None;
    }
    let mut at = at + 1 + len;
    let count = *v.get(at)?;
    at += 1;
    let mut last: Option<u8> = None;
    for _ in 0..count {
        let tag = *v.get(at)?;
        if last.is_some_and(|l| l >= tag) {
            return None;
        }
        last = Some(tag);
        let len = usize::from(u16::from_be_bytes(v.get(at + 1..at + 3)?.try_into().ok()?));
        v.get(at + 3..at + 3 + len)?;
        at += 3 + len;
    }
    if at != v.len() {
        return None;
    }
    Some((hash, size, String::from_utf8(kind.to_vec()).ok()?))
}

/// Whether `bytes` is a valid store message by the document's rules (used to tell which
/// garbage the machine must ignore).
pub(crate) fn valid(bytes: &[u8]) -> bool {
    fn u16_at(b: &[u8], at: usize) -> Option<usize> {
        Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
    }
    fn u32_at(b: &[u8], at: usize) -> Option<usize> {
        Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
    }
    let check = || -> Option<bool> {
        if bytes.len() > 65_536 || *bytes.first()? != 1 {
            return Some(false);
        }
        let kind = *bytes.get(1)?;
        let count = u16_at(bytes, 2)?;
        if count == 0 {
            return Some(false);
        }
        let mut at = 4;
        let mut last: Option<&[u8]> = None;
        match kind {
            1 | 2 | 5 => {
                for _ in 0..count {
                    let h = bytes.get(at..at + 32)?;
                    if last.is_some_and(|l| l >= h) {
                        return Some(false);
                    }
                    last = Some(h);
                    at += 32;
                    if kind != 1 {
                        if *bytes.get(at)? > 1 {
                            return Some(false);
                        }
                        at += 1;
                    }
                }
            }
            3 => {
                let mut cost = 4;
                for _ in 0..count {
                    let len = u32_at(bytes, at + 36)?;
                    if len == 0 || len > 32_768 {
                        return Some(false);
                    }
                    cost += len + 41;
                    at += 40;
                }
                if cost > 65_536 {
                    return Some(false);
                }
            }
            4 => {
                for _ in 0..count {
                    at += 36;
                    match *bytes.get(at)? {
                        0 => at += 1,
                        1 => {
                            let len = u32_at(bytes, at + 1)?;
                            if len == 0 || len > 32_768 {
                                return Some(false);
                            }
                            at += 5 + len;
                        }
                        _ => return Some(false),
                    }
                }
            }
            _ => return Some(false),
        }
        Some(at == bytes.len())
    };
    check().unwrap_or(false)
}
