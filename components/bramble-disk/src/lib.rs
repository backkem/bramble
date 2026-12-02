//! A box's disks as the node asks for them: `bramble:node/state` and `bramble:node/objects`,
//! served over two of wasmnet's disks, and the key encoding both sides of a disk share.
//!
//! The node keeps its records and its objects through contracts of its own (`wit/node.wit`):
//! records under **byte** keys with an atomic write and an ordered prefix scan, and objects under
//! a 32-byte hash with ranged reads. wasmnet gives a device **disks** (`wasi:keyvalue` and
//! `wasmnet:keyvalue-ext`): ordered maps from **string** keys to byte values that outlive the
//! device's store. This component is composed in front of the node (decision 0020) and maps one
//! onto the other, call for call:
//!
//! | The node's call | The disk's call |
//! |---|---|
//! | `state.get` | `bucket.get` on [`STATE`] |
//! | `state.write` | `ordered.write` on [`STATE`] |
//! | `state.scan` | `ordered.scan` on [`STATE`], with values |
//! | `objects.keep` | `ordered.write` of one set on [`OBJECTS`] |
//! | `objects.read` | `ordered.get-range` on [`OBJECTS`] |
//! | `objects.remove` | `ordered.write` of one delete on [`OBJECTS`] |
//! | `objects.held` | `ordered.scan` on [`OBJECTS`], without values |
//!
//! **Keys.** A byte key becomes a string key by [`encode_key`]: each byte as the Unicode code
//! point of the same number (Latin-1). Bytes below `0x80` stay one byte of UTF-8 and the others
//! take two, so a key grows by 1 to 2 times, and ASCII keys (`gossip/stored`, `state/...`) read
//! as themselves in a disk's image. UTF-8 orders code points as their numbers and is a prefix
//! code, so the encoding keeps the order of keys and their prefixes: a scan of a byte prefix is
//! a scan of the encoded prefix, and keys come back in byte order. [`decode_key`] refuses a key
//! it did not make. The scenario harness reads the boxes' disks back through the same two
//! functions.
//!
//! **Limits.** The node's contracts state their limits per call ([`MAX_KEY`], [`MAX_VALUE`],
//! [`MAX_WRITE_CHANGES`], [`MAX_CALL_BYTES`], [`MAX_SCAN`], [`MAX_OBJECT`], [`MAX_HELD`]); they
//! are below the disk's own, and this component enforces them ([`check_write`] and the other
//! checks) before it calls the disk. How much a disk holds in all is its quota, which the host
//! sets when it declares the disk; past it a write answers `full` and changes nothing.
//!
//! **Durability** is the disk's: the host declares both disks `each-call`, so a write is durable
//! when it returns, as the contracts say. This component never calls `durable.sync`.

#![deny(unsafe_code)]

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
/// The most bytes of keys and values in one `state.write`.
pub const MAX_CALL_BYTES: usize = 8 << 20;
/// The largest `limit` of one `state.scan`.
pub const MAX_SCAN: u32 = 4096;
/// The length of an object's hash, in bytes.
pub const HASH_LEN: usize = 32;
/// The largest object, and the longest read, in bytes.
pub const MAX_OBJECT: usize = 16 << 20;
/// The largest `limit` of one `objects.held`.
pub const MAX_HELD: u32 = 4096;

/// A byte key as a disk's string key: each byte as the code point of the same number.
///
/// ```text
/// b"gossip/stored"          -> "gossip/stored"
/// [0x00, 0x7f, 0x80, 0xff]  -> "\u{0}\u{7f}\u{80}\u{ff}"   (1, 1, 2 and 2 bytes of UTF-8)
/// ```
///
/// (A unit test, `the_documented_keys`, holds these lines: a doc test inside wasmtime would link
/// the component's glue, whose disk imports a test runner does not serve.)
pub fn encode_key(bytes: &[u8]) -> String {
    bytes.iter().map(|b| char::from(*b)).collect()
}

/// A disk's string key back as bytes; `None` for a key [`encode_key`] does not make (one with a
/// code point above `U+00FF`).
pub fn decode_key(key: &str) -> Option<Vec<u8>> {
    key.chars().map(|c| u8::try_from(c).ok()).collect()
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

/// A scan's `after` as the disk is given it: its first [`MAX_KEY`] bytes. No key is longer, so
/// the keys after the cut are exactly the keys after `after`: a key equal to the cut comes
/// before `after` (a proper prefix of it), and a key that differs from the cut within its
/// length orders against `after` as against the cut. The node's contract puts no limit on
/// `after`; the disk does, on its encoding.
pub fn scan_after(after: &[u8]) -> &[u8] {
    after.get(..MAX_KEY).unwrap_or(after)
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
        /// The encoding round-trips, and keeps the order of keys and their prefixes.
        #[test]
        fn order_and_prefixes_are_kept(
            a in prop::collection::vec(any::<u8>(), 0..24),
            b in prop::collection::vec(any::<u8>(), 0..24),
        ) {
            let (ea, eb) = (encode_key(&a), encode_key(&b));
            prop_assert_eq!(decode_key(&ea), Some(a.clone()));
            prop_assert_eq!(a.cmp(&b), ea.as_bytes().cmp(eb.as_bytes()));
            prop_assert_eq!(b.starts_with(&a), eb.starts_with(&ea));
        }

        /// A key grows by at most twice: the longest key fits the disk's 4,096 bytes.
        #[test]
        fn a_key_at_most_doubles(a in prop::collection::vec(any::<u8>(), 0..64)) {
            let e = encode_key(&a);
            prop_assert!(e.len() >= a.len() && e.len() <= 2 * a.len());
        }

        /// Cutting a scan's `after` to [`MAX_KEY`] bytes keeps exactly the keys after it, for
        /// every key the store can hold.
        #[test]
        fn a_cut_after_keeps_the_same_keys(
            base in prop::collection::vec(any::<u8>(), MAX_KEY - 3..=MAX_KEY),
            tail in prop::collection::vec(any::<u8>(), 0..6),
            len in (MAX_KEY - 6)..=MAX_KEY,
            bump in prop::option::of(any::<u8>()),
        ) {
            let after: Vec<u8> = base.iter().chain(&tail).copied().collect();
            let mut key: Vec<u8> = after.iter().take(len).copied().collect();
            if let (Some(b), Some(last)) = (bump, key.last_mut()) {
                *last = b;
            }
            prop_assert!(key.len() <= MAX_KEY);
            prop_assert_eq!(key.as_slice() > after.as_slice(), key.as_slice() > scan_after(&after));
        }

        /// Decoding never panics, and what it accepts encodes back to the same text.
        #[test]
        fn decoding_any_text_is_safe(s in ".{0,16}") {
            if let Some(bytes) = decode_key(&s) {
                prop_assert_eq!(encode_key(&bytes), s);
            }
        }
    }

    /// The lines of [`encode_key`]'s docs.
    #[test]
    fn the_documented_keys() {
        assert_eq!(encode_key(b"gossip/stored"), "gossip/stored");
        let e = encode_key(&[0x00, 0x7f, 0x80, 0xff]);
        assert_eq!(e, "\u{0}\u{7f}\u{80}\u{ff}");
        assert_eq!(e.len(), 6);
        assert_eq!(decode_key(&encode_key(&[0xff, 1])), Some(vec![0xff, 1]));
    }

    #[test]
    fn sizes_and_refusals() {
        assert_eq!(encode_key(&[0xab; HASH_LEN]).len(), 64);
        assert_eq!(encode_key(&[0x11; HASH_LEN]).len(), 32);
        assert_eq!(encode_key(&[0xff; MAX_KEY]).len(), 2 * MAX_KEY);
        assert_eq!(decode_key("\u{100}"), None);
        assert_eq!(decode_key(""), Some(Vec::new()));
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
        assert_eq!(scan_after(&long), &long[..MAX_KEY]);
        assert_eq!(scan_after(b"state/x"), b"state/x");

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
