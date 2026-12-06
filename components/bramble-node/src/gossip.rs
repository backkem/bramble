//! The first consumer of links: the `bramble-gossip` machine (membership, health, joining).
//!
//! Channel 1, the store prefix `gossip/` with one record (`gossip/stored`, the machine's blob),
//! and the commands `claim`, `invite` and `join <invite>`.
//!
//! It tells the other consumers the mesh (once, when the grant set first names one), the
//! members (at boot, and after every call that changed the grant set), each member's
//! incarnation when it is first known or rises (this node's own among them), and each health
//! change, in that order within a call: a member added and seen `up` in one call is a member
//! before its health is told, and a box seen `up` again after a boot has its new incarnation
//! told first.

use std::collections::{BTreeMap, BTreeSet};

use bramble_facts::Facts;

use bramble_gossip::{
    Command as GossipCommand, Config, Event, Health, Input, Node, Output, Refusal, Reply, Time,
};
use bramble_membership::{Digest, Invite, MeshId, NodeId};

use crate::consumer::{Consumer, Note, Request};
use crate::invite_text;
use crate::lines::{Command, event_line};
use crate::link::Channel;

/// Gossip as a consumer: the machine, with its outputs turned into requests and lines.
pub(crate) struct Gossip {
    node: Node,
    /// The grant set's digest when the members were last told; `None` before the first time.
    told: Option<Option<Digest>>,
    /// The mesh as last told.
    mesh_told: Option<MeshId>,
    /// The members as last told.
    members: Vec<NodeId>,
    /// Each member's incarnation as last told.
    incarnations: BTreeMap<NodeId, u64>,
    /// The members whose facts state a label (in reserve, decision 0031), as the map holds them.
    reserve: BTreeSet<NodeId>,
}

/// Gossip's prefix in the state store.
pub(crate) const PREFIX: &[u8] = b"gossip/";

/// Gossip's one entry in the state store, under its prefix: the machine's stored blob.
pub(crate) const STORED: &[u8] = b"stored";

impl Gossip {
    /// Boots the machine from its stored blob, if any; `entropy` makes a new key otherwise.
    pub(crate) fn boot(
        stored: Option<&[u8]>,
        entropy: [u8; 32],
        now: Time,
    ) -> Result<(Gossip, Vec<Request>), bramble_gossip::Error> {
        let (node, outputs) = Node::boot(Config::default(), stored, entropy, now)?;
        let mut gossip = Gossip {
            node,
            told: None,
            mesh_told: None,
            members: Vec::new(),
            incarnations: BTreeMap::new(),
            reserve: BTreeSet::new(),
        };
        let requests = gossip.carry(outputs, None);
        Ok((gossip, requests))
    }

    /// The machine.
    pub(crate) fn node(&self) -> &Node {
        &self.node
    }

    /// The machine's outputs as requests, in order; then the members, if the grant set changed
    /// since they were last told (or never were), and the health changes.
    fn carry(&mut self, outputs: Vec<Output>, command: Option<&str>) -> Vec<Request> {
        let mut requests = Vec::with_capacity(outputs.len() + 1);
        let mut healths = Vec::new();
        for output in outputs {
            requests.push(match output {
                Output::Persist(value) => Request::Store {
                    key: STORED.to_vec(),
                    value,
                },
                Output::Send { peer, bytes } => Request::Send { peer, bytes },
                Output::Close(peer) => Request::Close(peer),
                // The incarnation a `leave` left: the node goes on with the next one.
                Output::Reply(Reply::Leaving) => Request::Print(event_line(
                    "reply",
                    &[
                        ("command", "leave".to_owned()),
                        (
                            "incarnation",
                            self.node
                                .incarnation(&self.node.node_id())
                                .map_or(0, |i| i.saturating_sub(1))
                                .to_string(),
                        ),
                        ("quiet-ms", Config::default().down.to_string()),
                    ],
                )),
                Output::Reply(reply) => Request::Print(reply_line(command.unwrap_or("?"), reply)),
                Output::Event(event) => {
                    if let Event::Health { node, health } = &event {
                        healths.push(Request::Tell(Note::Health(*node, *health)));
                    }
                    Request::Print(self.event_line(event))
                }
                other => Request::Print(event_line("output", &[("text", format!("{other:?}"))])),
            });
        }
        let grants = self.node.grants();
        let digest = grants.map(|g| g.digest());
        if self.told != Some(digest) {
            self.told = Some(digest);
            if let Some(g) = grants
                && self.mesh_told != Some(g.mesh())
            {
                self.mesh_told = Some(g.mesh());
                requests.push(Request::Tell(Note::Mesh(g.mesh())));
            }
            let members: Vec<NodeId> =
                grants.map_or_else(Vec::new, |g| g.resolve().iter().copied().collect());
            self.members.clone_from(&members);
            self.incarnations.retain(|m, _| members.contains(m));
            requests.push(Request::Tell(Note::Members(members)));
        }
        for m in &self.members {
            if let Some(incarnation) = self.node.incarnation(m)
                && self.incarnations.get(m) != Some(&incarnation)
            {
                // This node's own incarnation rising within a boot: it heard a beat of its own
                // later than its own, so it booted from state older than its last boot. Said,
                // since replicas and endpoints are named by it (decision 0029, finding 7).
                if *m == self.node.node_id()
                    && let Some(was) = self.incarnations.get(m)
                {
                    requests.push(Request::Print(crate::lines::event_line(
                        "incarnation-raised",
                        &[("from", was.to_string()), ("to", incarnation.to_string())],
                    )));
                }
                self.incarnations.insert(*m, incarnation);
                requests.push(Request::Tell(Note::Incarnation(*m, incarnation)));
            }
        }
        requests.extend(healths);
        requests
    }

    fn event_line(&self, event: Event) -> String {
        match event {
            Event::MemberAdded(node) => event_line("member-added", &[("node", node.to_string())]),
            Event::Health { node, health } => {
                let mut fields = vec![("node", node.to_string()), ("state", health_word(health))];
                // A box that said it comes and goes is away, not at fault (decision 0031).
                if health != Health::Up && self.reserve.contains(&node) {
                    fields.push(("away", "yes".to_owned()));
                }
                event_line("health", &fields)
            }
            Event::DigestChanged(digest) => {
                let grants = self.node.grants().map_or(0, |g| g.len());
                event_line(
                    "digest",
                    &[
                        ("value", digest.to_string()),
                        ("grants", grants.to_string()),
                    ],
                )
            }
            Event::TokenConflict(conflict) => {
                let nodes: Vec<String> = conflict.nodes().iter().map(NodeId::to_string).collect();
                event_line(
                    "token-conflict",
                    &[
                        ("inviter", conflict.inviter().to_string()),
                        ("nodes", nodes.join(",")),
                    ],
                )
            }
            Event::Joined(mesh) => event_line("joined", &[("mesh", mesh.to_string())]),
            Event::JoinRefused { peer, reason } => event_line(
                "join-refused",
                &[("peer", peer.to_string()), ("reason", refusal_word(reason))],
            ),
            other => event_line("event", &[("text", format!("{other:?}"))]),
        }
    }
}

impl Consumer for Gossip {
    fn channel(&self) -> Channel {
        Channel::GOSSIP
    }

    fn prefix(&self) -> &'static [u8] {
        PREFIX
    }

    fn words(&self) -> &'static [&'static str] {
        &["claim", "invite", "join", "enter", "id", "leave"]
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
        let input = match command {
            Command::Claim => {
                let mut nonce = [0; 32];
                random(&mut nonce);
                GossipCommand::Claim { nonce }
            }
            Command::Invite => {
                let mut token = [0; 16];
                random(&mut token);
                GossipCommand::Invite { token }
            }
            Command::Join(invite) => GossipCommand::Join { invite },
            Command::Enter(grants) => GossipCommand::Enter { grants },
            Command::Leave => GossipCommand::Leave,
            Command::Id => {
                let mesh = self.node.grants().map(|g| g.mesh().to_string());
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
        let outputs = self.node.handle(now, Input::Command(input));
        self.carry(outputs, Some(word))
    }

    fn link_up(&mut self, now: Time, peer: NodeId) -> Vec<Request> {
        let outputs = self.node.handle(now, Input::PeerUp(peer));
        self.carry(outputs, None)
    }

    fn link_down(&mut self, now: Time, peer: NodeId) -> Vec<Request> {
        let outputs = self.node.handle(now, Input::PeerDown(peer));
        self.carry(outputs, None)
    }

    fn message(&mut self, now: Time, peer: NodeId, bytes: Vec<u8>) -> Vec<Request> {
        let outputs = self.node.handle(now, Input::Message { peer, bytes });
        self.carry(outputs, None)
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
        let outputs = self.node.handle(now, Input::Tick);
        self.carry(outputs, None)
    }

    fn next_deadline(&self) -> Option<Time> {
        self.node.next_deadline()
    }
}

fn reply_line(command: &str, reply: Reply) -> String {
    let command = ("command", command.to_owned());
    match reply {
        Reply::Claimed(mesh) => event_line("reply", &[command, ("mesh", mesh.to_string())]),
        Reply::Invite(invite) => event_line("reply", &[command, ("invite", invite_text(&invite))]),
        Reply::Joining(mesh) => event_line("reply", &[command, ("mesh", mesh.to_string())]),
        Reply::Entered(mesh) => event_line("reply", &[command, ("mesh", mesh.to_string())]),
        Reply::Refused(e) => event_line("reply", &[command, ("refused", e.to_string())]),
        other => event_line("reply", &[command, ("text", format!("{other:?}"))]),
    }
}

fn invite_text(invite: &Invite) -> String {
    invite_text::encode(invite)
}

fn health_word(health: Health) -> String {
    match health {
        Health::Up => "up",
        Health::Suspect => "suspect",
        Health::Down => "down",
    }
    .to_owned()
}

fn refusal_word(reason: Refusal) -> String {
    match reason {
        Refusal::TokenUsed => "token-used",
        Refusal::InviterUnknown => "inviter-unknown",
        Refusal::WrongMesh => "wrong-mesh",
        Refusal::NotMember => "not-member",
        _ => "other",
    }
    .to_owned()
}
