//! The index: one entry of the shared map per object key, naming the object that is current.
//!
//! An entry's value, version 2:
//!
//! ```text
//!  version u8 = 2 · hash [32] · size u32 · type length u8 (1..=255) · type
//!  · field count u8 · fields: tag u8 (strictly ascending), length u16, bytes
//! ```
//!
//! The fields are room for what an entry may carry later (user metadata, a modification
//! time). This version writes none, and reads past any it is given: a later node can add a
//! field without making its entries unreadable here. A change that a reader must understand
//! to serve the object correctly needs a new version instead.

use alloc::vec::Vec;

use crate::codec::{Malformed, Reader};
use crate::{ContentType, Error, Named, ObjectHash};

/// The first bytes of every index key in the shared map. The object key follows.
pub const INDEX_PREFIX: &[u8] = b"store/";

/// The longest object key, in bytes, so that an index key fits the shared map's keys.
pub const MAX_KEY: usize = bramble_state::MAX_KEY - INDEX_PREFIX.len();

/// The only index value version this crate reads and writes.
const VALUE_VERSION: u8 = 2;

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

/// An index entry's value: the object's hash, size and content type, and no further fields.
pub(crate) fn encode_value(named: &Named) -> Vec<u8> {
    let kind = named.content_type.as_str().as_bytes();
    let mut out = Vec::with_capacity(39usize.saturating_add(kind.len()));
    out.push(VALUE_VERSION);
    out.extend_from_slice(named.hash.as_bytes());
    out.extend_from_slice(&named.size.to_be_bytes());
    // A content type is at most 255 bytes, so its length fits.
    out.push(u8::try_from(kind.len()).unwrap_or(u8::MAX));
    out.extend_from_slice(kind);
    out.push(0);
    out
}

/// Reads an index entry's value. A value that does not decode, or names an object larger than
/// `max`, is taken as no entry. Fields after the content type are checked for shape (tags
/// strictly ascending, lengths within the value) and skipped.
pub(crate) fn decode_value(bytes: &[u8], max: u32) -> Result<Named, Malformed> {
    let mut r = Reader::new(bytes);
    if r.u8()? != VALUE_VERSION {
        return Err(Malformed);
    }
    let hash = ObjectHash::from_bytes(r.array()?);
    let size = r.u32()?;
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
    if size > max {
        return Err(Malformed);
    }
    Ok(Named {
        hash,
        size,
        content_type,
    })
}
