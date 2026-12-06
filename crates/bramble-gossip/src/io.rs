//! What goes into the machine and what comes out of it.

use alloc::vec::Vec;
use core::fmt;

use bramble_membership::{Conflict, Digest, GrantSet, Invite, MeshId, NodeId};

use crate::Error;

/// One thing that happened, handed to [`Node::handle`](crate::Node::handle).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Input {
    /// Nothing happened but time passed. Call with this at
    /// [`Node::next_deadline`](crate::Node::next_deadline).
    Tick,
    /// A link to `peer` came up. The transport has authenticated `peer`; a second `PeerUp` for
    /// the same peer means the link was replaced, and starts it afresh.
    PeerUp(NodeId),
    /// The link to `peer` went down.
    PeerDown(NodeId),
    /// `peer` sent `bytes` on its link. Messages on one link arrive in the order sent.
    Message {
        /// The authenticated sender.
        peer: NodeId,
        /// The message, exactly as received.
        bytes: Vec<u8>,
    },
    /// A command from the owner.
    Command(Command),
}

/// A command from the owner. Each gets exactly one [`Reply`].
///
/// The random bytes a command needs are passed in: this crate draws no randomness.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Command {
    /// Make this unclaimed node the first member of a new mesh. A pending join is dropped.
    Claim {
        /// Random bytes that make the mesh id unique.
        nonce: [u8; 32],
    },
    /// Issue an invite to this node's mesh.
    Invite {
        /// A random token id.
        token: [u8; 16],
    },
    /// Join the mesh of `invite`: keep the invite, and present it to the first peer that
    /// proves to be a member. Replaces any pending invite.
    Join {
        /// The invite, as received out of band.
        invite: Invite,
    },
    /// Become a member holding `grants`, in which this node already is one: an **admission**
    /// (decision 0059), a rooted seed and an owner add naming this node, made by the owner's
    /// device with no member asked. On a member of the same mesh the grants are merged.
    Enter {
        /// The grants, as received out of band.
        grants: GrantSet,
    },
    /// Tell every linked member that this node is leaving (decision 0063): a word signed by its
    /// key, which each member that hears it passes on once, so that the members pass this node
    /// over at once instead of after the `down` interval. Sent when the node is about to stop:
    /// on shutdown, or when a page is hidden. It changes no membership. The node is then silent
    /// for the `down` interval (no heartbeat; words of others passed on, not reported), and
    /// beats after that with its next incarnation: a node that keeps running is `up` again then,
    /// and one that boots again at once.
    Leave,
}

/// The answer to a [`Command`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reply {
    /// The node founded this mesh.
    Claimed(MeshId),
    /// The invite, to hand to the new node out of band.
    Invite(Invite),
    /// The invite is stored; the node will present it when it reaches a member of this mesh.
    Joining(MeshId),
    /// The node is a member of this mesh, holding the grants it was given.
    Entered(MeshId),
    /// The word that the node is leaving went to every linked member.
    Leaving,
    /// The command was refused, and nothing changed.
    Refused(Error),
}

/// What a node believes about a member's reachability. It never changes membership.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Health {
    /// Its heartbeat counter rose within the suspect interval.
    Up,
    /// Its counter has not risen for the suspect interval.
    Suspect,
    /// Its counter has not risen for the down interval, or has not been seen since this node
    /// booted or learned of it.
    Down,
}

/// Why a member refused an invite. The joiner keeps the invite and tries other members.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Refusal {
    /// The member has seen the token admit another node.
    TokenUsed,
    /// The member does not know the invite's issuer as a member yet. Worth asking again once
    /// it has learned more grants.
    InviterUnknown,
    /// The invite is for another mesh.
    WrongMesh,
    /// The peer is not a member of a mesh.
    NotMember,
    /// Any other reason, such as a full grant set.
    Other,
}

/// Something for people and tests to see.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// This node's view gained a member (itself included, when it claims, joins or boots).
    MemberAdded(NodeId),
    /// A member's health changed, or it was heard of for the first time (and may be `down`
    /// still). Every member starts `down` until it is heard from.
    Health {
        /// The member.
        node: NodeId,
        /// Its health now.
        health: Health,
    },
    /// This node's grant set has a new digest.
    DigestChanged(Digest),
    /// This node's incarnation is at the maximum and it was to move past it (decision 0065): it
    /// stays where it is. Only a node booted over and over from older copies of its state can
    /// come here; a node whose stored incarnation is the maximum refuses to boot.
    IncarnationSpent,
    /// A token was found used for more than one node, or for more nodes than before.
    TokenConflict(Conflict),
    /// This node became a member of the mesh through a join.
    Joined(MeshId),
    /// A member refused this node's invite.
    JoinRefused {
        /// The member that refused.
        peer: NodeId,
        /// Its reason.
        reason: Refusal,
    },
}

/// Something for the caller to carry out, in the order given.
///
/// One call's outputs come in this order: at most one `Persist` (the state as it stands after
/// the call), then the `Reply` to a command, then `Send` and `Close` in the order they were
/// made, then `Event`s in the order they happened. A `Persist` should be durable before the
/// sends after it go out: a node that restarts from older state may otherwise reuse a
/// heartbeat incarnation (which it recovers from, see the crate docs).
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Output {
    /// Send `bytes` to `peer` on its link. Dropped if there is no link.
    Send {
        /// The receiver.
        peer: NodeId,
        /// The message.
        bytes: Vec<u8>,
    },
    /// Close the link to `peer`.
    Close(NodeId),
    /// Store these bytes, replacing what was stored, and pass them to
    /// [`Node::boot`](crate::Node::boot) next time. They hold the secret key.
    Persist(Vec<u8>),
    /// An event.
    Event(Event),
    /// The reply to this call's command.
    Reply(Reply),
}

impl fmt::Debug for Output {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Send { peer, bytes } => f
                .debug_struct("Send")
                .field("peer", peer)
                .field("len", &bytes.len())
                .finish(),
            Self::Close(peer) => f.debug_tuple("Close").field(peer).finish(),
            // The stored state holds the secret key; show its size only.
            Self::Persist(bytes) => f
                .debug_struct("Persist")
                .field("len", &bytes.len())
                .finish(),
            Self::Event(event) => f.debug_tuple("Event").field(event).finish(),
            Self::Reply(reply) => f.debug_tuple("Reply").field(reply).finish(),
        }
    }
}
