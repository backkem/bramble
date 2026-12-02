//! Shared test helpers: a small deterministic network of replicas, and a hand encoder for
//! entries and messages written from `docs/protocol.md`, independent of the crate.
#![allow(dead_code, reason = "each test binary uses a different part")]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use bramble_membership::{NodeId, SecretKey};
use bramble_state::{Change, Config, Entry, Input, Output, Replica, Reply, Time, Version, Wall};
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

pub(crate) fn key_of(i: usize) -> SecretKey {
    SecretKey::from_bytes(&[u8::try_from(i + 1).unwrap(); 32])
}

pub(crate) fn id_of(i: usize) -> NodeId {
    key_of(i).node_id()
}

/// A node id that is no network node's.
pub(crate) fn outsider(i: u8) -> NodeId {
    SecretKey::from_bytes(&[200u8.wrapping_add(i); 32]).node_id()
}

pub(crate) const ANNOUNCE: u64 = 1_000;
pub(crate) const PATIENCE: u64 = 5_000;

/// One slot of the network: a replica (or none while crashed) and its keyed store.
pub(crate) struct Slot {
    pub(crate) replica: Option<Replica>,
    pub(crate) id: NodeId,
    pub(crate) disk: BTreeMap<Vec<u8>, Vec<u8>>,
}

/// One output, as the network saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Record {
    pub(crate) at: u64,
    pub(crate) node: usize,
    pub(crate) output: Output,
}

/// A network of replicas with a controllable clock and links that can be cut.
///
/// Every node is a member unless the test says otherwise. Messages are delivered with no
/// delay: each directed link is a queue, and the network picks which non-empty queue delivers
/// next using `noise`, so order is kept per link and any interleaving across links can be
/// produced. Peers outside the network can be attached to a node; what the node sends them is
/// collected in `outside`.
pub(crate) struct Net {
    pub(crate) now: u64,
    pub(crate) slots: Vec<Slot>,
    pub(crate) members: Vec<NodeId>,
    up: BTreeSet<(usize, usize)>,
    queues: BTreeMap<(usize, usize), VecDeque<Vec<u8>>>,
    attached: BTreeSet<(usize, NodeId)>,
    pub(crate) outside: Vec<(usize, NodeId, Vec<u8>)>,
    pub(crate) log: Vec<Record>,
    noise: Vec<u32>,
    cursor: usize,
}

impl Net {
    /// `n` replicas with empty stores, every one a member, no links.
    pub(crate) fn new(n: usize) -> Self {
        Self::booted((0..n).map(|_| BTreeMap::new()).collect())
    }

    /// Replicas booted from these stores; every one a member.
    pub(crate) fn booted(disks: Vec<BTreeMap<Vec<u8>, Vec<u8>>>) -> Self {
        let members: Vec<NodeId> = (0..disks.len()).map(id_of).collect();
        let mut net = Self {
            now: 0,
            slots: Vec::new(),
            members,
            up: BTreeSet::new(),
            queues: BTreeMap::new(),
            attached: BTreeSet::new(),
            outside: Vec::new(),
            log: Vec::new(),
            noise: Vec::new(),
            cursor: 0,
        };
        for (i, disk) in disks.into_iter().enumerate() {
            net.slots.push(Slot {
                replica: None,
                id: id_of(i),
                disk,
            });
            net.boot(i);
        }
        net
    }

    pub(crate) fn with_noise(mut self, noise: Vec<u32>) -> Self {
        self.noise = noise;
        self
    }

    fn boot(&mut self, i: usize) {
        let records: Vec<(Vec<u8>, Vec<u8>)> = self.slots[i]
            .disk
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let (replica, outputs) = Replica::boot(
            intervals(),
            self.slots[i].id,
            records,
            Time::from_millis(self.now),
        )
        .unwrap();
        self.slots[i].replica = Some(replica);
        self.route(i, outputs);
        let members = self.members.clone();
        self.apply(i, Input::Members(members));
    }

    pub(crate) fn len(&self) -> usize {
        self.slots.len()
    }

    pub(crate) fn id(&self, i: usize) -> NodeId {
        self.slots[i].id
    }

    pub(crate) fn replica(&self, i: usize) -> &Replica {
        self.slots[i].replica.as_ref().unwrap()
    }

    pub(crate) fn index_of(&self, id: &NodeId) -> Option<usize> {
        self.slots.iter().position(|s| s.id == *id)
    }

    /// Hands `input` to node `i` (if it is running) and carries out its outputs.
    pub(crate) fn apply(&mut self, i: usize, input: Input) -> Vec<Output> {
        let now = Time::from_millis(self.now);
        let Some(replica) = self.slots[i].replica.as_mut() else {
            return Vec::new();
        };
        let outputs = replica.handle(now, input);
        self.route(i, outputs.clone());
        outputs
    }

    fn route(&mut self, i: usize, outputs: Vec<Output>) {
        for output in outputs {
            self.log.push(Record {
                at: self.now,
                node: i,
                output: output.clone(),
            });
            match output {
                Output::Send { peer, bytes } => {
                    if let Some(j) = self.index_of(&peer) {
                        if self.up.contains(&pair(i, j)) {
                            self.queues.entry((i, j)).or_default().push_back(bytes);
                        }
                    } else if self.attached.contains(&(i, peer)) {
                        self.outside.push((i, peer, bytes));
                    }
                }
                Output::Store { key, bytes } => {
                    self.slots[i].disk.insert(key, bytes);
                }
                Output::Forget(key) => {
                    self.slots[i].disk.remove(&key);
                }
                Output::Event(_) | Output::Reply(_) => {}
                _ => unreachable!("an output this harness does not know"),
            }
        }
    }

    /// Gives every node a new member set.
    pub(crate) fn set_members(&mut self, members: Vec<NodeId>) {
        self.members = members.clone();
        for i in 0..self.len() {
            self.apply(i, Input::Members(members.clone()));
        }
    }

    /// Brings the link between `a` and `b` up, if both run and it is down.
    pub(crate) fn connect(&mut self, a: usize, b: usize) {
        if a == b || self.up.contains(&pair(a, b)) {
            return;
        }
        if self.slots[a].replica.is_none() || self.slots[b].replica.is_none() {
            return;
        }
        self.up.insert(pair(a, b));
        let (ida, idb) = (self.id(a), self.id(b));
        self.apply(a, Input::PeerUp(idb));
        self.apply(b, Input::PeerUp(ida));
    }

    pub(crate) fn connect_all(&mut self, edges: &[(usize, usize)]) {
        for &(a, b) in edges {
            self.connect(a, b);
        }
    }

    /// Takes the link between `a` and `b` down, dropping what is in flight on it.
    pub(crate) fn cut(&mut self, a: usize, b: usize) {
        if !self.up.remove(&pair(a, b)) {
            return;
        }
        self.queues.remove(&(a, b));
        self.queues.remove(&(b, a));
        let (ida, idb) = (self.id(a), self.id(b));
        self.apply(a, Input::PeerDown(idb));
        self.apply(b, Input::PeerDown(ida));
    }

    pub(crate) fn neighbours(&self, i: usize) -> Vec<usize> {
        self.up
            .iter()
            .filter_map(|&(a, b)| match (a == i, b == i) {
                (true, _) => Some(b),
                (_, true) => Some(a),
                _ => None,
            })
            .collect()
    }

    /// Cuts every link of `i`.
    pub(crate) fn isolate(&mut self, i: usize) {
        for j in self.neighbours(i) {
            self.cut(i, j);
        }
    }

    /// Cuts every link.
    pub(crate) fn cut_all(&mut self) {
        let links: Vec<(usize, usize)> = self.up.iter().copied().collect();
        for (a, b) in links {
            self.cut(a, b);
        }
    }

    /// Stops node `i`: its links go down and its memory is gone. Its store stays.
    pub(crate) fn crash(&mut self, i: usize) {
        self.isolate(i);
        self.attached.retain(|(a, _)| *a != i);
        self.slots[i].replica = None;
    }

    /// Boots node `i` again from its store.
    pub(crate) fn restart(&mut self, i: usize) {
        assert!(self.slots[i].replica.is_none(), "crash before restarting");
        self.boot(i);
    }

    /// A local write at node `i`, from a node with no wall clock; returns its reply.
    pub(crate) fn write(&mut self, i: usize, changes: Vec<Change>) -> Reply {
        self.write_at(i, changes, Wall::NONE)
    }

    /// A local write at node `i` whose clock reads `wall`; returns its reply.
    pub(crate) fn write_at(&mut self, i: usize, changes: Vec<Change>, wall: Wall) -> Reply {
        self.apply(i, Input::Write { changes, wall })
            .into_iter()
            .find_map(|o| match o {
                Output::Reply(r) => Some(r),
                _ => None,
            })
            .expect("every write gets a reply")
    }

    /// A local put that must succeed; returns its version.
    pub(crate) fn put(&mut self, i: usize, key: &[u8], value: &[u8]) -> Version {
        match self.write(i, vec![Change::put(key, value)]) {
            Reply::Written(v) => v[0],
            other => panic!("node {i} could not write: {other:?}"),
        }
    }

    /// Attaches an outside peer to node `i`: node `i` gets `PeerUp(peer)`.
    pub(crate) fn attach(&mut self, i: usize, peer: NodeId) {
        self.attached.insert((i, peer));
        self.apply(i, Input::PeerUp(peer));
    }

    /// Hands node `i` a message from any peer at all.
    pub(crate) fn inject(&mut self, i: usize, peer: NodeId, bytes: Vec<u8>) -> Vec<Output> {
        self.apply(i, Input::Message { peer, bytes })
    }

    fn pick(&mut self, n: usize) -> usize {
        let choice = if self.noise.is_empty() {
            0
        } else {
            self.noise[self.cursor % self.noise.len()] as usize
        };
        self.cursor += 1;
        choice % n
    }

    /// Delivers one message from a queue chosen by the noise. Returns false if none waits.
    pub(crate) fn deliver_one(&mut self) -> bool {
        let ready: Vec<(usize, usize)> = self
            .queues
            .iter()
            .filter(|(_, q)| !q.is_empty())
            .map(|(k, _)| *k)
            .collect();
        if ready.is_empty() {
            return false;
        }
        let (from, to) = ready[self.pick(ready.len())];
        let bytes = self
            .queues
            .get_mut(&(from, to))
            .unwrap()
            .pop_front()
            .unwrap();
        let peer = self.id(from);
        self.apply(to, Input::Message { peer, bytes });
        true
    }

    pub(crate) fn deliver_some(&mut self, n: usize) {
        for _ in 0..n {
            if !self.deliver_one() {
                return;
            }
        }
    }

    /// Delivers until nothing is in flight.
    pub(crate) fn deliver_all(&mut self) {
        let mut steps = 0u32;
        while self.deliver_one() {
            steps += 1;
            assert!(steps < 1_000_000, "messages never stop");
        }
    }

    /// Moves the clock to `now + ms`, ticking every node at each of its deadlines on the way
    /// and delivering everything after each.
    pub(crate) fn advance(&mut self, ms: u64) {
        let end = self.now + ms;
        self.deliver_all();
        let mut steps = 0u32;
        loop {
            let next = self
                .slots
                .iter()
                .filter_map(|s| s.replica.as_ref()?.next_deadline())
                .map(Time::as_millis)
                .min();
            match next {
                Some(at) if at <= end => {
                    self.now = self.now.max(at);
                    for i in 0..self.len() {
                        let due = self.slots[i]
                            .replica
                            .as_ref()
                            .and_then(Replica::next_deadline)
                            .is_some_and(|t| t.as_millis() <= self.now);
                        if due {
                            self.apply(i, Input::Tick);
                        }
                    }
                    self.deliver_all();
                }
                _ => break,
            }
            steps += 1;
            assert!(steps < 1_000_000, "deadlines never move on");
        }
        self.now = end;
    }

    /// Delivers everything and lets every timer run out: the network is quiet after this.
    pub(crate) fn settle(&mut self) {
        self.advance(ANNOUNCE + PATIENCE + 1);
        self.advance(ANNOUNCE + PATIENCE + 1);
    }

    /// The messages node `i` sent from log position `from` on.
    pub(crate) fn sent_since(&self, from: usize) -> Vec<(usize, NodeId, Vec<u8>)> {
        self.log[from..]
            .iter()
            .filter_map(|r| match &r.output {
                Output::Send { peer, bytes } => Some((r.node, *peer, bytes.clone())),
                _ => None,
            })
            .collect()
    }

    /// Every node's entries, as (key, version, value).
    pub(crate) fn map_of(&self, i: usize) -> BTreeMap<Vec<u8>, (Version, Option<Vec<u8>>)> {
        self.replica(i)
            .entries()
            .map(|e: &Entry| {
                (
                    e.key().to_vec(),
                    (e.version(), e.value().map(<[u8]>::to_vec)),
                )
            })
            .collect()
    }

    /// Whether every running node holds the same digest.
    pub(crate) fn agree(&self) -> bool {
        let digests: BTreeSet<_> = self
            .slots
            .iter()
            .filter_map(|s| s.replica.as_ref().map(Replica::digest))
            .collect();
        digests.len() <= 1
    }
}

pub(crate) fn intervals() -> Config {
    Config {
        announce: ANNOUNCE,
        patience: PATIENCE,
    }
}

pub(crate) fn pair(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

/// A connected topology on `n` nodes: node `i > 0` links to `parents[i - 1] % i`, plus the
/// extra edges.
pub(crate) fn topology(n: usize, parents: &[u32], extra: &[(u32, u32)]) -> Vec<(usize, usize)> {
    let mut edges = BTreeSet::new();
    for i in 1..n {
        let parent = parents.get(i - 1).copied().unwrap_or(0) as usize % i;
        edges.insert(pair(i, parent));
    }
    for &(a, b) in extra {
        let (a, b) = (a as usize % n, b as usize % n);
        if a != b {
            edges.insert(pair(a, b));
        }
    }
    edges.into_iter().collect()
}

// ---- The hand encoder. Written from docs/protocol.md, independent of the crate. ----

pub(crate) const V: u8 = 1;
pub(crate) const ROOT: u8 = 1;
pub(crate) const PUSH: u8 = 2;
pub(crate) const ASK: u8 = 3;
pub(crate) const ANSWER: u8 = 4;

/// The kind byte of a message.
pub(crate) fn kind(bytes: &[u8]) -> u8 {
    bytes[1]
}

/// An entry: key, counter, writer, and a value or a tombstone.
pub(crate) fn entry(key: &[u8], counter: u64, writer: &[u8; 32], value: Option<&[u8]>) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&u16::try_from(key.len()).unwrap().to_be_bytes());
    out.extend_from_slice(key);
    out.extend_from_slice(&counter.to_be_bytes());
    out.extend_from_slice(writer);
    match value {
        None => out.push(0),
        Some(v) => {
            out.push(1);
            out.extend_from_slice(&u16::try_from(v.len()).unwrap().to_be_bytes());
            out.extend_from_slice(v);
        }
    }
    out
}

/// A stored entry: version `1`, then the entry.
pub(crate) fn stored(entry: &[u8]) -> Vec<u8> {
    let mut out = vec![1];
    out.extend_from_slice(entry);
    out
}

pub(crate) fn push(entries: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![V, PUSH];
    out.extend_from_slice(&u16::try_from(entries.len()).unwrap().to_be_bytes());
    for e in entries {
        out.extend_from_slice(e);
    }
    out
}

/// A root: digest, count, and whether a root is wanted in reply.
pub(crate) fn root(digest: [u8; 32], count: u64, reply: bool) -> Vec<u8> {
    let mut out = vec![V, ROOT];
    out.extend_from_slice(&digest);
    out.extend_from_slice(&count.to_be_bytes());
    out.push(u8::from(reply));
    out
}

/// SHA-256 over a domain prefix and bytes.
pub(crate) fn sha(domain: &[u8], bytes: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(domain);
    h.update(bytes);
    h.finalize().into()
}

pub(crate) fn key_hash(key: &[u8]) -> [u8; 32] {
    sha(b"bramble-state key\0", key)
}

pub(crate) fn entry_hash(entry: &[u8]) -> [u8; 32] {
    sha(b"bramble-state entry\0", entry)
}

/// The map digest of a set of encoded entries: the XOR of their entry hashes.
pub(crate) fn digest_of<'a>(entries: impl IntoIterator<Item = &'a Vec<u8>>) -> [u8; 32] {
    let mut out = [0u8; 32];
    for e in entries {
        for (o, h) in out.iter_mut().zip(entry_hash(e)) {
            *o ^= h;
        }
    }
    out
}

/// An owned key: `0x00`, the owner's id, the name.
pub(crate) fn owned(owner: &NodeId, name: &[u8]) -> Vec<u8> {
    let mut key = vec![0];
    key.extend_from_slice(owner.as_bytes());
    key.extend_from_slice(name);
    key
}
