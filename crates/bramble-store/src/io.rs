//! What goes into the machine and what comes out of it, and the values it reports.

use alloc::vec::Vec;
use core::fmt;

use bramble_membership::NodeId;
use bramble_state::Change;

use crate::codec::{sha256, write_hex};
use crate::{ContentType, List, Listing};

/// The content address of an object: SHA-256 over its bytes, with no prefix, so that any tool
/// that computes SHA-256 can check an object. Displays as 64 lowercase hex digits.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectHash([u8; 32]);

impl ObjectHash {
    /// The hash of `bytes`.
    pub fn of(bytes: &[u8]) -> Self {
        Self(sha256(&[bytes]))
    }

    /// Wraps 32 bytes.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The 32 bytes.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for ObjectHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_hex(f, &self.0)
    }
}

impl fmt::Debug for ObjectHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ObjectHash(")?;
        write_hex(f, self.0.get(..4).unwrap_or_default())?;
        f.write_str("…)")
    }
}

/// What the node believes about a member's reachability, as gossip reports it. Health decides
/// only when to cover for a holder and when to stand in for it; it never moves the chosen boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Health {
    /// Heard from recently.
    Up,
    /// Not heard from for a while.
    Suspect,
    /// Not heard from for long, by gossip's own observation (decision 0065), or never since this
    /// node learned of it, or it said it is leaving (decision 0063): the member is missing at once.
    Down,
}

/// One entry of the shared map that may be part of the index, as the host hands it over.
#[derive(Clone, PartialEq, Eq)]
pub struct IndexRecord {
    /// The map key. Keys that do not start with [`INDEX_PREFIX`](crate::INDEX_PREFIX) are
    /// ignored, so the host may pass every changed key.
    pub key: Vec<u8>,
    /// The value, or `None` for a tombstone (the object was deleted).
    pub value: Option<Vec<u8>>,
    /// The node that wrote this version of the entry: the node that stored the object.
    pub writer: NodeId,
}

impl fmt::Debug for IndexRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IndexRecord")
            .field("key_len", &self.key.len())
            .field("value_len", &self.value.as_ref().map(Vec::len))
            .field("writer", &self.writer)
            .finish()
    }
}

/// One thing that happened, handed to [`Store::handle`](crate::Store::handle).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Input {
    /// Nothing happened but time passed. Call with this at
    /// [`Store::next_deadline`](crate::Store::next_deadline).
    Tick,
    /// The members of the mesh now, as this node's grant set resolves them. Replaces the set
    /// given before. A node takes part only while it is among them.
    Members(Vec<NodeId>),
    /// The members in reserve: those whose node facts state a label, low power or ephemeral (a
    /// phone, a browser tab; decision 0031). Placement takes them after the members of their
    /// site that are not (the crate docs say how). Replaces the set given before.
    Reserve(Vec<NodeId>),
    /// The site each member states in its node facts (a site label, as bytes), for members
    /// that state one. Placement spreads an object's copies over the sites (the crate docs
    /// say how); a member not listed is at the site of no label. Replaces the sites given
    /// before.
    Sites(Vec<(NodeId, Vec<u8>)>),
    /// A member's health changed. A member starts `down` when this node learns of it.
    Health {
        /// The member.
        node: NodeId,
        /// Its health now.
        health: Health,
    },
    /// A link to `peer` came up. A second `PeerUp` for the same peer starts the link afresh.
    PeerUp(NodeId),
    /// The link to `peer` went down.
    PeerDown(NodeId),
    /// `peer` sent `bytes` on the link's store channel.
    Message {
        /// The authenticated sender.
        peer: NodeId,
        /// The message, exactly as received.
        bytes: Vec<u8>,
    },
    /// Entries of the shared map changed (or, after boot, every entry under the index prefix).
    Index(Vec<IndexRecord>),
    /// The answer to [`Output::Index`]: whether the shared map took the write, durably.
    Indexed {
        /// The request the write belongs to.
        request: u64,
        /// Whether the map took it.
        written: bool,
    },
    /// The answer to [`Output::Read`]: the bytes read, or `None` if the object is not on disk.
    Loaded {
        /// The read it answers.
        read: u64,
        /// The bytes.
        bytes: Option<Vec<u8>>,
    },
    /// The owner stores `bytes` under `key`, with its content type. Gets exactly one
    /// [`Reply`].
    Put {
        /// The caller's id for this request; the reply carries it.
        request: u64,
        /// The object key: 1 to [`MAX_KEY`](crate::MAX_KEY) bytes.
        key: Vec<u8>,
        /// The object.
        bytes: Vec<u8>,
        /// Its content type: part of the index entry, so part of what last-writer-wins
        /// settles. The same bytes put again with another type is a new version of the key,
        /// and moves no bytes.
        content_type: ContentType,
    },
    /// The owner reads the object under `key`. Gets exactly one [`Reply`].
    Get {
        /// The caller's id for this request.
        request: u64,
        /// The object key.
        key: Vec<u8>,
    },
    /// The owner deletes the object under `key`. Gets exactly one [`Reply`].
    Delete {
        /// The caller's id for this request.
        request: u64,
        /// The object key.
        key: Vec<u8>,
    },
    /// The owner asks what the index names under `key`, without the bytes: answered at once
    /// with [`Reply::Named`] or [`Reply::NotFound`]. Nothing is read or fetched, so the answer
    /// says nothing of whether the bytes can be had now.
    Stat {
        /// The caller's id for this request.
        request: u64,
        /// The object key.
        key: Vec<u8>,
    },
    /// The owner lists one page of the current objects whose keys start with a prefix:
    /// answered at once with [`Reply::Listed`], from this node's index, or with
    /// [`Reply::Refused`] and [`Error::List`] if the request is out of range. See
    /// [`Store::list`](crate::Store::list).
    List {
        /// The caller's id for this request.
        request: u64,
        /// What to list.
        list: List,
    },
}

/// What the index names under one object key: the object that is current, and what its put
/// said about it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Named {
    /// The object's hash.
    pub hash: ObjectHash,
    /// Its size in bytes.
    pub size: u32,
    /// Its content type.
    pub content_type: ContentType,
}

/// The answer to a put, a get or a delete.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reply {
    /// The first acknowledgement of a put: the bytes are durable on this box and the index
    /// names them. Not yet safe: losing this box now loses the object. [`Event::Safe`] follows.
    Stored(ObjectHash),
    /// The object, checked against its hash.
    Found {
        /// The hash the index named when the get was asked, which the bytes match.
        hash: ObjectHash,
        /// The content type that entry named.
        content_type: ContentType,
        /// The bytes.
        bytes: Vec<u8>,
    },
    /// The answer to [`Input::Stat`]: what the index names under the key.
    Named(Named),
    /// The answer to [`Input::List`]: one page.
    Listed(Listing),
    /// The delete is in the index.
    Deleted,
    /// The index holds no object under this key.
    NotFound,
    /// The index names an object, but no reachable box could give its bytes.
    Unavailable(ObjectHash),
    /// Nothing was done.
    Refused(Error),
}

impl fmt::Debug for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stored(h) => f.debug_tuple("Stored").field(h).finish(),
            Self::Found {
                hash,
                content_type,
                bytes,
            } => f
                .debug_struct("Found")
                .field("hash", hash)
                .field("content_type", content_type)
                .field("len", &bytes.len())
                .finish(),
            Self::Named(named) => f.debug_tuple("Named").field(named).finish(),
            Self::Listed(listing) => f.debug_tuple("Listed").field(listing).finish(),
            Self::Deleted => f.write_str("Deleted"),
            Self::NotFound => f.write_str("NotFound"),
            Self::Unavailable(h) => f.debug_tuple("Unavailable").field(h).finish(),
            Self::Refused(e) => f.debug_tuple("Refused").field(e).finish(),
        }
    }
}

/// Something for people, tests and consumers to see.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// The second acknowledgement of a put made here: the wanted number of boxes, this one
    /// counted, have confirmed a durable copy. The object now survives the loss of any one box
    /// (of any `copies − 1`).
    Safe {
        /// The object key the put stored.
        key: Vec<u8>,
        /// The object.
        hash: ObjectHash,
    },
    /// This box took a copy it holds for placement.
    Replicated(ObjectHash),
    /// This box let a copy go: another box holds it for placement, or nothing refers to it any
    /// more and the grace period has passed.
    Dropped(ObjectHash),
    /// This box should hold the object, and no linked member has it now: it is
    /// under-replicated, and may be lost. Tried again when links or members change.
    Unavailable(ObjectHash),
}

/// Something for the caller to carry out, in the order given.
///
/// One call's outputs come in this order: `Keep` and `Drop`, then `Read`s, then `Index`
/// writes, then `Reply`s, then `Send`s, then `Event`s. A `Keep` must be durable before the
/// outputs after it are carried out: a confirmation sent to a peer then always describes a
/// copy that survives a crash here.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Output {
    /// Write the object `bytes` under `hash` to the object disk, durably.
    Keep {
        /// The object's hash.
        hash: ObjectHash,
        /// Its bytes.
        bytes: Vec<u8>,
    },
    /// Remove the object `hash` from the object disk.
    Drop(ObjectHash),
    /// Read `len` bytes of object `hash` from `offset`, and answer with [`Input::Loaded`].
    Read {
        /// The read's id, for the answer.
        read: u64,
        /// The object.
        hash: ObjectHash,
        /// Where to start.
        offset: u32,
        /// How many bytes (fewer if the object ends first).
        len: u32,
    },
    /// Write this change to the shared map, then answer with [`Input::Indexed`].
    Index {
        /// The request it belongs to.
        request: u64,
        /// The change, for `bramble_state::Input::Write`.
        change: Change,
    },
    /// The reply to the request with this id.
    Reply {
        /// The request.
        request: u64,
        /// The reply.
        reply: Reply,
    },
    /// Send `bytes` to `peer` on the link's store channel. Dropped if there is no link.
    Send {
        /// The receiver.
        peer: NodeId,
        /// The message.
        bytes: Vec<u8>,
    },
    /// An event.
    Event(Event),
}

impl fmt::Debug for Output {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Keep { hash, bytes } => f
                .debug_struct("Keep")
                .field("hash", hash)
                .field("len", &bytes.len())
                .finish(),
            Self::Drop(h) => f.debug_tuple("Drop").field(h).finish(),
            Self::Read {
                read,
                hash,
                offset,
                len,
            } => f
                .debug_struct("Read")
                .field("read", read)
                .field("hash", hash)
                .field("offset", offset)
                .field("len", len)
                .finish(),
            Self::Index { request, change } => f
                .debug_struct("Index")
                .field("request", request)
                .field("change", change)
                .finish(),
            Self::Reply { request, reply } => f
                .debug_struct("Reply")
                .field("request", request)
                .field("reply", reply)
                .finish(),
            Self::Send { peer, bytes } => f
                .debug_struct("Send")
                .field("peer", peer)
                .field("len", &bytes.len())
                .finish(),
            Self::Event(e) => f.debug_tuple("Event").field(e).finish(),
        }
    }
}

/// Why the machine could not boot, or why it refused a request.
///
/// Messages from peers never produce an error: one that does not decode is dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The configuration is out of range.
    Config,
    /// An object key is empty or longer than [`MAX_KEY`](crate::MAX_KEY).
    Key,
    /// The object is larger than [`Config::max_object`].
    TooLarge,
    /// Too many reads are waiting already.
    Busy,
    /// The shared map refused the index write (it is full).
    Index,
    /// Not a content type in the shape [`ContentType`] allows.
    ContentType,
    /// A listing's prefix, delimiter, start or page size is out of range ([`List`]).
    List,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Config => "the configuration is out of range",
            Self::Key => "not a valid object key",
            Self::TooLarge => "the object is too large",
            Self::Busy => "too many reads are waiting",
            Self::Index => "the shared map refused the index write",
            Self::ContentType => "not a content type",
            Self::List => "a listing's prefix, delimiter, start or page size is out of range",
        })
    }
}

impl core::error::Error for Error {}

/// The largest object size a configuration may allow: 16 MiB.
pub const MAX_OBJECT: u32 = 16 << 20;

/// The machine's settings. Times are in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// How many boxes should hold each object: 1 to 16.
    pub copies: u8,
    /// The largest object, in bytes: 1 to [`MAX_OBJECT`].
    pub max_object: u32,
    /// How long bytes that no index entry refers to are kept before they are dropped.
    pub grace: u64,
    /// How long a holder must have been `down` before the next box in placement order stands
    /// in for it.
    pub stand_in: u64,
    /// How long a member this node has learned of, or has known since it booted, may go unheard
    /// of before it is passed over as if reported `down` (decision 0063): gossip's `down`
    /// interval, so that a member heard of as soon as links come up is never passed over.
    pub unheard: u64,
    /// How long a fetch may go unanswered before its source is given up.
    pub patience: u64,
}

impl Default for Config {
    /// Two copies, objects up to 1 MiB, a grace period of 30 s, stand-ins after 30 s down, a
    /// member unheard of passed over after 15 s, a patience of 5 s.
    fn default() -> Self {
        Self {
            copies: 2,
            max_object: 1 << 20,
            grace: 30_000,
            stand_in: 30_000,
            unheard: 15_000,
            patience: 5_000,
        }
    }
}

impl Config {
    pub(crate) fn check(&self) -> Result<(), Error> {
        let ok = (1..=16).contains(&self.copies)
            && (1..=MAX_OBJECT).contains(&self.max_object)
            && self.grace > 0
            && self.stand_in > 0
            && self.unheard > 0
            && self.patience > 0;
        if ok { Ok(()) } else { Err(Error::Config) }
    }
}
