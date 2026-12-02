//! The seam between the node's framework and its consumers.
//!
//! A **consumer** is a part of the node that speaks to other nodes over links. It has a channel
//! of its own on every link, a prefix of its own in the state store and command words of its
//! own on stdin. It hears links come and go, messages on its channel, its commands, time, and
//! what other consumers tell; it answers with [`Request`]s, which the node carries out in order.
//! Five exist: gossip ([`crate::gossip`], channel 1, `gossip/`, `claim` `invite` `join`), the
//! shared map ([`crate::state`], channel 2, `state/`, `put` `delete` `get` `map` `fill`), the
//! object store ([`crate::objects`], channel 3, `store/`, `object-*`), the app network
//! ([`crate::net`], channel 4, which it sends nothing on yet, `net/`, `endpoint-*` `appnet`) and
//! the apps ([`crate::apps`], channel 5, which it sends nothing on, `apps/`, `app-*`).
//!
//! Adding one is a value of a new type that implements [`Consumer`], a channel number, a
//! prefix, its command words, and one more element where the host lists its consumers
//! (`Host::consumer`). Nothing else changes.
//!
//! # What consumers tell each other
//!
//! No consumer holds another. What one needs from another goes through the host as a
//! [`Note`]: a consumer asks for one to be told ([`Request::Tell`]), and the host hands it to
//! every *other* consumer ([`Consumer::hear`]), which takes what it understands and ignores
//! the rest. The vocabulary is closed and small: the mesh, the members, their health and their
//! incarnations (from gossip), entries of the shared map that changed (from the map), a write
//! to the map with its answer (asked by any consumer, answered by the map), and what became of
//! a replica (told by the host for its app host, `apphost.rs`). The order in which notes are
//! delivered is the host's ("Cross-consumer effects" in `host.rs`).

use bramble_apps::{ReplicaEvent, Template};
use bramble_gossip::{Health, Time};
use bramble_membership::{MeshId, NodeId};
use bramble_state::{Change, Entry};

use crate::front::FrontPlan;
use crate::link::Channel;
use crate::net::RouterPlan;
use crate::s3::Answer;
use crate::tunnels::TunnelOp;

/// Something a consumer asks the node to do. The node does them in order. Stores and forgets
/// in a row are written together, and are durable before anything after them is done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    /// Send `bytes` to `peer` on the consumer's channel; dropped if there is no link, or if
    /// the consumer's channel on that link is being reset.
    Send { peer: NodeId, bytes: Vec<u8> },
    /// Close the link to `peer`: every consumer hears that it went down.
    Close(NodeId),
    /// Store `value` under the consumer's prefix and `key`, replacing what is there.
    Store { key: Vec<u8>, value: Vec<u8> },
    /// Remove the record under the consumer's prefix and `key`.
    Forget(Vec<u8>),
    /// Print an event line.
    Print(String),
    /// Tell every other consumer this note.
    Tell(Note),
    /// The answer to a client's request of the store interface (`crate::clients`), by the
    /// token the interface gave it.
    Answer { token: u64, answer: Answer },
    /// The consumer cannot go on (a disk of its own failed): the node stops, as it does when
    /// the state store fails, and sends nothing more.
    Fail(String),
    /// Make the box's router this (`bramble:node/fabric`): asked by the app network.
    Program(RouterPlan),
    /// Add or remove a tunnel on the box's router (decision 0019): asked by the app network,
    /// after the router was programmed. The node follows the router's tunnel events from then
    /// on and hands them to the app network.
    Tunnel(TunnelOp),
    /// Ask the fabric for the router's tunnels as they are now (after lost events): the answer
    /// goes to the app network.
    ListTunnels,
    /// Dial this address too, from now on, as a configured peer is dialed: a member's system
    /// address, looked up in the shared map (decision 0019). Asked once per address.
    Reach(std::net::SocketAddr),
    /// Start replica `replica` of `app`, running `template`, on the box's app segment (the app
    /// host): asked by the apps consumer, which hears what becomes of it as [`Note::Replica`].
    /// `incarnation` is this box's, which names the replica apart from earlier boots'.
    StartReplica {
        replica: u64,
        app: String,
        template: Box<Template>,
        incarnation: u64,
    },
    /// Stop replica `replica`. No answer.
    StopReplica { replica: u64 },
    /// Make the box's front this, or remove it (`None`), through `bramble:node/fabric`
    /// (decision 0030): asked by the app network. The node follows what the front says it holds
    /// from then on and hands it to the app network.
    Front(Option<FrontPlan>),
}

/// What one consumer tells the others, through the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Note {
    /// The mesh this node is a member of, told once, before the first members that hold it.
    Mesh(MeshId),
    /// The members, as gossip's grant set resolves them now: at boot, and after every call
    /// that changed the grant set. Empty while the node holds no grants.
    Members(Vec<NodeId>),
    /// A member's health changed, as gossip judges it.
    Health(NodeId, Health),
    /// A member's incarnation as gossip knows it now (this node's own among them): told when it
    /// is first known and whenever it rises (the member booted again), before any health change
    /// of the same call, so that a box seen `up` again is never judged by its earlier boot's
    /// records.
    Incarnation(NodeId, u64),
    /// Entries of the shared map changed, as they are now (tombstones included): after every
    /// call that changed any, and every entry the map holds at boot.
    Entries(Vec<Entry>),
    /// `asker` asks the shared map to write `change`. Answered by [`Note::Written`] once the
    /// write is durable in the state store, or refused.
    Write {
        asker: Channel,
        request: u64,
        change: Change,
    },
    /// The answer to [`Note::Write`]: whether the map took the write, durably.
    Written {
        asker: Channel,
        request: u64,
        written: bool,
    },
    /// What became of a replica [`Request::StartReplica`] asked for: told by the host for its
    /// app host, to every consumer.
    Replica { replica: u64, event: ReplicaEvent },
    /// The name this box's front holds for each app on its site's LAN, by app: told by the app
    /// network whenever it changes (empty while the box holds no front).
    LanHeld(std::collections::BTreeMap<String, String>),
}

/// The surface every consumer of links offers the node.
pub(crate) trait Consumer {
    /// Its channel on every link.
    fn channel(&self) -> Channel;
    /// The prefix of its keys in the state store, ending in `/`.
    fn prefix(&self) -> &'static [u8];
    /// The first words of the command lines it answers.
    fn words(&self) -> &'static [&'static str];
    /// A command line whose first word is one of [`words`](Self::words), split into words.
    /// `random` fills the random bytes it needs (a nonce, a token id).
    fn command(
        &mut self,
        now: Time,
        words: &[&str],
        random: &mut dyn FnMut(&mut [u8]),
    ) -> Vec<Request>;
    /// A link to `peer` came up, or replaced the one there was, or the consumer's channel on
    /// it was reset and is usable again.
    fn link_up(&mut self, now: Time, peer: NodeId) -> Vec<Request>;
    /// The link to `peer` went down, or the consumer's channel on it is being reset.
    fn link_down(&mut self, now: Time, peer: NodeId) -> Vec<Request>;
    /// `peer` sent `bytes` on this consumer's channel.
    fn message(&mut self, now: Time, peer: NodeId, bytes: Vec<u8>) -> Vec<Request>;
    /// Another consumer told `note`. A consumer ignores notes it has no use for.
    fn hear(&mut self, now: Time, note: &Note) -> Vec<Request>;
    /// Time passed; called at or after [`next_deadline`](Self::next_deadline).
    fn tick(&mut self, now: Time) -> Vec<Request>;
    /// When to call [`tick`](Self::tick) if nothing else happens.
    fn next_deadline(&self) -> Option<Time>;
}
