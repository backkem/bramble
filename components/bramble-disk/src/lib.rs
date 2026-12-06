//! A box's disks as the node asks for them: `bramble:node/state` and `bramble:node/objects`,
//! kept in files whose format this component owns, over a disk that only stores files by name
//! (decision 0053).
//!
//! The node keeps its records and its objects through contracts of its own (`wit/node.wit`):
//! records under **byte** keys with an atomic write and an ordered prefix scan, and objects under
//! a 32-byte hash with ranged reads. Below this component, a disk is what wasmnet's disks serve
//! in the simulator and `brambled` serves from a directory: files under names, each written
//! whole (`wasi:keyvalue/store`, and `wasmnet:keyvalue-ext/ordered` for listing names and reading
//! a range). The disk reads nothing in them. This component is composed in front of the node
//! (decision 0020) and keeps the format:
//!
//! - **Objects** ([`OBJECTS`]): one file each, named by its hash in lower-case hexadecimal
//!   ([`object_name`]). A file is good when the SHA-256 of its bytes is its name.
//! - **State** ([`STATE`]): the records in memory, and on the disk as files each written once:
//!   one per write, merged into runs, and snapshots ([`store`], with the bytes of every file in
//!   [`format`](mod@format)). Opening it applies a rule a person can follow, sets aside what does not hold as
//!   `lost-<name>`, and refuses when nothing holds ([`store::Store::open`]). A copy of the files
//!   taken file by file while the state is written opens, never refused, if the state commits
//!   fewer than [`store::Policy::linger`] writes (1,024) while it is taken: what such a copy
//!   opens from stays on the disk that long after the store itself is done with it ([`store`]).
//!
//! **Limits.** The node's contracts state their limits per call ([`MAX_KEY`], [`MAX_VALUE`],
//! [`MAX_WRITE_CHANGES`], [`MAX_CALL_BYTES`], [`MAX_SCAN`], [`MAX_OBJECT`], [`MAX_HELD`]); this
//! component enforces them ([`check_write`] and the other checks) before it touches the disk. How
//! much a disk holds in all is the host's to say; past it a write answers `full` and changes
//! nothing.
//!
//! **Durability** is the disk's: every write of a file is durable when it returns, as the
//! contracts ask.

#![deny(unsafe_code)]

extern crate alloc;

pub mod format;
pub mod store;

/// The name of the disk that holds the node's records (`bramble:node/state`).
pub const STATE: &str = "state";
/// The name of the disk that holds the store's objects (`bramble:node/objects`).
pub const OBJECTS: &str = "objects";

/// The longest key or scan prefix of `state`, in bytes.
pub const MAX_KEY: usize = 1024;
/// The longest value of `state`, in bytes.
pub const MAX_VALUE: usize = 1 << 20;
/// The most changes in one `state.write`.
pub const MAX_WRITE_CHANGES: usize = 4096;
/// The most bytes of keys and values in one `state.write`, and in one `state.scan`'s answer.
pub const MAX_CALL_BYTES: usize = 8 << 20;
/// The largest `limit` of one `state.scan`.
pub const MAX_SCAN: u32 = 4096;
/// The length of an object's hash, in bytes.
pub const HASH_LEN: usize = 32;
/// The largest object, and the longest read, in bytes.
pub const MAX_OBJECT: usize = 16 << 20;
/// The largest `limit` of one `objects.held`.
pub const MAX_HELD: u32 = 4096;

/// An object's file name: its hash in lower-case hexadecimal (64 characters).
pub fn object_name(hash: &[u8; HASH_LEN]) -> String {
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

/// The hash an object's file name stands for; `None` for a name [`object_name`] does not make.
pub fn object_hash(name: &str) -> Option<[u8; HASH_LEN]> {
    let bytes = name.as_bytes();
    if bytes.len() != 2 * HASH_LEN {
        return None;
    }
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let mut hash = [0u8; HASH_LEN];
    for (out, [hi, lo]) in hash.iter_mut().zip(bytes.as_chunks::<2>().0) {
        *out = digit(*hi)? << 4 | digit(*lo)?;
    }
    Some(hash)
}

/// A call over one of its limits: `too-large` in both contracts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLarge;

/// `state.get` of `key`.
pub fn check_get(key: &[u8]) -> Result<(), TooLarge> {
    if key.len() > MAX_KEY {
        return Err(TooLarge);
    }
    Ok(())
}

/// `state.write` of `changes`: each a key and the length of the value it sets (0 for a delete).
/// At most [`MAX_WRITE_CHANGES`] changes and [`MAX_CALL_BYTES`] of keys and values; no key over
/// [`MAX_KEY`], no value over [`MAX_VALUE`].
pub fn check_write<'a>(
    changes: impl IntoIterator<Item = (&'a [u8], usize)>,
) -> Result<(), TooLarge> {
    let mut count = 0usize;
    let mut bytes = 0usize;
    for (key, value) in changes {
        if key.len() > MAX_KEY || value > MAX_VALUE {
            return Err(TooLarge);
        }
        count = count.saturating_add(1);
        bytes = bytes.saturating_add(key.len()).saturating_add(value);
    }
    if count > MAX_WRITE_CHANGES || bytes > MAX_CALL_BYTES {
        return Err(TooLarge);
    }
    Ok(())
}

/// `state.scan` of `prefix`, at most `limit` records.
pub fn check_scan(prefix: &[u8], limit: u32) -> Result<(), TooLarge> {
    if limit == 0 || limit > MAX_SCAN || prefix.len() > MAX_KEY {
        return Err(TooLarge);
    }
    Ok(())
}

/// `objects.remove` of `hash`.
pub fn check_hash(hash: &[u8]) -> Result<(), TooLarge> {
    if hash.len() != HASH_LEN {
        return Err(TooLarge);
    }
    Ok(())
}

/// `objects.keep` of `len` bytes under `hash`, and `objects.read` of `len` bytes of it.
pub fn check_object(hash: &[u8], len: usize) -> Result<(), TooLarge> {
    check_hash(hash)?;
    if len > MAX_OBJECT {
        return Err(TooLarge);
    }
    Ok(())
}

/// `objects.held` from after `after`, at most `limit` objects.
pub fn check_held(after: Option<&[u8]>, limit: u32) -> Result<(), TooLarge> {
    if limit == 0 || limit > MAX_HELD {
        return Err(TooLarge);
    }
    after.map_or(Ok(()), check_hash)
}

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// An object's name round-trips, and sorts as its hash does.
        #[test]
        fn object_names_round_trip(a in any::<[u8; 32]>(), b in any::<[u8; 32]>()) {
            prop_assert_eq!(object_hash(&object_name(&a)), Some(a));
            prop_assert_eq!(a.cmp(&b), object_name(&a).cmp(&object_name(&b)));
        }

        /// Any name parses or not without panicking, and what parses names itself.
        #[test]
        fn any_name_is_safe(s in ".{0,70}") {
            if let Some(h) = object_hash(&s) {
                prop_assert_eq!(object_name(&h), s);
            }
        }
    }

    #[test]
    fn object_names_are_file_names() {
        let name = object_name(&[0xab; HASH_LEN]);
        assert_eq!(name.len(), 64);
        assert!(
            name.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        assert_eq!(object_hash(&name.to_uppercase()), None);
        assert_eq!(object_hash("ab"), None);
        assert_eq!(object_hash("lost-"), None);
    }

    #[test]
    fn limits_are_the_contracts() {
        let key = [0u8; MAX_KEY];
        let long = [0u8; MAX_KEY + 1];
        assert_eq!(check_get(&key), Ok(()));
        assert_eq!(check_get(&long), Err(TooLarge));

        assert_eq!(check_write([(&key[..], MAX_VALUE)]), Ok(()));
        assert_eq!(check_write([(&long[..], 0)]), Err(TooLarge));
        assert_eq!(check_write([(&key[..], MAX_VALUE + 1)]), Err(TooLarge));
        let many = vec![(&b"k"[..], 0usize); MAX_WRITE_CHANGES];
        assert_eq!(check_write(many.iter().copied()), Ok(()));
        let more = vec![(&b"k"[..], 0usize); MAX_WRITE_CHANGES + 1];
        assert_eq!(check_write(more.iter().copied()), Err(TooLarge));
        // Eight values of 1 MiB with their keys are past 8 MiB; eight with empty keys are not.
        assert_eq!(check_write(vec![(&b""[..], MAX_VALUE); 8]), Ok(()));
        assert_eq!(check_write(vec![(&b"k"[..], MAX_VALUE); 8]), Err(TooLarge));

        assert_eq!(check_scan(b"state/", 1), Ok(()));
        assert_eq!(check_scan(b"state/", MAX_SCAN), Ok(()));
        assert_eq!(check_scan(b"state/", 0), Err(TooLarge));
        assert_eq!(check_scan(b"state/", MAX_SCAN + 1), Err(TooLarge));
        assert_eq!(check_scan(&long, 1), Err(TooLarge));

        let hash = [7u8; HASH_LEN];
        assert_eq!(check_object(&hash, MAX_OBJECT), Ok(()));
        assert_eq!(check_object(&hash, MAX_OBJECT + 1), Err(TooLarge));
        assert_eq!(check_object(&hash[1..], 0), Err(TooLarge));
        assert_eq!(check_hash(&hash), Ok(()));
        assert_eq!(check_hash(&[]), Err(TooLarge));

        assert_eq!(check_held(None, 1), Ok(()));
        assert_eq!(check_held(Some(&hash), MAX_HELD), Ok(()));
        assert_eq!(check_held(None, 0), Err(TooLarge));
        assert_eq!(check_held(None, MAX_HELD + 1), Err(TooLarge));
        assert_eq!(check_held(Some(&hash[..31]), 1), Err(TooLarge));
    }
}
