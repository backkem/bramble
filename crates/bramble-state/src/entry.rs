//! Keys, versions and entries: what the map holds, and how one entry is written as bytes.

use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

use bramble_membership::NodeId;

use crate::Error;
use crate::codec::{ENTRY_HASH, KEY_HASH, Malformed, Reader, hash, put_u16};

/// The longest key, in bytes.
pub const MAX_KEY: usize = 256;
/// The longest value, in bytes.
pub const MAX_VALUE: usize = 16_384;

/// The first byte of an owned key; it is followed by the owner's node id.
const OWNED: u8 = 0x00;
/// First bytes kept for later key layouts. A key that starts with one is refused.
const RESERVED: core::ops::RangeInclusive<u8> = 0x01..=0x1f;
/// The bytes before an owned key's name: the marker and the owner's id.
const OWNED_HEAD: usize = 33;

/// The low bits of a counter that count writes within one millisecond of a wall reading.
pub(crate) const LOGICAL_BITS: u32 = 16;

/// The only stored-entry version this crate reads and writes.
pub(crate) const STORED_VERSION: u8 = 1;

/// Makes the key `name` under `owner`'s own prefix: `0x00`, the owner's 32-byte node id, then
/// `name`. Only `owner` can write such a key, and every node rejects any other writer's
/// version of it.
///
/// Fails with [`Error::Key`] if the key would be longer than [`MAX_KEY`].
pub fn owned_key(owner: &NodeId, name: &[u8]) -> Result<Vec<u8>, Error> {
    if name.len() > MAX_KEY - OWNED_HEAD {
        return Err(Error::Key);
    }
    let mut key = Vec::with_capacity(MAX_KEY);
    key.push(OWNED);
    key.extend_from_slice(owner.as_bytes());
    key.extend_from_slice(name);
    Ok(key)
}

/// What a key's bytes say about who may write it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layout {
    /// Any member may write it.
    Shared,
    /// Only the node with these id bytes may write it.
    Owned([u8; 32]),
}

/// Reads the layout of `key`: empty, too long, reserved, or an owned key without a whole owner
/// id is no key at all.
pub(crate) fn layout(key: &[u8]) -> Result<Layout, Error> {
    let Some(&first) = key.first() else {
        return Err(Error::Key);
    };
    if key.len() > MAX_KEY || RESERVED.contains(&first) {
        return Err(Error::Key);
    }
    if first != OWNED {
        return Ok(Layout::Shared);
    }
    key.get(1..OWNED_HEAD)
        .and_then(|id| <[u8; 32]>::try_from(id).ok())
        .map(Layout::Owned)
        .ok_or(Error::Key)
}

/// The key hash: SHA-256 over the key-hash prefix and the key. It places the key in the tree
/// that repair walks, and names the key in summaries.
pub(crate) fn key_hash(key: &[u8]) -> [u8; 32] {
    hash(KEY_HASH, key)
}

/// A version: a counter and the node that wrote it. Ordered by counter, then by the writer's id
/// bytes; the greater version wins.
///
/// The counter is a hybrid logical clock: its writer took the least counter greater than every
/// counter it had seen and at least its wall reading in milliseconds times 2^16 (see
/// [`Wall`](crate::Wall)). Readers compare counters and read nothing else into them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    counter: u64,
    writer: NodeId,
}

impl Version {
    pub(crate) const fn new(counter: u64, writer: NodeId) -> Self {
        Self { counter, writer }
    }

    /// The counter.
    pub const fn counter(&self) -> u64 {
        self.counter
    }

    /// The node that wrote this version.
    pub const fn writer(&self) -> NodeId {
        self.writer
    }

    /// Compares with a version given as raw parts, as a summary carries it.
    pub(crate) fn cmp_raw(&self, counter: u64, writer: &[u8; 32]) -> Ordering {
        (self.counter, self.writer.as_bytes()).cmp(&(counter, writer))
    }
}

impl fmt::Debug for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@", self.counter)?;
        crate::codec::write_hex(f, self.writer.as_bytes().get(..4).unwrap_or_default())
    }
}

/// One key of the map as a node holds it: a value or a tombstone, and the version that wrote it.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Entry {
    key: Vec<u8>,
    version: Version,
    value: Option<Vec<u8>>,
}

impl Entry {
    pub(crate) fn new(key: Vec<u8>, version: Version, value: Option<Vec<u8>>) -> Self {
        Self {
            key,
            version,
            value,
        }
    }

    /// The key.
    pub fn key(&self) -> &[u8] {
        &self.key
    }

    /// The version that wrote this entry.
    pub fn version(&self) -> Version {
        self.version
    }

    /// The value, or `None` for a tombstone (the key was deleted).
    pub fn value(&self) -> Option<&[u8]> {
        self.value.as_deref()
    }

    /// Whether this entry wins over `other` for the same key: the greater version, and for
    /// equal versions (which honest writers never make) the greater value, a tombstone being
    /// least. A total order, so merge is a maximum.
    pub(crate) fn beats(&self, other: &Self) -> bool {
        (self.version, &self.value) > (other.version, &other.value)
    }

    /// The entry's bytes, as messages carry it and inside its stored form.
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.encoded_len());
        encode_parts(
            &mut out,
            &self.key,
            self.version.counter,
            self.version.writer.as_bytes(),
            self.value.as_deref(),
        );
        out
    }

    pub(crate) fn encoded_len(&self) -> usize {
        encoded_len(self.key.len(), self.value.as_ref().map(Vec::len))
    }
}

impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry")
            .field("key_len", &self.key.len())
            .field("version", &self.version)
            .field("value_len", &self.value.as_ref().map(Vec::len))
            .finish()
    }
}

/// The length of an entry's encoding: key length and key, counter, writer, presence, and the
/// value with its length if present.
pub(crate) const fn encoded_len(key: usize, value: Option<usize>) -> usize {
    let head = key.saturating_add(2 + 8 + 32 + 1);
    match value {
        None => head,
        Some(v) => head.saturating_add(2).saturating_add(v),
    }
}

fn encode_parts(
    out: &mut Vec<u8>,
    key: &[u8],
    counter: u64,
    writer: &[u8; 32],
    value: Option<&[u8]>,
) {
    // Keys are at most `MAX_KEY` and values at most `MAX_VALUE` bytes: both fit a `u16`.
    put_u16(out, key.len());
    out.extend_from_slice(key);
    out.extend_from_slice(&counter.to_be_bytes());
    out.extend_from_slice(writer);
    match value {
        None => out.push(0),
        Some(value) => {
            out.push(1);
            put_u16(out, value.len());
            out.extend_from_slice(value);
        }
    }
}

/// The stored form of an entry: the stored-entry version, then the entry.
pub(crate) fn stored(encoded: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(encoded.len().saturating_add(1));
    out.push(STORED_VERSION);
    out.extend_from_slice(encoded);
    out
}

/// An entry as it arrived: well formed, its key valid, an owned key written by its owner; its
/// writer's bytes not yet checked as a node id (the machine does, against the ids it knows).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Raw {
    pub(crate) key: Vec<u8>,
    pub(crate) counter: u64,
    pub(crate) writer: [u8; 32],
    pub(crate) value: Option<Vec<u8>>,
    /// The entry hash: SHA-256 over the entry-hash prefix and the entry's bytes.
    pub(crate) hash: [u8; 32],
}

impl Raw {
    /// Reads one entry. Strict: one encoding per entry, and every rule about keys, owners and
    /// sizes that can be judged from the bytes alone.
    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self, Malformed> {
        let start = r.pos();
        let key_len = usize::from(r.u16()?);
        let key = r.take(key_len)?.to_vec();
        let counter = r.u64()?;
        let writer: [u8; 32] = r.array()?;
        let value = if r.flag()? {
            let len = usize::from(r.u16()?);
            if len > MAX_VALUE {
                return Err(Malformed);
            }
            Some(r.take(len)?.to_vec())
        } else {
            None
        };
        match layout(&key).map_err(|_| Malformed)? {
            Layout::Owned(owner) if owner != writer => return Err(Malformed),
            _ => {}
        }
        let hash = hash(ENTRY_HASH, r.since(start));
        Ok(Self {
            key,
            counter,
            writer,
            value,
            hash,
        })
    }

    /// Reads a stored entry: the stored-entry version, one entry, nothing after.
    pub(crate) fn decode_stored(bytes: &[u8]) -> Result<Self, Malformed> {
        let mut r = Reader::new(bytes);
        if r.u8()? != STORED_VERSION {
            return Err(Malformed);
        }
        let raw = Self::read(&mut r)?;
        r.finish()?;
        Ok(raw)
    }
}

/// The entry hash of an encoded entry.
pub(crate) fn entry_hash(encoded: &[u8]) -> [u8; 32] {
    hash(ENTRY_HASH, encoded)
}

/// One change a local caller asks for: put a value, or delete (write a tombstone).
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Change {
    key: Vec<u8>,
    value: Option<Vec<u8>>,
}

impl Change {
    /// Put `value` under `key`.
    pub fn put(key: impl Into<Vec<u8>>, value: impl Into<Vec<u8>>) -> Self {
        Self {
            key: key.into(),
            value: Some(value.into()),
        }
    }

    /// Delete `key`: write a tombstone, which wins like any later version.
    pub fn delete(key: impl Into<Vec<u8>>) -> Self {
        Self {
            key: key.into(),
            value: None,
        }
    }

    /// The key.
    pub fn key(&self) -> &[u8] {
        &self.key
    }

    /// The value, or `None` for a delete.
    pub fn value(&self) -> Option<&[u8]> {
        self.value.as_deref()
    }

    pub(crate) fn into_parts(self) -> (Vec<u8>, Option<Vec<u8>>) {
        (self.key, self.value)
    }
}

impl fmt::Debug for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Change")
            .field("key_len", &self.key.len())
            .field("value_len", &self.value.as_ref().map(Vec::len))
            .finish()
    }
}
