//! What goes into the machine and what comes out of it, and the values it reports.

use alloc::vec::Vec;
use core::fmt;

use bramble_membership::NodeId;

use crate::codec::write_hex;
use crate::{Change, Version};

/// One thing that happened, handed to [`Replica::handle`](crate::Replica::handle).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Input {
    /// Nothing happened but time passed. Call with this at
    /// [`Replica::next_deadline`](crate::Replica::next_deadline).
    Tick,
    /// The members of the mesh now, as this node's grant set resolves them. Replaces the set
    /// given before. A node takes part only while it is among them; until the first call,
    /// and while it is not, it treats every peer as a stranger.
    Members(Vec<NodeId>),
    /// A link to `peer` came up. The transport has authenticated `peer`; a second `PeerUp`
    /// for the same peer means the link was replaced, and starts it afresh.
    PeerUp(NodeId),
    /// The link to `peer` went down.
    PeerDown(NodeId),
    /// `peer` sent `bytes` on the link's state channel. Messages on one link arrive in the
    /// order sent.
    Message {
        /// The authenticated sender.
        peer: NodeId,
        /// The message, exactly as received.
        bytes: Vec<u8>,
    },
    /// A local write: these changes, in order, all or none. Gets exactly one [`Reply`].
    Write {
        /// The changes.
        changes: Vec<Change>,
        /// The writer's wall clock as it makes the write (see [`Wall`]).
        wall: Wall,
    },
}

/// The answer to a [`Input::Write`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reply {
    /// Every change was applied and stored, and is being sent to member peers: the version
    /// of each, in order.
    Written(Vec<Version>),
    /// Nothing was changed.
    Refused(Error),
}

/// Something for people, tests and consumers to see.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// The entry under this key changed: a local write or one from a peer won.
    /// [`Replica::get`](crate::Replica::get) has the entry now.
    Changed(Vec<u8>),
}

impl fmt::Debug for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Changed(key) => {
                f.write_str("Changed(")?;
                write_hex(f, key)?;
                f.write_str(")")
            }
        }
    }
}

/// Something for the caller to carry out, in the order given.
///
/// One call's outputs come in this order: `Store` and `Forget` (the entries to write), then
/// the `Reply` to a write, then `Send`s in the order they were made, then `Event`s. The
/// writes should be durable before the sends after them go out: that is what makes a write
/// that reached a peer survive a crash here.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Output {
    /// Store `bytes` under `key` in the node's keyed store, replacing what is there, and pass
    /// the pair to [`Replica::boot`](crate::Replica::boot) next time.
    Store {
        /// The record's key: the entry's key.
        key: Vec<u8>,
        /// The stored entry.
        bytes: Vec<u8>,
    },
    /// Remove the record under this key from the keyed store.
    Forget(Vec<u8>),
    /// Send `bytes` to `peer` on the link's state channel. Dropped if there is no link.
    Send {
        /// The receiver.
        peer: NodeId,
        /// The message.
        bytes: Vec<u8>,
    },
    /// An event.
    Event(Event),
    /// The reply to this call's write.
    Reply(Reply),
}

impl fmt::Debug for Output {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store { key, bytes } => f
                .debug_struct("Store")
                .field("key_len", &key.len())
                .field("len", &bytes.len())
                .finish(),
            Self::Forget(key) => f
                .debug_struct("Forget")
                .field("key_len", &key.len())
                .finish(),
            Self::Send { peer, bytes } => f
                .debug_struct("Send")
                .field("peer", peer)
                .field("len", &bytes.len())
                .finish(),
            Self::Event(event) => f.debug_tuple("Event").field(event).finish(),
            Self::Reply(reply) => f.debug_tuple("Reply").field(reply).finish(),
        }
    }
}

/// Why the machine could not boot, or why it refused a write.
///
/// Messages from peers never produce an error: a message that does not decode, or that the
/// node may not act on, is dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The configuration has a zero interval.
    Config,
    /// A key is empty, longer than [`MAX_KEY`](crate::MAX_KEY), starts with a reserved byte
    /// (`0x01` to `0x1f`), or is an owned key (`0x00`) without a whole owner id.
    Key,
    /// A key is another node's owned key.
    NotOwner,
    /// A value is longer than [`MAX_VALUE`](crate::MAX_VALUE).
    Value,
    /// The map holds [`MAX_ENTRIES`](crate::MAX_ENTRIES) keys and the write adds more.
    Full,
    /// The counter would pass `u64::MAX`.
    Exhausted,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Config => "intervals must be greater than zero",
            Self::Key => "not a valid key",
            Self::NotOwner => "another node's owned key",
            Self::Value => "value too long",
            Self::Full => "the map is full",
            Self::Exhausted => "the counter is exhausted",
        })
    }
}

impl core::error::Error for Error {}

/// A digest of a whole map: the XOR of the entry hashes of every entry it holds. Two maps
/// with equal digests hold the same entries. Displays as 64 lowercase hex digits.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MapDigest([u8; 32]);

impl MapDigest {
    /// Wraps 32 bytes.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The 32 bytes.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for MapDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_hex(f, &self.0)
    }
}

impl fmt::Debug for MapDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MapDigest(")?;
        write_hex(f, &self.0)?;
        f.write_str(")")
    }
}

/// A point in time: a count of milliseconds the caller passes in.
///
/// Monotonic and with no relation to wall time: the caller may start it anywhere, and the
/// machine only compares and adds. A value earlier than one already seen counts as the latest
/// seen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time(u64);

impl Time {
    /// The time `millis` milliseconds after the caller's origin.
    pub const fn from_millis(millis: u64) -> Self {
        Self(millis)
    }

    /// Milliseconds since the caller's origin.
    pub const fn as_millis(self) -> u64 {
        self.0
    }

    pub(crate) const fn plus(self, millis: u64) -> Self {
        Self(self.0.saturating_add(millis))
    }
}

/// A reading of the writer's wall clock: milliseconds since the Unix epoch (1970-01-01 UTC), as
/// the caller's clock says when it hands over a write. The machine reads no clock of its own.
///
/// A local write's first version takes the least counter that is greater than every counter
/// the node has seen and at least the reading times 2^16: a hybrid logical clock, whose top 48
/// bits count milliseconds and whose low 16 count writes within one. The crate docs say what
/// this assumes of clocks. A reading of [`Wall::MAX`] or more counts as none: the write is
/// ordered by the logical clock alone, as with [`Wall::NONE`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Wall(u64);

impl Wall {
    /// No reading, for a caller with no wall clock: the write is ordered by the logical clock
    /// alone.
    pub const NONE: Self = Self(0);
    /// The first reading that counts as none: 2^47 ms, in the year 6429. Below it a reading
    /// times 2^16 is below 2^63, so readings alone can never use up the counter.
    pub const MAX: Self = Self(1 << 47);

    /// The reading `millis` milliseconds after the Unix epoch.
    pub const fn from_unix_millis(millis: u64) -> Self {
        Self(millis)
    }

    /// Milliseconds after the Unix epoch.
    pub const fn as_unix_millis(self) -> u64 {
        self.0
    }

    /// The least counter a write at this reading takes: the reading times 2^16, or zero for a
    /// reading that counts as none.
    pub(crate) const fn floor(self) -> u64 {
        if self.0 < Self::MAX.0 {
            self.0 << crate::entry::LOGICAL_BITS
        } else {
            0
        }
    }
}

/// The machine's two intervals, in milliseconds. Both must be greater than zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// A node tells its member peers its map digest when the map changes, at most once per
    /// this interval.
    pub announce: u64,
    /// An ask unanswered for this long is given up.
    pub patience: u64,
}

impl Default for Config {
    /// One second, five seconds.
    fn default() -> Self {
        Self {
            announce: 1_000,
            patience: 5_000,
        }
    }
}

impl Config {
    pub(crate) fn check(&self) -> Result<(), Error> {
        if self.announce > 0 && self.patience > 0 {
            Ok(())
        } else {
            Err(Error::Config)
        }
    }
}
