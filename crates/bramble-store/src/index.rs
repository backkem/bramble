//! The index: one entry of the shared map per object key, naming the object that is current.
//!
//! An entry's value names an object of at most one chunk in version 2, and a larger one in
//! version 3 (decision 0072), with the root of its chunk list:
//!
//! ```text
//!  version u8 = 2 · hash [32] · size u32 (≤ 1 MiB)
//!                 · type length u8 (1..=255) · type · field count u8 · fields
//!  version u8 = 3 · hash [32] · size u64 (> 1 MiB) · root [32]
//!                 · type length u8 (1..=255) · type · field count u8 · fields
//!  fields: tag u8 (strictly ascending), length u16, bytes
//! ```
//!
//! An object is written in the one version its size allows, and a value in the other is no
//! entry: one valid encoding per value. The fields are room for what an entry may carry later
//! (user metadata, a modification time). These versions write none, and read past any they are
//! given: a later node can add a field without making its entries unreadable here. A change
//! that a reader must understand to serve the object correctly needs a new version instead.

use alloc::vec::Vec;

use crate::codec::{Malformed, Reader};
use crate::tree::CHUNK;
use crate::{ContentType, Error, Named, ObjectHash};

/// The first bytes of every index key in the shared map. The object key follows.
pub const INDEX_PREFIX: &[u8] = b"store/";

/// The longest object key, in bytes, so that an index key fits the shared map's keys.
pub const MAX_KEY: usize = bramble_state::MAX_KEY - INDEX_PREFIX.len();

/// The version of an entry naming an object of one chunk.
const ONE_CHUNK: u8 = 2;
/// The version of an entry naming an object of more than one chunk.
const CHUNKED: u8 = 3;

/// What an index entry says: the object, and the root of its chunk list if it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) named: Named,
    /// The root of the object's chunk list: present exactly when it is larger than a chunk.
    pub(crate) root: Option<ObjectHash>,
}

/// The shared map key under which the index holds `key`: [`INDEX_PREFIX`], then the object key.
///
/// Fails with [`Error::Key`] if the object key is empty or longer than [`MAX_KEY`].
pub fn index_key(key: &[u8]) -> Result<Vec<u8>, Error> {
    check_key(key)?;
    let mut out = Vec::with_capacity(INDEX_PREFIX.len().saturating_add(key.len()));
    out.extend_from_slice(INDEX_PREFIX);
    out.extend_from_slice(key);
    Ok(out)
}

pub(crate) fn check_key(key: &[u8]) -> Result<(), Error> {
    if key.is_empty() || key.len() > MAX_KEY {
        Err(Error::Key)
    } else {
        Ok(())
    }
}

/// The object key inside an index key, if `map_key` is one.
pub(crate) fn object_key(map_key: &[u8]) -> Option<&[u8]> {
    let key = map_key.strip_prefix(INDEX_PREFIX)?;
    check_key(key).ok().map(|()| key)
}

/// An index entry's value: the object's hash, size, root if it has one, and content type, and
/// no further fields. The caller gives a root exactly when the size is more than a chunk.
pub(crate) fn encode_value(entry: &Entry) -> Vec<u8> {
    let named = &entry.named;
    let kind = named.content_type.as_str().as_bytes();
    let mut out = Vec::with_capacity(75usize.saturating_add(kind.len()));
    match (entry.root, u32::try_from(named.size)) {
        (None, Ok(size)) => {
            out.push(ONE_CHUNK);
            out.extend_from_slice(named.hash.as_bytes());
            out.extend_from_slice(&size.to_be_bytes());
        }
        (root, _) => {
            out.push(CHUNKED);
            out.extend_from_slice(named.hash.as_bytes());
            out.extend_from_slice(&named.size.to_be_bytes());
            let root = root.unwrap_or(ObjectHash::from_bytes([0; 32]));
            out.extend_from_slice(root.as_bytes());
        }
    }
    // A content type is at most 255 bytes, so its length fits.
    out.push(u8::try_from(kind.len()).unwrap_or(u8::MAX));
    out.extend_from_slice(kind);
    out.push(0);
    out
}

/// Reads an index entry's value. A value that does not decode, or whose version is not the one
/// its size takes, is taken as no entry. Fields after the content type are checked for shape
/// (tags strictly ascending, lengths within the value) and skipped.
pub(crate) fn decode_value(bytes: &[u8]) -> Result<Entry, Malformed> {
    let mut r = Reader::new(bytes);
    let version = r.u8()?;
    let hash = ObjectHash::from_bytes(r.array()?);
    let (size, root) = match version {
        ONE_CHUNK => {
            let size = r.u32()?;
            if size > CHUNK {
                return Err(Malformed);
            }
            (u64::from(size), None)
        }
        CHUNKED => {
            let size = u64::from_be_bytes(r.array()?);
            if size <= u64::from(CHUNK) {
                return Err(Malformed);
            }
            (size, Some(ObjectHash::from_bytes(r.array()?)))
        }
        _ => return Err(Malformed),
    };
    let len = r.u8()?;
    let content_type = ContentType::from_bytes(r.take(usize::from(len))?).map_err(|_| Malformed)?;
    let fields = r.u8()?;
    let mut last: Option<u8> = None;
    for _ in 0..fields {
        let tag = r.u8()?;
        if last.is_some_and(|l| l >= tag) {
            return Err(Malformed);
        }
        last = Some(tag);
        let len = r.u16()?;
        r.take(usize::from(len))?;
    }
    r.finish()?;
    Ok(Entry {
        named: Named {
            hash,
            size,
            content_type,
        },
        root,
    })
}
