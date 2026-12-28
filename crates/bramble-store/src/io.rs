//! What goes into the machine and what comes out of it, and the values it reports.

use alloc::vec::Vec;
use core::fmt;

use bramble_keys::NodeId;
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
    /// The members of the mesh now, as this node's access core counts them. Replaces the set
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
    /// The answer to [`Output::Keep`]: the file is durable on the object disk. Every keep is
    /// answered, by this or [`Input::KeepFailed`], before anything that depends on it follows
    /// (a confirmation to a peer, an index write naming the object).
    Kept(ObjectHash),
    /// The answer to [`Output::Keep`]: the disk did not take the file (it is full, or failed).
    /// The node runs on: a put this box was taking is refused ([`Error::Full`]), and a copy this
    /// box was taking is refused for room (decision 0072): the members it is linked to pass it
    /// over for that object, and the next one takes the copy.
    KeepFailed(ObjectHash),
    /// The owner starts a put of `size` bytes under `key`, which [`Input::PutBytes`] carries,
    /// in order, and whose SHA-256 the owner states (`hash`; S3's `x-amz-content-sha256`). Gets
    /// exactly one [`Reply`], after its last byte: [`Reply::Stored`], or [`Reply::Refused`] with
    /// [`Error::Mismatch`] if the bytes are not the stated hash, [`Error::Length`] if more bytes
    /// come than stated, [`Error::Full`] if this box's disk cannot take them; or at once with
    /// [`Error::Key`], or [`Error::Busy`] if [`MAX_PUTS`](crate::MAX_PUTS) puts are being taken.
    PutStart {
        /// The caller's id for this put; its bytes and its reply carry it.
        request: u64,
        /// The object key: 1 to [`MAX_KEY`](crate::MAX_KEY) bytes.
        key: Vec<u8>,
        /// The object's size in bytes.
        size: u64,
        /// Its content type, as for [`Input::Put`].
        content_type: ContentType,
        /// The SHA-256 the owner states for the bytes.
        hash: ObjectHash,
    },
    /// The next bytes of a put started with [`Input::PutStart`], of any length. Bytes of a put
    /// not started, or already answered, are ignored.
    PutBytes {
        /// The put.
        request: u64,
        /// Its next bytes.
        bytes: Vec<u8>,
    },
    /// The put will get no more bytes (its client went): what it kept is let go. No reply.
    PutAbort {
        /// The put.
        request: u64,
    },
    /// The consumer of a get answered [`Reply::Head`] has taken the last [`Output::Part`] and
    /// wants the next.
    GetMore {
        /// The get.
        request: u64,
    },
    /// The consumer of a get answered [`Reply::Head`] wants no more: the get ends, no reply.
    GetAbort {
        /// The get.
        request: u64,
    },
    /// The owner stores `bytes` under `key`, with its content type. Gets exactly one
    /// [`Reply`]. Of any size; one larger than a [`CHUNK`](crate::CHUNK) is taken as a
    /// [`Input::PutStart`] with all its bytes would be.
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
    /// The owner reads the object under `key`. Gets exactly one [`Reply`]: for an object of one
    /// chunk, [`Reply::Found`]; for a larger one, [`Reply::Head`] with its first
    /// [`Output::Part`], then a part after each [`Input::GetMore`], and [`Reply::End`] after the
    /// last ([`Reply::Cut`] if a part cannot be had). Either may be [`Reply::NotFound`],
    /// [`Reply::Unavailable`] or [`Reply::Refused`] instead.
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
    pub size: u64,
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
    /// The first answer to a get of an object of more than one chunk: what the index names,
    /// followed by the first [`Output::Part`]. Said only once the first chunk is in hand.
    Head(Named),
    /// The get's last part has gone: the parts, in order, are the object, checked against its
    /// hash. The last part is handed out only once the whole matches.
    End,
    /// The get ends short: a part could not be had, or the whole did not match its hash. The
    /// parts handed out are not the object.
    Cut,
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
            Self::Head(named) => f.debug_tuple("Head").field(named).finish(),
            Self::End => f.write_str("End"),
            Self::Cut => f.write_str("Cut"),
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
    /// This box's disk did not take a copy of the object it should hold (decision 0072): it
    /// refuses it for room, tells the members it is linked to, and they pass it over for this
    /// object. Withdrawn when this box frees as many bytes as it was short by.
    Refused(ObjectHash),
    /// A put made here cannot become safe while things stand as they do: fewer than `copies`
    /// members could hold the object, and every one of them does. A member that is `down`, or
    /// not linked, could. Said once per put. [`Event::Safe`] may still follow, when room is
    /// freed or a member joins, but once for the object: of its puts that were said to be short
    /// only the last is remembered, so that a box alone keeps nothing that grows with its puts.
    Short {
        /// The object key the put stored.
        key: Vec<u8>,
        /// The object.
        hash: ObjectHash,
        /// What there is too little of.
        of: Shortage,
    },
}

/// Why a put cannot reach its copies ([`Event::Short`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Shortage {
    /// Members refuse the object for room (decision 0072, section 11).
    Room,
    /// The mesh has fewer than `copies` members (decision 0072, the addendum of 2026-12-26).
    Members,
}

/// Something for the caller to carry out, in the order given.
///
/// One call's outputs come in this order: `Keep` and `Drop`, then `Read`s, then `Index`
/// writes, then `Reply`s and `Part`s, then `Send`s, then `Event`s. Every `Keep` is answered,
/// [`Input::Kept`] or [`Input::KeepFailed`], once it is durable or has failed; nothing that
/// depends on it (a confirmation to a peer, an index write) comes before that answer.
///
/// The disk holds **files** under their hashes, each at most one [`CHUNK`](crate::CHUNK): an
/// object of one chunk is its own file; a larger one is its chunks and chunk lists (decision
/// 0072).
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Output {
    /// Write the file `bytes` under `hash` to the object disk, durably, and answer with
    /// [`Input::Kept`] or [`Input::KeepFailed`].
    Keep {
        /// The file's hash.
        hash: ObjectHash,
        /// Its bytes.
        bytes: Vec<u8>,
    },
    /// Remove the file `hash` from the object disk.
    Drop(ObjectHash),
    /// Read `len` bytes of file `hash` from `offset`, and answer with [`Input::Loaded`].
    Read {
        /// The read's id, for the answer.
        read: u64,
        /// The file.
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
    /// The next bytes of a get answered [`Reply::Head`]: at most one chunk, in order.
    Part {
        /// The get.
        request: u64,
        /// The bytes.
        bytes: Vec<u8>,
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
            Self::Part { request, bytes } => f
                .debug_struct("Part")
                .field("request", request)
                .field("len", &bytes.len())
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
    /// A put carried more bytes than it stated.
    Length,
    /// A put's bytes are not the SHA-256 it stated.
    Mismatch,
    /// This box's disk did not take the put's bytes (it is full, or failed).
    Full,
    /// Too many gets or puts are waiting already.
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
            Self::Length => "more bytes than the put stated",
            Self::Mismatch => "the bytes are not the hash the put stated",
            Self::Full => "the disk did not take the bytes",
            Self::Busy => "too many gets or puts are waiting",
            Self::Index => "the shared map refused the index write",
            Self::ContentType => "not a content type",
            Self::List => "a listing's prefix, delimiter, start or page size is out of range",
        })
    }
}

impl core::error::Error for Error {}

/// The machine's settings. Times are in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// How many boxes should hold each object: 1 to 16.
    pub copies: u8,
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
    /// Two copies, a grace period of 30 s, stand-ins after 30 s down, a
    /// member unheard of passed over after 15 s, a patience of 5 s.
    fn default() -> Self {
        Self {
            copies: 2,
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
            && self.grace > 0
            && self.stand_in > 0
            && self.unheard > 0
            && self.patience > 0;
        if ok { Ok(()) } else { Err(Error::Config) }
    }
}
