//! The one error type of the crate.

use core::fmt;

/// Why the machine could not boot, or why it refused a command.
///
/// Messages from peers never produce an error: a message that does not decode, or that the
/// node may not act on, is dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The configuration does not satisfy `0 < heartbeat < suspect < down`.
    Config,
    /// The stored state does not decode. A caller that cannot recover it may boot with none,
    /// which makes a new unclaimed node with a new key.
    Stored,
    /// The node is already a member of a mesh, so it cannot claim or join.
    Claimed,
    /// The node is not a member of any mesh, so it cannot invite.
    Unclaimed,
    /// The grant set refused the operation.
    Membership(bramble_membership::Error),
    /// The grants given to `enter` do not count this node a member.
    NotAdmitted,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config => f.write_str("intervals must satisfy 0 < heartbeat < suspect < down"),
            Self::Stored => f.write_str("stored state does not decode"),
            Self::Claimed => f.write_str("already a member of a mesh"),
            Self::Unclaimed => f.write_str("not a member of any mesh"),
            Self::Membership(e) => write!(f, "membership: {e}"),
            Self::NotAdmitted => f.write_str("the grants do not admit this node"),
        }
    }
}

impl core::error::Error for Error {}
