//! The first consumer of links: gossip version 3 and the box's access core (decision 0081).
//!
//! Channel 1; in the state store `gossip/held` (the machine's blob: the node key, its
//! incarnation, its mesh and a pending invite) and one key per record of the mesh,
//! `access/r/` ‖ record id (decision 0081, section 3); the commands `invite`, `join <invite>`,
//! `enter <admission>`, `id`, `leave`, `leave for-good`, `remove <node id>`, `records <text>` and
//! `membership <node id>`.
//!
//! The consumer holds the one access core of the node's mesh ([`Core`]) and hands it to the
//! machine at every call: who is a member is the core's to say, and the machine asks it. A core
//! made for `enter` or `join` (empty, of the text's mesh) is the node's only once the machine
//! takes that mesh up; otherwise it goes, with what it was given. A core of another mesh taken up
//! in its place forgets the old one's records on the disk.
//!
//! **A record made on the box** (a taking back by `remove` or `leave for-good`, records typed by
//! the owner's tool, and later a secret's version) takes one path: inserted into the core, kept
//! (`access/r/`), then the machine called, which pushes it to every peer of the mesh before the
//! digest that names it ([`Gossip::made`]).
//!
//! It tells the other consumers the mesh (once, when the node is first a member of it), the
//! members (at boot, and after every call that changed them), each member's incarnation when it
//! is first known or rises (this node's own among them), and each health change, in that order
//! within a call: a member added and seen `up` in one call is a member before its health is told,
//! and a box seen `up` again after a boot has its new incarnation told first.
//!
//! **The crossing** (decision 0081, section 4). A box whose state holds membership version 2's
//! blob (`gossip/stored`) and no `gossip/held` crosses at its first start: [`Crossing`] reads the
//! old blob (its adapter, which decides nothing), the node keeps its key and incarnation, and its
//! core awaits the seed of the old rooted seed's owner key ([`Core::awaiting`]); the machine
//! names that mesh with no invite, says hello naming it, and is given the membership closure by
//! a member, as a joining node is. The old blob stays as it was, so that the previous release
//! still boots from it. At every start while it waits the box says so (`crossing-awaiting`, or
//! `crossing-claimed` for a mesh no owner key roots, which does not cross by itself); once its
//! core counts it, `crossed`; a box in step with a member (it holds what that member holds of the
//! mesh) whose core does not count it was left out (`crossing-left-out`). `old-members` answers
//! the owner's tool with the members the old grant set counted, which it signs or leaves out.
//!
//! The order of a following box's writes, and why each prefix is one it crosses from: first
//! `gossip/held` alone (its boot's first write; before it, the box boots from the old blob as if
//! it never had, and has sent nothing), then the records of each message it is given, one write
//! each (a part of the mesh's records is read back by the core in any order, and the rest comes
//! by gossip). The box where the owner types the crossing writes its records in one write before
//! it sends any.

use std::collections::{BTreeMap, BTreeSet};

use bramble_access::hook::{
    Addresses, Core, Inserted, Issuer, MeshId, NotInserted, RecordId, Records, Sign, Taker,
};
use bramble_facts::Facts;
use bramble_gossip::crossing::Crossing;
use bramble_gossip::{Command as GossipCommand, Event, Input, Node, Output, Reply};
use bramble_gossip::{Config, Health, Stamp, Time};
use bramble_keys::{NodeId, OwnerKey, SecretKey};

use crate::consumer::{Consumer, Note, Request};
use crate::lines::{Command, event_line};
use crate::link::Channel;

/// The machine's blob in the state store.
pub(crate) const HELD: &[u8] = b"gossip/held";

/// The prefix of the records' keys in the state store: each record under its id's 32 bytes.
pub(crate) const RECORDS: &[u8] = b"access/r/";

/// Membership version 2's blob in the state store: read for the crossing, never written.
pub(crate) const OLD: &[u8] = b"gossip/stored";

/// What `removed` says of a key taken back (decision 0081, section 6).
const REMOVED_WORDS: &str = "this box's key was taken back; it can never be a member again; to \
                             use this machine, start it with a new directory and enter it";

/// What `removed` says of a membership that fell with what it relied on, its key not taken back:
/// the member that admitted it was taken back by a taking back that had not seen its admission.
const FELL_WORDS: &str = "this box's admission fell with the member that admitted it; its key \
                          was not taken back: enter it again, or join by a new invite";

/// What the owner's tool is told of a claimed mesh (decision 0081, section 4).
const CLAIMED_WORDS: &str = "this box's mesh was claimed by a box in membership version 2 and \
                             no owner key roots it: it does not cross by itself; make an owner \
                             key once and enter each box";

/// What `gossip-older` says (decision 0081, "Two versions").
const OLDER_WORDS: &str = "this box speaks membership version 3; the peer speaks version 2 and \
                           is not a member of this mesh until it runs this release";

/// Gossip as a consumer: the machine and its mesh's core, with their outputs turned into
/// requests and lines.
pub(crate) struct Gossip {
    node: Node,
    /// The core of the node's mesh; `None` while it names none.
    core: Option<Core>,
    /// The box's wall clock, in ms since the Unix epoch: a core's start, and when it was last
    /// in step with a member.
    wall: fn() -> u64,
    /// The mesh as last told.
    mesh_told: Option<MeshId>,
    /// The members as last told; `None` before the first time.
    members: Option<Vec<NodeId>>,
    /// Each member's incarnation as last told.
    incarnations: BTreeMap<NodeId, u64>,
    /// The members whose facts state a label (in reserve, decision 0031), as the map holds them.
    reserve: BTreeSet<NodeId>,
    /// The core's conflict lines already written.
    conflicts: BTreeSet<String>,
    /// What the box read of its version 2 membership, if its state holds it.
    old: Option<Old>,
}

/// What a crossing box read of its version 2 membership, and what it has said of it.
struct Old {
    /// The old mesh, if it was a member of one.
    from: Option<[u8; 32]>,
    /// The owner key of its rooted seed; `None` for a claimed mesh.
    owner: Option<[u8; 32]>,
    /// The mesh that owner's seed founds: the one it awaits.
    awaits: Option<MeshId>,
    /// The members the old grant set counted.
    members: Vec<[u8; 32]>,
    /// Whether it waited at this start: `crossed` is said once it is a member.
    waiting: bool,
    /// Whether `crossing left-out` was said at this start.
    left_out: bool,
}

/// The node's key, as the core's signer: the core holds no secret of its own.
struct NodeKey(SecretKey);

impl Sign for NodeKey {
    fn public(&self) -> [u8; 32] {
        *self.0.node_id().as_bytes()
    }

    fn sign(&self, to_be_signed: &[u8]) -> [u8; 64] {
        self.0.sign_record(to_be_signed)
    }
}

impl Gossip {
    /// Boots the machine from its blob, if any, and the records kept for its mesh (`kept`: each
    /// key after [`RECORDS`], and its value); `entropy` makes a new key otherwise. The lines the
    /// core wrote of records it could not read back come first.
    ///
    /// `old` is membership version 2's blob ([`OLD`]), if the state holds it: with no `held`, the
    /// box crosses, as the module says.
    pub(crate) fn boot(
        held: Option<&[u8]>,
        old: Option<&[u8]>,
        kept: &[(Vec<u8>, Vec<u8>)],
        entropy: [u8; 32],
        wall: fn() -> u64,
        now: Time,
    ) -> Result<(Gossip, Vec<Request>), bramble_gossip::Error> {
        let mut requests = Vec::new();
        let crossing = old.map(Crossing::read).transpose()?;
        let awaits = match crossing.as_ref().and_then(Crossing::owner) {
            Some(owner) => {
                let key = OwnerKey::from_bytes(owner).map_err(|_| bramble_gossip::Error::Stored)?;
                Some((owner, bramble_owner::mesh_nonce(&key)))
            }
            None => None,
        };
        let core_mesh = match held {
            Some(bytes) => bramble_gossip::mesh_of(bytes)?,
            None => None,
        };
        let mut core = match (held, core_mesh) {
            (Some(bytes), Some(mesh)) => {
                let key = bramble_gossip::key_of(bytes)?;
                let mut core = new_core(mesh, key, wall);
                let lines = core.restore(kept.iter().map(|(k, v)| (k.as_slice(), v.as_slice())));
                requests.extend(lines.into_iter().map(|l| Request::Print(ended(l))));
                Some(core)
            }
            _ => None,
        };
        // The crossing: the key and incarnation kept, the core awaiting the owner's seed.
        let mut crossed_held = None;
        if held.is_none()
            && let Some(c) = &crossing
        {
            core = awaits.map(|(owner, nonce)| {
                Core::awaiting(
                    owner,
                    nonce,
                    Box::new(NodeKey(c.key().clone())),
                    Addresses::default(),
                    wall(),
                )
            });
            crossed_held = Some(c.held(core.as_ref().map(Core::mesh)));
        }
        let held = held.or(crossed_held.as_deref());
        let (node, outputs) = Node::boot(Config::default(), held, entropy, now, core.as_mut())?;
        let mut gossip = Gossip {
            node,
            core,
            wall,
            mesh_told: None,
            members: None,
            incarnations: BTreeMap::new(),
            reserve: BTreeSet::new(),
            conflicts: BTreeSet::new(),
            old: crossing.map(|c| Old {
                from: c.old_mesh(),
                owner: c.owner(),
                awaits: awaits.map(|(owner, nonce)| bramble_access::hook::seed_mesh(owner, nonce)),
                members: c.members().to_vec(),
                waiting: false,
                left_out: false,
            }),
        };
        requests.extend(gossip.carry(outputs, None));
        requests.extend(gossip.crossing_at_boot().map(Request::Print));
        // A box whose key was taken back says so again at every start: it stays out.
        if let (Some(mesh), Some(core)) = (gossip.node.mesh(), gossip.core.as_ref())
            && !core.ended(gossip.node.node_id().as_bytes()).is_empty()
        {
            requests.push(Request::Print(gossip.removed(mesh)));
        }
        Ok((gossip, requests))
    }

    /// The machine.
    pub(crate) fn node(&self) -> &Node {
        &self.node
    }

    /// Whether the core counts `peer` a member: who may speak on the channels but gossip's, and
    /// whom the map and the store serve.
    pub(crate) fn is_member(&self, peer: &NodeId) -> bool {
        self.core
            .as_ref()
            .is_some_and(|c| c.is_member(peer.as_bytes()))
    }

    /// The mesh's access core, to ask it (`crate::ingress`); `None` while the node names no mesh.
    pub(crate) fn core_mut(&mut self) -> Option<&mut Core> {
        self.core.as_mut()
    }

    /// The mesh this node is a member of, for the other consumers and the LAN.
    pub(crate) fn mesh(&self) -> Option<MeshId> {
        self.node.mesh().filter(|_| self.node.is_member())
    }

    /// The mesh this node joins with an invite, if one is pending.
    pub(crate) fn joining(&self) -> Option<MeshId> {
        self.node.joining()
    }

    /// The mesh a box of membership version 2 awaits its owner's crossing to (decision 0081,
    /// section 4), while it is no member: the LAN's boxes of that mesh are the ones that can give
    /// it the crossing's records, so it dials them as a box joining does. Who is a member stays
    /// the core's to say.
    pub(crate) fn awaiting(&self) -> Option<MeshId> {
        if self.node.is_member() {
            return None;
        }
        self.old.as_ref().and_then(|o| o.awaits)
    }

    /// The owner key the mesh's seed states: what the store's path checks the owner's signed
    /// requests by until rung W3 asks the core instead.
    pub(crate) fn owner_key(&self) -> Option<OwnerKey> {
        let key = self.core.as_ref()?.owner_key()?;
        OwnerKey::from_bytes(key).ok()
    }

    /// Hands `input` to the machine with the core, a fresh one of `fresh`'s mesh in its place if
    /// given; keeps that core only if the machine took its mesh up.
    fn handle(
        &mut self,
        now: Time,
        input: Input,
        fresh: Option<(MeshId, Core)>,
        command: Option<&str>,
    ) -> Vec<Request> {
        let mut requests = Vec::new();
        // The box's wall clock, which gossip keeps with each beat it sends and hands back in an
        // in-step (`spec/freshness.md`): never its own time, which stops in a sleep.
        let wall = Stamp::from_unix_millis((self.wall)());
        let outputs = match fresh {
            Some((mesh, mut core)) => {
                let mut outputs = self.node.handle(now, wall, Some(&mut core), input);
                if self.node.mesh() == Some(mesh) {
                    // A core of another mesh is replaced: its records go from the disk.
                    if let Some(old) = self.core.take() {
                        requests.extend(old.ids().map(|id| Request::Forget(record_key(&id))));
                    }
                    self.core = Some(core);
                } else {
                    outputs.retain(|o| !matches!(o, Output::Keep { .. }));
                }
                outputs
            }
            None => self.node.handle(now, wall, self.core.as_mut(), input),
        };
        requests.extend(self.carry(outputs, command));
        requests
    }

    /// The machine's outputs as requests, in order; then the mesh and the members, if they
    /// changed since they were last told (or never were), the incarnations, the health changes
    /// and the core's new conflicts.
    fn carry(&mut self, outputs: Vec<Output>, command: Option<&str>) -> Vec<Request> {
        let mut requests = Vec::with_capacity(outputs.len() + 1);
        let mut healths = Vec::new();
        let mut changed = false;
        for output in outputs {
            match output {
                Output::Persist(value) => requests.push(Request::Store {
                    key: HELD.to_vec(),
                    value,
                }),
                Output::Keep { id, bytes } => requests.push(Request::Store {
                    key: record_key(&id),
                    value: bytes,
                }),
                Output::Send { peer, bytes } => requests.push(Request::Send { peer, bytes }),
                Output::Close(peer) => requests.push(Request::Close(peer)),
                Output::Reply(reply) => {
                    requests.extend(self.reply_lines(command.unwrap_or("?"), reply));
                }
                Output::Event(event) => {
                    changed |= matches!(event, Event::DigestChanged(_));
                    if let Event::Health { node, health } = &event {
                        healths.push(Request::Tell(Note::Health(*node, *health)));
                    }
                    if let Event::InStep { sent, .. } = event {
                        // Only a stamp says as of when; the same sets without one still say a
                        // box that waits whether it was left out.
                        if let (Some(core), Some(sent)) = (self.core.as_mut(), sent) {
                            core.in_step(sent.as_unix_millis());
                        }
                        requests.extend(self.left_out().map(Request::Print));
                        continue;
                    }
                    let joined = matches!(event, Event::Joined(_));
                    requests.extend(self.event_line(event).map(Request::Print));
                    if joined {
                        requests.extend(self.crossed().map(Request::Print));
                    }
                }
                other => requests.push(Request::Print(event_line(
                    "output",
                    &[("text", format!("{other:?}"))],
                ))),
            }
        }
        if let Some(mesh) = self.node.mesh().filter(|_| self.node.is_member())
            && self.mesh_told != Some(mesh)
        {
            self.mesh_told = Some(mesh);
            requests.push(Request::Tell(Note::Mesh(mesh)));
        }
        let members: Vec<NodeId> = self
            .node
            .members()
            .filter_map(|k| NodeId::from_bytes(*k).ok())
            .collect();
        if self.members.as_ref() != Some(&members) {
            self.incarnations.retain(|m, _| members.contains(m));
            self.members = Some(members.clone());
            requests.push(Request::Tell(Note::Members(members.clone())));
        }
        for m in &members {
            if let Some(incarnation) = self.node.incarnation(m)
                && self.incarnations.get(m) != Some(&incarnation)
            {
                // This node's own incarnation rising within a boot: it heard a beat of its own
                // later than its own, so it booted from state older than its last boot. Said,
                // since replicas and endpoints are named by it (decision 0029, finding 7).
                if *m == self.node.node_id()
                    && let Some(was) = self.incarnations.get(m)
                {
                    requests.push(Request::Print(event_line(
                        "incarnation-raised",
                        &[("from", was.to_string()), ("to", incarnation.to_string())],
                    )));
                }
                self.incarnations.insert(*m, incarnation);
                requests.push(Request::Tell(Note::Incarnation(*m, incarnation)));
            }
        }
        requests.extend(healths);
        if changed && let Some(core) = &self.core {
            for line in core.conflicts() {
                if self.conflicts.insert(line.clone()) {
                    requests.push(Request::Print(ended(line)));
                }
            }
        }
        requests
    }

    fn event_line(&self, event: Event) -> Option<String> {
        let line = match event {
            Event::MemberAdded(node) => event_line("member-added", &[("node", node.to_string())]),
            Event::MemberRemoved(node) => {
                event_line("member-removed", &[("node", node.to_string())])
            }
            Event::Health { node, health } => {
                let mut fields = vec![("node", node.to_string()), ("state", health_word(health))];
                // A box that said it comes and goes is away, not at fault (decision 0031).
                if health != Health::Up && self.reserve.contains(&node) {
                    fields.push(("away", "yes".to_owned()));
                }
                event_line("health", &fields)
            }
            Event::DigestChanged(digest) => {
                let records = self.core.as_ref().map_or(0, |c| c.ids().count());
                event_line(
                    "digest",
                    &[("value", hex(&digest)), ("records", records.to_string())],
                )
            }
            Event::Joined(mesh) => event_line("joined", &[("mesh", hex(mesh.as_bytes()))]),
            Event::Removed(mesh) => self.removed(mesh),
            Event::JoinRefused { peer, code } => event_line(
                "join-refused",
                &[
                    ("peer", peer.to_string()),
                    ("reason", code.word().to_owned()),
                ],
            ),
            Event::OtherMesh(peer) => event_line("other-mesh", &[("peer", peer.to_string())]),
            Event::OlderPeer(peer) => event_line(
                "gossip-older",
                &[
                    ("peer", peer.to_string()),
                    ("version", "2".to_owned()),
                    ("words", OLDER_WORDS.to_owned()),
                ],
            ),
            Event::IncarnationSpent => event_line("incarnation-spent", &[]),
            Event::Line(line) => ended(line),
            Event::InStep { .. } => return None,
            other => event_line("event", &[("text", format!("{other:?}"))]),
        };
        Some(line)
    }

    fn reply_lines(&self, command: &str, reply: Reply) -> Vec<Request> {
        let word = ("command", command.to_owned());
        let line = match reply {
            Reply::Entered(mesh) => event_line("reply", &[word, ("mesh", hex(mesh.as_bytes()))]),
            Reply::Invite(invite) => event_line("reply", &[word, ("invite", invite.text())]),
            Reply::Joining(mesh) => event_line("reply", &[word, ("mesh", hex(mesh.as_bytes()))]),
            // The incarnation a `leave` left: the node goes on with the next one.
            Reply::Leaving => event_line(
                "reply",
                &[
                    word,
                    (
                        "incarnation",
                        self.node
                            .incarnation(&self.node.node_id())
                            .map_or(0, |i| i.saturating_sub(1))
                            .to_string(),
                    ),
                    ("quiet-ms", Config::default().down.to_string()),
                ],
            ),
            Reply::Refused(refused) => {
                let mut out: Vec<Request> = match &refused {
                    bramble_gossip::Refused::NotAdmitted(lines) => lines
                        .iter()
                        .map(|l| Request::Print(ended(l.clone())))
                        .collect(),
                    _ => Vec::new(),
                };
                out.push(Request::Print(event_line(
                    "reply",
                    &[word, ("refused", refused.to_string())],
                )));
                return out;
            }
            other => event_line("reply", &[word, ("text", format!("{other:?}"))]),
        };
        vec![Request::Print(line)]
    }

    /// A record made on the box, inserted into the core already (`id`, `bytes`): kept, then the
    /// machine called, which pushes it to every peer of the mesh before the digest that names it.
    /// The one path for every record a box makes or is handed by the owner's tool.
    pub(crate) fn made(&mut self, now: Time, id: RecordId, bytes: Vec<u8>) -> Vec<Request> {
        let mut requests = vec![Request::Store {
            key: record_key(&id),
            value: bytes,
        }];
        requests.extend(self.handle(now, Input::Tick, None, None));
        requests
    }

    /// Inserts `bytes` into the core and, if it is new, takes it down [`Gossip::made`]'s path.
    /// `Ok(None)` for a record held already.
    fn insert_made(
        &mut self,
        now: Time,
        bytes: Vec<u8>,
    ) -> Result<(Option<RecordId>, Vec<Request>), NotInserted> {
        let Some(core) = self.core.as_mut() else {
            return Ok((None, Vec::new()));
        };
        match core.insert(&bytes)? {
            Inserted::New(id) => Ok((Some(id), self.made(now, id, bytes))),
            _ => Ok((None, Vec::new())),
        }
    }

    /// A taking back by this node of the records that bind `key`, on the set's heads: `remove`
    /// and `leave for-good` (its own key). Whether it ends them is the core's (`spec/records.md`,
    /// section 6, rule 4: the issuer of what it ends, one above it, or the key's own): the reply
    /// says, after the core took the record, whether the core still counts that key a member.
    fn take_back(&mut self, now: Time, word: &str, key: &NodeId) -> Vec<Request> {
        let refused = |reason: &str| {
            vec![Request::Print(event_line(
                "reply",
                &[("command", word.to_owned()), ("refused", reason.to_owned())],
            ))]
        };
        let (Some(core), Some(mesh)) = (self.core.as_ref(), self.node.mesh()) else {
            return refused("not a member of the mesh");
        };
        if !self.node.is_member() {
            return refused("not a member of the mesh");
        }
        let ends = core.membership(key.as_bytes());
        if ends.is_empty() {
            return refused("no record binds that node's key");
        }
        let signer = NodeKey(self.node.secret_key().clone());
        let back = Issuer::node(mesh, &signer).taking_back(&ends, &core.membership_heads());
        match self.insert_made(now, back) {
            Ok((id, mut requests)) => {
                let member = self.is_member(key);
                let mut fields = vec![("command", word.to_owned()), ("node", key.to_string())];
                fields.extend(id.map(|id| ("record", hex(id.as_bytes()))));
                fields.push(("member", if member { "yes" } else { "no" }.to_owned()));
                requests.push(Request::Print(event_line("reply", &fields)));
                requests
            }
            Err(no) => {
                let mut out = vec![Request::Print(ended(no.line().to_owned()))];
                out.extend(refused(no.reason().word()));
                out
            }
        }
    }

    /// `records <text>`: each record, in order, inserted and taken down the made path.
    fn records(&mut self, now: Time, records: &Records) -> Vec<Request> {
        let word = ("command", "records".to_owned());
        if self.core.is_none() || self.node.mesh() != Some(records.mesh()) {
            return vec![Request::Print(event_line(
                "reply",
                &[word, ("refused", "records of another mesh".to_owned())],
            ))];
        }
        let mut requests = Vec::new();
        let (mut taken, mut held, mut refused) = (0u32, 0u32, 0u32);
        // Every record in first, then the machine once: what was typed together is pushed
        // together, and no peer holds a part of it for a moment (a crossing's seed without the
        // grants beside it).
        for record in records.records() {
            let Some(core) = self.core.as_mut() else {
                break;
            };
            match core.insert(record) {
                Ok(Inserted::New(id)) => {
                    taken += 1;
                    requests.push(Request::Store {
                        key: record_key(&id),
                        value: record.to_vec(),
                    });
                }
                Ok(_) => held += 1,
                Err(no) => {
                    refused += 1;
                    requests.push(Request::Print(ended(no.line().to_owned())));
                }
            }
        }
        if taken > 0 {
            requests.extend(self.handle(now, Input::Tick, None, None));
        }
        requests.push(Request::Print(event_line(
            "reply",
            &[
                word,
                ("taken", taken.to_string()),
                ("held", held.to_string()),
                ("refused", refused.to_string()),
            ],
        )));
        requests
    }

    /// `removed`: the mesh, and who ended this box's key as its core says (decision 0081,
    /// section 6): `record=` each taking back and `by=` each one's issuer (`owner`, a node id, or
    /// `principal:<id>`), in one order, comma-separated (two when two ended it at once). A
    /// membership that fell with what it relied on names neither, and says so.
    fn removed(&self, mesh: MeshId) -> String {
        let ended = self
            .core
            .as_ref()
            .map(|c| c.ended(self.node.node_id().as_bytes()))
            .unwrap_or_default();
        let mut fields = vec![("mesh", hex(mesh.as_bytes()))];
        if ended.is_empty() {
            fields.push(("words", FELL_WORDS.to_owned()));
        } else {
            let records: Vec<String> = ended.iter().map(|e| hex(e.record.as_bytes())).collect();
            let by: Vec<String> = ended
                .iter()
                .map(|e| match e.by {
                    Taker::Owner => "owner".to_owned(),
                    Taker::Node(key) => hex(&key),
                    Taker::Principal(id) => format!("principal:{}", hex(&id)),
                    _ => "unknown".to_owned(),
                })
                .collect();
            fields.push(("record", records.join(",")));
            fields.push(("by", by.join(",")));
            fields.push(("words", REMOVED_WORDS.to_owned()));
        }
        event_line("removed", &fields)
    }

    /// What a crossing box says at a start: that it awaits its owner's crossing (with how many
    /// members the old grant set counted), or that its mesh was claimed and does not cross by
    /// itself. Nothing for a member, a box of no mesh in version 2, or one taken back (it said
    /// `removed`). A box that holds some of the new mesh's records and is not counted awaits too:
    /// what it holds may be a part of what it is given (power lost between two writes), and it
    /// says it was left out only once it is in step with a member ([`Gossip::left_out`]).
    fn crossing_at_boot(&mut self) -> Option<String> {
        let mesh = self.node.mesh();
        let member = self.node.is_member();
        let ended = self
            .core
            .as_ref()
            .is_some_and(|c| !c.ended(self.node.node_id().as_bytes()).is_empty());
        let old = self.old.as_mut()?;
        let from = hex(&old.from?);
        if member || ended {
            return None;
        }
        match old.awaits {
            None if mesh.is_none() => Some(event_line("crossing-claimed", &[("from", from)])),
            Some(awaits) if mesh == Some(awaits) => {
                old.waiting = true;
                let to = hex(awaits.as_bytes());
                let n = old.members.len().to_string();
                Some(event_line(
                    "crossing-awaiting",
                    &[("mesh", to), ("from", from), ("members", n)],
                ))
            }
            _ => None,
        }
    }

    /// `crossed`, once, when a box that waited at this start is first a member of the mesh it
    /// awaited.
    fn crossed(&mut self) -> Option<String> {
        let mesh = self.node.mesh();
        let old = self.old.as_mut().filter(|o| o.waiting)?;
        let awaits = old.awaits.filter(|a| mesh == Some(*a))?;
        old.waiting = false;
        Some(event_line(
            "crossed",
            &[
                ("mesh", hex(awaits.as_bytes())),
                ("from", old.from.map(|f| hex(&f)).unwrap_or_default()),
            ],
        ))
    }

    /// `crossing-left-out`, once, when a box that waits is in step with a member (it holds what
    /// that member holds of the mesh) and its core does not count it.
    fn left_out(&mut self) -> Option<String> {
        let me = *self.node.node_id().as_bytes();
        let counted = self
            .core
            .as_ref()
            .is_some_and(|c| !c.members().is_empty() && !c.is_member(&me));
        let old = self.old.as_mut().filter(|o| o.waiting && !o.left_out)?;
        if !counted {
            return None;
        }
        old.left_out = true;
        Some(event_line(
            "crossing-left-out",
            &[
                (
                    "mesh",
                    old.awaits.map(|a| hex(a.as_bytes())).unwrap_or_default(),
                ),
                ("from", old.from.map(|f| hex(&f)).unwrap_or_default()),
            ],
        ))
    }

    /// `old-members`: the old mesh, its owner key, the mesh it crosses to and the members the
    /// old grant set counted, for the owner's tool that signs the crossing (`brambled ctl <dir>
    /// cross`); refused, saying why, on a box that holds no rooted membership of version 2.
    fn old_members(&self) -> Vec<Request> {
        let word = ("command", "old-members".to_owned());
        let fields = match &self.old {
            Some(Old {
                from: Some(from),
                owner: Some(owner),
                awaits: Some(awaits),
                members,
                ..
            }) => vec![
                word,
                ("from", hex(from)),
                ("owner", hex(owner)),
                ("mesh", hex(awaits.as_bytes())),
                (
                    "members",
                    members.iter().map(|m| hex(m)).collect::<Vec<_>>().join(","),
                ),
            ],
            Some(Old { from: Some(_), .. }) => vec![
                word,
                ("refused", "claimed".to_owned()),
                ("words", CLAIMED_WORDS.to_owned()),
            ],
            _ => vec![
                word,
                ("refused", "no-old-membership".to_owned()),
                (
                    "words",
                    "this box holds no membership of version 2: there is nothing to cross"
                        .to_owned(),
                ),
            ],
        };
        vec![Request::Print(event_line("reply", &fields))]
    }

    /// `membership <node id>`: the records that bind its key, the mesh, and the membership
    /// closure's heads (the parents of a taking back of them), whole, for the owner's tool that
    /// takes it back off the box.
    fn membership(&self, key: &NodeId) -> Vec<Request> {
        let ids = |ids: Vec<RecordId>| {
            ids.iter()
                .map(|id| hex(id.as_bytes()))
                .collect::<Vec<_>>()
                .join(",")
        };
        let (records, heads) = self
            .core
            .as_ref()
            .map_or((String::new(), String::new()), |c| {
                (ids(c.membership(key.as_bytes())), ids(c.membership_heads()))
            });
        vec![Request::Print(event_line(
            "reply",
            &[
                ("command", "membership".to_owned()),
                (
                    "mesh",
                    self.core
                        .as_ref()
                        .map(|c| hex(c.mesh().as_bytes()))
                        .unwrap_or_default(),
                ),
                ("node", key.to_string()),
                ("records", records),
                ("heads", heads),
            ],
        ))]
    }
}

impl Consumer for Gossip {
    fn channel(&self) -> Channel {
        Channel::GOSSIP
    }

    /// Gossip's keys are whole: `gossip/held` and `access/r/` ‖ record id.
    fn prefix(&self) -> &'static [u8] {
        b""
    }

    fn words(&self) -> &'static [&'static str] {
        &[
            "invite",
            "join",
            "enter",
            "id",
            "leave",
            "remove",
            "records",
            "membership",
            "old-members",
        ]
    }

    fn command(
        &mut self,
        now: Time,
        words: &[&str],
        random: &mut dyn FnMut(&mut [u8]),
    ) -> Vec<Request> {
        let command = match Command::parse_words(words) {
            Ok(command) => command,
            Err(reason) => {
                return vec![Request::Print(event_line(
                    "command-error",
                    &[("reason", reason)],
                ))];
            }
        };
        let word = command.word();
        let (input, fresh) = match command {
            Command::Invite => {
                let mut token = [0; 16];
                random(&mut token);
                (GossipCommand::Invite { token }, None)
            }
            Command::Join(invite) => {
                let fresh = self.fresh(invite.mesh());
                (GossipCommand::Join { invite }, fresh)
            }
            Command::Enter(admission) => {
                let fresh = self.fresh(admission.mesh());
                (GossipCommand::Enter { admission }, fresh)
            }
            Command::Leave => (GossipCommand::Leave, None),
            Command::LeaveForGood => {
                let own = self.node.node_id();
                return self.take_back(now, word, &own);
            }
            Command::Remove(node) => return self.take_back(now, word, &node),
            Command::Records(records) => return self.records(now, &records),
            Command::Membership(node) => return self.membership(&node),
            Command::OldMembers => return self.old_members(),
            Command::Id => {
                let mesh = self.node.mesh().map(|m| hex(m.as_bytes()));
                return vec![Request::Print(event_line(
                    "reply",
                    &[
                        ("command", word.to_owned()),
                        ("node", self.node.node_id().to_string()),
                        ("mesh", mesh.unwrap_or_else(|| "none".to_owned())),
                    ],
                ))];
            }
        };
        self.handle(now, Input::Command(input), fresh, Some(word))
    }

    fn link_up(&mut self, now: Time, peer: NodeId) -> Vec<Request> {
        self.handle(now, Input::PeerUp(peer), None, None)
    }

    fn link_down(&mut self, now: Time, peer: NodeId) -> Vec<Request> {
        self.handle(now, Input::PeerDown(peer), None, None)
    }

    fn message(&mut self, now: Time, peer: NodeId, bytes: Vec<u8>) -> Vec<Request> {
        self.handle(now, Input::Message { peer, bytes }, None, None)
    }

    /// The machine needs nothing from the other consumers. The lines read the boxes' facts in
    /// the map's entries: who is in reserve, for `away=yes`.
    fn hear(&mut self, _now: Time, note: &Note) -> Vec<Request> {
        if let Note::Entries(entries) = note {
            for entry in entries {
                if let Some(owner) = bramble_facts::owner_of(entry.key()) {
                    let facts = entry.value().and_then(|v| Facts::decode(v).ok());
                    if facts.as_ref().is_some_and(Facts::reserve) {
                        self.reserve.insert(owner);
                    } else {
                        self.reserve.remove(&owner);
                    }
                }
            }
        }
        Vec::new()
    }

    fn tick(&mut self, now: Time) -> Vec<Request> {
        self.handle(now, Input::Tick, None, None)
    }

    fn next_deadline(&self) -> Option<Time> {
        self.node.next_deadline()
    }
}

impl Gossip {
    /// A fresh core of `mesh` for `enter` or `join`, unless the node's core is of that mesh. A
    /// member's machine handed it refuses the other mesh itself, and the node keeps its own core.
    fn fresh(&self, mesh: MeshId) -> Option<(MeshId, Core)> {
        if self.core.as_ref().is_some_and(|c| c.mesh() == mesh) {
            return None;
        }
        Some((
            mesh,
            new_core(mesh, self.node.secret_key().clone(), self.wall),
        ))
    }
}

/// An empty core of `mesh`, signing with `key`, started now by the wall clock.
fn new_core(mesh: MeshId, key: SecretKey, wall: fn() -> u64) -> Core {
    Core::new(mesh, Box::new(NodeKey(key)), Addresses::default(), wall())
}

/// A record's key in the state store.
fn record_key(id: &RecordId) -> Vec<u8> {
    [RECORDS, id.as_bytes()].concat()
}

/// A line of the core's, ending in one newline.
fn ended(mut line: String) -> String {
    if !line.ends_with('\n') {
        line.push('\n');
    }
    line
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn health_word(health: Health) -> String {
    match health {
        Health::Up => "up",
        Health::Suspect => "suspect",
        Health::Down => "down",
    }
    .to_owned()
}
