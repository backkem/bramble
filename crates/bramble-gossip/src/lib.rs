//! How a mesh's records spread and who is alive in it: one sans-IO state machine per node.
//!
//! The access core's records are what it carries, and who is a member is asked of the core
//! (decision 0081). Its wire is version `3`; a box of the old release, version 2, is read once by
//! [`crossing`] when it crosses to this one, and a peer that speaks version 2 is closed.
//!
//! ```text
//!  command (enter, invite, join, leave) ─┐                       ┌─▶ send(peer, bytes), close(peer)
//!  peer-up / peer-down ──────────────────┤                       ├─▶ persist(held), keep(record)
//!  message(peer, bytes) ─────────────────┼─▶ handle(now, core) ──┼─▶ event (member-added, health, …)
//!  time passing ─────────────────────────┘                       └─▶ reply to a command
//! ```
//!
//! A [`Node`] holds the node's key, its incarnation, the mesh it is in or is joining, a pending
//! invite, what it believes about every member's health, and its links. It never does I/O, reads a
//! clock or draws randomness: the caller boots it from its stored blob (or none) and 32 random
//! bytes, passes each [`Input`] with the current [`Time`], carries out the [`Output`]s in order,
//! and calls again at [`Node::next_deadline`]. The same machine runs inside the node component,
//! in the simulator and in tests. The records are the access core's ([`Core`]): the caller holds
//! the one core of the node's mesh and hands it to every call, and the machine asks it everything
//! about membership through its face (`members`, `is_member`, `reconcile_start`, `reconcile`,
//! `wanted`, `join`, `invite`, `said`). The machine holds no rule of its own about who is a
//! member, and checks no signature: a peer's word of leaving and its signed incarnation are the
//! core's to check ([`Core::said`]).
//!
//! The byte formats are specified in the repository's `docs/protocol.md` ("Gossip").
//!
//! # The core of a mesh
//!
//! [`Node::mesh`] says which mesh the caller makes a core for: the one in `gossip/held`, after a
//! boot, read back with [`Core::restore`] from the records the node kept; the admission's for
//! [`Command::Enter`]; the invite's for [`Command::Join`] (an empty core, the **candidate**, which
//! the mesh's members fill with the membership closure). The caller passes `None` while the node
//! names no mesh. A record the caller inserts into the core itself (a taking back the owner's
//! tool made) is seen at the next call: every call ends by comparing the core's digest with the
//! last one, and members, health and links follow.
//!
//! # Links
//!
//! The transport has already authenticated the peer, so a peer is its node id. Messages on one
//! link are reliable and ordered; links come and go ([`Input::PeerUp`], [`Input::PeerDown`]).
//! Nothing else is assumed: no order across links, any delay, and anything may be sent again on a
//! new link. Each side's first message on a link is a **hello** naming the mesh it is in or is
//! joining (or none) and its digest; a peer is **of this mesh** if its last hello named this
//! node's mesh.
//!
//! # Sync
//!
//! Each node tells every peer of its mesh its digest: in its hello, in a `digest` message when its
//! set changes, in every heartbeat. Of two whose digests differ, the lower node key starts a
//! reconciliation (`ranges`, [`Core::reconcile_start`]), one open on a link at a time, ended by a
//! `ranges` that skips everything (sent by the side that would answer so) or given up, with that
//! `ranges`, after the suspect interval without a move, on every link, whether or not the peer is a
//! member and whether or not this node beats; once ended, not started again on the same two digests
//! until its next heartbeat to that peer, unless this node's digest moved since it last sent that
//! reconciliation a `ranges` (what it took meanwhile from another peer, which the end did not
//! compare): then the next starts at once. The other answers an unequal digest with its own. A
//! `ranges` is answered by up to three things, each held to the core's pace (decision 0081, "Its
//! pace"): the records the asker lacks, one `records` message's worth; a `want` of at most 64 ids
//! it listed that this node lacks; the core's next `ranges`. A `want` is answered with records
//! ([`Core::wanted`]). One reconciliation **feeds** a node at a time: while one gives it records
//! new to it (inserted, or waiting for a parent), it starts none on another link, answers another's
//! start once that one ends, and ends another that gives it records too. A feed that gives the core
//! nothing for the suspect interval is given up, however it moves; and a feed from a peer the core
//! does not count a member is ended as soon as a member peer's reconciliation would start, starts
//! or gives this node records (decision 0081, slice 4h). Records are taken only from a peer of the
//! mesh, each inserted into the core in order; one not admissible is dropped (its line an event),
//! one whose parent is missing waits for it (at most 64 MiB) and is inserted after it. Each new
//! record is an [`Output::Keep`], before any send of the same call. A few new heads made on the box
//! (not given by a peer) are pushed at once to every peer of the mesh, before the digest that names
//! them.
//!
//! # Members, and removal
//!
//! The members are the core's ([`Core::members`]). A member a taking back removes is passed over
//! at once ([`Event::MemberRemoved`]); a node the core no longer counts a member stops beating and
//! says so ([`Event::Removed`]), and is given then what a joining node is given. A peer the core
//! does not count a member gets sync (if it is of the mesh) and the join exchange, nothing else:
//! its heartbeats are not taken and nothing else it sends is acted on.
//!
//! # Health
//!
//! Every member has a **beat**: an **incarnation**, raised at every boot and persisted, and a
//! **counter**, reset at boot and bumped every [`Config::heartbeat`] (default 1 s). Beats are
//! ordered by (incarnation, counter), so a restarted node's first beat is later than any before
//! it. On every bump a member sends each member peer a **heartbeat**: its digest and a vector
//! holding its own beat always and the beats it holds for other members, the lowest node ids of
//! them that fit one message. Each entry carries its **age**: how long ago, on the sender's clock,
//! that beat rose there (zero for the sender's own). Ages are durations, so no two clocks need
//! agree, and along a chain of relays they add up.
//!
//! A receiver takes a beat as risen `age` before now. It keeps, per member, the highest beat it has
//! been handed and, for that beat, the earliest moment it rose: a maximum, so the same heartbeats
//! give the same state in any order across links. The time a heartbeat spends on the link is not in
//! its age (it cannot be measured without clocks), so a beat may look younger than it is by its
//! delivery delay, and by nothing else; in particular a node's own estimate handed back to it, a
//! little younger for the trip, changes nothing. An age too large for its four bytes (some 49
//! days) means "too old to tell", and is ignored.
//!
//! **Signed incarnations** (decision 0065). A member signs, with its node key, the mesh id of the
//! core's seed, its node id and its incarnation, and sends this signed incarnation on each link to
//! a member before its first heartbeat of that incarnation. One is told once a link: a node keeps,
//! per link, the latest incarnation of each node it told the peer or the peer told it, and tells
//! the peer one only if it is later; it keeps one about a node it does not count a member yet until
//! it does. No beat of an incarnation later than the one its member signed is taken: others can
//! relay a member's incarnation, never mint one.
//!
//! A member whose beat rose [`Config::suspect`] (default 5 s) ago or more is [`Health::Suspect`],
//! and [`Health::Up`] again as soon as a later beat arrives that is younger than that. A beat that
//! arrives already old does not make its member `up`. [`Health::Down`] is this node's own
//! observation (decision 0065): a member is `down` once its beat has not risen here (a later beat
//! taken) for [`Config::down`] (default 15 s), or once it said it leaves; what others say of a
//! beat's age can make it `suspect`, never `down`. A member not heard from since this node booted
//! or learned of it is `down`. Because beats travel through intermediaries, A learns that C is
//! alive through B. Only members have health, health is never persisted, and it never changes
//! membership.
//!
//! If a node restarts from state older than its last boot, it may reuse an incarnation. A node
//! handed its own signed incarnation later than its current one moves past it; one handed a later
//! counter of its current incarnation (said for it, or from its own earlier life) moves to its next
//! incarnation, which only it can sign. So even then a restart is neither silence nor the past. An
//! incarnation at the maximum is not moved past: the node reports [`Event::IncarnationSpent`], and
//! a stored incarnation at the maximum refuses to boot.
//!
//! **Bounds.** Call a heartbeat's **delay** the time from the call that made it on its sender to
//! the call that takes it in on its receiver, and a beat's delay to a node the sum over the
//! heartbeats that carried it there. If a member `x` falls silent at `T` (sends nothing after
//! `T`), then from `T + suspect + D` on no node `y` sees `x` `up`, and from `A + down` on `y` sees
//! it `down`, where `D` is the greatest delay of a beat of `x` that reached `y` and `A` is when the
//! last beat of `x` reached `y` (`A ≤ T + D` when beats reach `y` as they rise). This holds
//! whatever links come and go and whoever restarts: a reconnection hands over old beats, but with
//! their age (a node that took the last beat late, or restarted since, is `suspect` until then).
//! With hops of at most `L` ms over at most `h` hops, `D ≤ h·L`; with links that deliver at once,
//! `D = 0`.
//!
//! **Reach.** A relay passes beats on at its own heartbeat, so a beat ages by up to a heartbeat
//! interval at each relay: over `h` hops of at most `L` that stay up, a live member's latest beat
//! is at most `(h + 1)·heartbeat + h·L` old where it arrives. While that is less than `suspect`
//! (with the defaults and fast links, up to three hops), `y` sees a live `x` `up` throughout; if
//! `x` falls silent at `T`, `y` sees it `suspect` no earlier than `T + suspect − heartbeat`; and
//! when `x` is reachable again at `R`, also after a restart, `y` sees it `up` by
//! `R + h·(heartbeat + L)`. Farther away, a live member may look `suspect` now and then, because
//! its beats really are that old when they arrive (it is never `down` while
//! `(h + 1)·heartbeat + h·L < down`).
//!
//! The first time a node hears of a member, it reports the member's health even if it is unchanged
//! (`suspect`, from a beat that arrives already old), so that the caller can tell a member heard of
//! from one never heard of.
//!
//! **Leaving** (decision 0063). [`Command::Leave`] signs a word that this node leaves its
//! incarnation, over the mesh id, its node id and the incarnation, and sends it on every link to a
//! member. A member that takes in such a word, signed by that member and newer than any it holds
//! (and not older than the beat it holds), sees the member `down` at once, until a beat of a later
//! incarnation arrives, and passes the word on to its other member peers, once; anything else is
//! dropped. So the word crosses each link at most once each way and reaches every member linked,
//! however far. The node that left is then silent for the `down` interval: it sends no heartbeat
//! and reports no member `down` by a word of leaving (it passes the word on), so it is `down`
//! everywhere, as if it had vanished, and its own store takes no copy for a member that leaves with
//! it. After that it beats with its next incarnation: a node that kept running is `up` again. Only
//! the member itself can say it leaves, and a word replayed after its next beat changes nothing. A
//! member also hands the words it holds, of members `down` since, to every new link to a member,
//! so a node that comes later, or was away, knows at once.
//!
//! # Joining
//!
//! A joining node holds a candidate of the invite's mesh, says hello naming it, and is given the
//! membership closure. A peer has **proven** membership when the candidate counts its key a
//! member; the node presents the invite record to the proven peer with the lowest key it has not
//! tried (or that refused it before its digest changed). A member makes a membership grant naming
//! the link's key ([`Core::join`]); the grant reaches the joiner by sync, and the joiner is a
//! member once its candidate counts it one ([`Event::Joined`]). A refusal carries the core's code
//! ([`JoinCode`]).
//!
//! A member closes a link whose peer names another mesh, after a `refused` with the core's code
//! for it (`other-mesh`), so that the peer can say why. A hello of version 2, a peer's first
//! message, closes the link: [`Event::OlderPeer`], once per peer and boot. A message that does not
//! decode, or arrives before the peer's hello, is dropped without any effect.
//!
//! # Stored state
//!
//! One versioned blob, `gossip/held`, holds the secret key, the incarnation, the mesh the node is
//! in or awaits, and a pending invite. The machine emits [`Output::Persist`] whenever it changes
//! (always at boot, since the incarnation is raised); the records are the core's, each kept by an
//! [`Output::Keep`]. A node whose stored state is gone is a new node of no mesh.
//!
//! # Outputs
//!
//! One call's outputs come in a fixed order: at most one persist, then the records to keep, then
//! the reply, then sends and closes in the order made, then events. Collections are ordered, links
//! are visited in ascending order of node id, and nothing depends on the platform's word size, so
//! the same inputs give the same output bytes on every platform.
//!
//! **Bounds.** A message is at most 64 KiB, and the records that wait for a parent at most 64 MiB.
//! Every allocation driven by a peer's bytes is bounded by these. An idle member with `p` member
//! peers in a mesh of `n` sends `p` heartbeats per heartbeat interval, each `36 + 52·n` bytes or
//! fewer (at most 1,259 entries), and nothing else.
//!
//! [`Core`]: bramble_access::hook::Core
//! [`Core::said`]: bramble_access::hook::Core::said
//! [`Core::restore`]: bramble_access::hook::Core::restore
//! [`Core::reconcile_start`]: bramble_access::hook::Core::reconcile_start
//! [`Core::wanted`]: bramble_access::hook::Core::wanted
//! [`Core::members`]: bramble_access::hook::Core::members
//! [`Core::join`]: bramble_access::hook::Core::join
//! [`JoinCode`]: bramble_access::hook::JoinCode
#![no_std]
#![deny(missing_docs)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects
    )
)]

extern crate alloc;

/// Whether a mutation (`mutation::Mutation`) is on: never, unless the test-only feature
/// `mutation` is.
macro_rules! mutated {
    ($m:ident) => {{
        #[cfg(feature = "mutation")]
        let on = crate::mutation::on(crate::mutation::Mutation::$m);
        #[cfg(not(feature = "mutation"))]
        let on = false;
        on
    }};
}

mod codec;
pub mod crossing;
mod error;
mod health;
pub(crate) mod held;
mod message;
#[cfg(feature = "mutation")]
pub mod mutation;
mod node;
#[cfg(test)]
mod tests;
mod time;

pub use error::Error;
pub use health::Health;
pub use time::{Config, Stamp, Time};

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use bramble_access::hook::{Admission, Invite, JoinCode, MeshId, RecordId};
use bramble_keys::NodeId;

pub use node::{BEATS_KEPT, Node};

/// The mesh a `gossip/held` blob names: the mesh of the core to hand [`Node::boot`] (made, and
/// read back with [`Core::restore`] from the records kept for that mesh). `None` for a node of no
/// mesh. Fails with [`Error::Stored`] for bytes [`Node::boot`] would refuse.
pub fn mesh_of(held: &[u8]) -> Result<Option<MeshId>, Error> {
    held::Held::decode(held).map(|h| h.mesh)
}

/// The node key a `gossip/held` blob holds: what the core of [`mesh_of`]'s mesh signs with,
/// made before [`Node::boot`]. Fails as [`mesh_of`] does.
pub fn key_of(held: &[u8]) -> Result<bramble_keys::SecretKey, Error> {
    held::Held::decode(held).map(|h| h.key)
}

#[cfg(doc)]
use bramble_access::hook::Core;

/// One thing that happened, handed to [`Node::handle`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Input {
    /// Nothing happened but time passed, or the caller changed the core: call with this at
    /// [`Node::next_deadline`], and after inserting a record of its own.
    Tick,
    /// A link to `peer` came up, authenticated; a second one replaces the first.
    PeerUp(NodeId),
    /// The link to `peer` went down.
    PeerDown(NodeId),
    /// `peer` sent `bytes` on its link, in the order sent.
    Message {
        /// The authenticated sender.
        peer: NodeId,
        /// The message, exactly as received.
        bytes: Vec<u8>,
    },
    /// A command from the owner or the node.
    Command(Command),
}

/// A command. Each gets exactly one [`Reply`]. The random bytes one needs are passed in.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Command {
    /// Become a member of the admission's mesh (decision 0059): its records inserted into the
    /// core the caller made for that mesh, which must then count this node a member. A pending
    /// join is dropped. On a member of the same mesh, the records are inserted.
    Enter {
        /// The admission, as received out of band.
        admission: Admission,
    },
    /// An invite of this node, if the core counts it a member.
    Invite {
        /// A random token id.
        token: [u8; 16],
    },
    /// Join the invite's mesh, with the empty core the caller made for it: keep the invite and
    /// present it to the first peer that proves to be a member.
    Join {
        /// The invite, as received out of band.
        invite: Invite,
    },
    /// Tell every linked member that this node is leaving (decision 0063), as version 2.
    Leave,
}

/// The answer to a [`Command`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reply {
    /// The node is a member of this mesh.
    Entered(MeshId),
    /// The invite, to hand to the new node out of band.
    Invite(Invite),
    /// The invite is kept; the node presents it when it reaches a member.
    Joining(MeshId),
    /// The word went to every linked member.
    Leaving,
    /// The command was refused, and nothing changed (but records an admission inserted).
    Refused(Refused),
}

/// Why a command was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refused {
    /// The node is a member of another mesh.
    OtherMesh,
    /// The node is no member, so it cannot invite or say it leaves.
    NotAMember,
    /// The admission's records do not count this node a member, in the core's lines: the
    /// records not taken, one line each, and last why the node is no member (`Core::entered`:
    /// `ended-key` for a key taken back).
    NotAdmitted(Vec<String>),
    /// No core of the node's mesh was handed to the call.
    NoCore,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OtherMesh => f.write_str("a member of another mesh"),
            Self::NotAMember => f.write_str("not a member of the mesh"),
            Self::NotAdmitted(_) => f.write_str("the admission does not admit this node"),
            Self::NoCore => f.write_str("no core of the node's mesh"),
        }
    }
}

/// Something for people and tests to see.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// The core counts a node a member that it did not (this node included).
    MemberAdded(NodeId),
    /// The core no longer counts a node a member (a taking back, a leaving for good): passed over
    /// at once.
    MemberRemoved(NodeId),
    /// A member's health changed, or it was heard of for the first time.
    Health {
        /// The member.
        node: NodeId,
        /// Its health now.
        health: Health,
    },
    /// The record set has a new digest.
    DigestChanged([u8; 32]),
    /// This node's incarnation is at the maximum and it was to move past it.
    IncarnationSpent,
    /// This node became a member of the mesh, by a join or an admission.
    Joined(MeshId),
    /// The core no longer counts this node a member: it was taken back, or left for good. It
    /// stops beating and keeps its links.
    Removed(MeshId),
    /// A member refused this node's invite, with the core's code.
    JoinRefused {
        /// The member that refused.
        peer: NodeId,
        /// Its code.
        code: JoinCode,
    },
    /// A member of another mesh closed the link (`refused` code `3`).
    OtherMesh(NodeId),
    /// A member peer holds the record set this node holds, by the digest of a heartbeat, a digest
    /// message or a hello. `sent` says as of when (`spec/freshness.md`): the node tells its core
    /// `Core::in_step(sent)`. It is there only for a heartbeat that carries this node's own beat
    /// of its current incarnation, one it sent within its last [`BEATS_KEPT`]; otherwise (a node
    /// that sends no beat, being no member, or an echo too old, of another incarnation or never
    /// sent) the sets are the same as of no time known, and nothing is stamped.
    InStep {
        /// The peer.
        peer: NodeId,
        /// The caller's wall clock when this node first sent the beat the peer echoed.
        sent: Option<Stamp>,
    },
    /// A peer said hello in version 2 and the link was closed: it speaks the older membership and
    /// is no member of this mesh until it runs this release. Once per peer and boot; the node
    /// writes `gossip-older peer=<id> version=2` (decision 0081, "Two versions").
    OlderPeer(NodeId),
    /// A line of the core's to write in the node's journal: a record not taken (but for missing
    /// parents), a join refused here.
    Line(String),
}

/// Something for the caller to carry out, in the order given (the module docs, "Outputs").
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Output {
    /// Store these bytes as `gossip/held`, and pass them to [`Node::boot`] next time. They hold
    /// the secret key.
    Persist(Vec<u8>),
    /// Keep this record under its id (`access/r/` ‖ id), durably before the sends after it.
    Keep {
        /// Its id.
        id: RecordId,
        /// Its bytes, as the core holds them.
        bytes: Vec<u8>,
    },
    /// The reply to this call's command.
    Reply(Reply),
    /// Send `bytes` to `peer` on its link.
    Send {
        /// The receiver.
        peer: NodeId,
        /// The message.
        bytes: Vec<u8>,
    },
    /// Close the link to `peer`, once what was given to send to it before is sent.
    Close(NodeId),
    /// An event.
    Event(Event),
}

impl fmt::Debug for Output {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Persist(bytes) => f
                .debug_struct("Persist")
                .field("len", &bytes.len())
                .finish(),
            Self::Keep { id, bytes } => f
                .debug_struct("Keep")
                .field("id", id)
                .field("len", &bytes.len())
                .finish(),
            Self::Reply(reply) => f.debug_tuple("Reply").field(reply).finish(),
            Self::Send { peer, bytes } => f
                .debug_struct("Send")
                .field("peer", peer)
                .field("len", &bytes.len())
                .finish(),
            Self::Close(peer) => f.debug_tuple("Close").field(peer).finish(),
            Self::Event(event) => f.debug_tuple("Event").field(event).finish(),
        }
    }
}
