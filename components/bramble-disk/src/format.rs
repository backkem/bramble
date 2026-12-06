//! The bytes of the state's files, and their names (decision 0053).
//!
//! Four kinds of file, each written once under a name of its own and never changed:
//!
//! | Name | What it holds |
//! |---|---|
//! | `log-<seq>` | one committed `state.write`: its changes, in order |
//! | `run-<first>-<last>` | the writes `first` to `last` merged: for each key its last change (a value, or a deletion) |
//! | `snap-<seq>.<part>` | part `<part>` of every entry as of write `<seq>`, keys in order |
//! | `snap-<seq>` | the snapshot's manifest: how many parts, each one's size and SHA-256; written after its parts |
//!
//! `<seq>`, `<first>` and `<last>` are 16 lower-case hexadecimal digits, `<part>` four. Every
//! file is
//!
//! ```text
//! magic (4 bytes) | version (1 byte, 1) | body | SHA-256 of everything before it (32 bytes)
//! ```
//!
//! with integers little-endian at fixed width. A body is canonical: keys of a run or a part in
//! strictly ascending order, every length within the store's limits, nothing after the last
//! field. [`decode`] refuses anything else, so a file decodes only if it is exactly what
//! [`encode`] wrote.

use alloc::string::String;
use alloc::vec::Vec;

use sha2::{Digest as _, Sha256};

use crate::{MAX_KEY, MAX_VALUE};

/// The version every file carries.
const VERSION: u8 = 1;
/// The length of a file's trailing SHA-256.
const HASH: usize = 32;

const LOG: &[u8; 4] = b"BRSL";
const RUN: &[u8; 4] = b"BRSR";
const PART: &[u8; 4] = b"BRSP";
const SNAP: &[u8; 4] = b"BRSS";

/// One change: a value under a key, or the key's deletion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The key holds this value.
    Set(Vec<u8>, Vec<u8>),
    /// The key holds nothing.
    Delete(Vec<u8>),
}

impl Change {
    /// The key it changes.
    pub fn key(&self) -> &[u8] {
        match self {
            Change::Set(k, _) | Change::Delete(k) => k,
        }
    }
}

/// One part of a snapshot, as its manifest lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartRef {
    /// The part file's size in bytes.
    pub size: u64,
    /// The SHA-256 of the part file's bytes.
    pub hash: [u8; 32],
}

/// The contents of one state file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum File {
    /// `log-<seq>`: one write's changes, in order.
    Log {
        /// The write's number, from 1.
        seq: u64,
        /// Its changes, in the order they apply.
        changes: Vec<Change>,
    },
    /// `run-<first>-<last>`: each key's last change in writes `first..=last`, keys ascending.
    Run {
        /// The first write it holds.
        first: u64,
        /// The last write it holds.
        last: u64,
        /// One change per key, keys ascending.
        changes: Vec<Change>,
    },
    /// `snap-<seq>.<index>`: entries as of write `seq`, keys ascending.
    Part {
        /// The write the snapshot is as of.
        seq: u64,
        /// The part's place in the snapshot, from 0.
        index: u32,
        /// Its entries, keys ascending; every key above those of the parts before it.
        entries: Vec<(Vec<u8>, Vec<u8>)>,
    },
    /// `snap-<seq>`: the manifest of the snapshot as of write `seq`.
    Snap {
        /// The write the snapshot is as of.
        seq: u64,
        /// Its parts, in order.
        parts: Vec<PartRef>,
    },
}

/// What a file's name says it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Name {
    /// `log-<seq>`.
    Log(u64),
    /// `run-<first>-<last>`.
    Run(u64, u64),
    /// `snap-<seq>`.
    Snap(u64),
    /// `snap-<seq>.<index>`.
    Part(u64, u32),
}

impl Name {
    /// The file name.
    pub fn text(self) -> String {
        match self {
            Name::Log(s) => alloc::format!("log-{s:016x}"),
            Name::Run(a, b) => alloc::format!("run-{a:016x}-{b:016x}"),
            Name::Snap(s) => alloc::format!("snap-{s:016x}"),
            Name::Part(s, i) => alloc::format!("snap-{s:016x}.{i:04x}"),
        }
    }

    /// What `text` names, if it is a state file's name as [`text`](Self::text) writes it.
    pub fn parse(text: &str) -> Option<Name> {
        let hex16 = |s: &str| -> Option<u64> {
            (s.len() == 16
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
            .then(|| u64::from_str_radix(s, 16).ok())
            .flatten()
        };
        if let Some(rest) = text.strip_prefix("log-") {
            return hex16(rest).map(Name::Log);
        }
        if let Some(rest) = text.strip_prefix("run-") {
            let (a, b) = rest.split_once('-')?;
            let (a, b) = (hex16(a)?, hex16(b)?);
            return (a <= b).then_some(Name::Run(a, b));
        }
        let rest = text.strip_prefix("snap-")?;
        match rest.split_once('.') {
            None => hex16(rest).map(Name::Snap),
            Some((s, i)) => {
                let ok = i.len() == 4
                    && i.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
                let index = u32::from_str_radix(i, 16).ok().filter(|_| ok)?;
                Some(Name::Part(hex16(s)?, index))
            }
        }
    }
}

/// The bytes of `file`.
pub fn encode(file: &File) -> Vec<u8> {
    let mut out = Vec::new();
    let put_bytes = |out: &mut Vec<u8>, b: &[u8]| {
        out.extend_from_slice(&u32::try_from(b.len()).unwrap_or(u32::MAX).to_le_bytes());
        out.extend_from_slice(b);
    };
    let put_changes = |out: &mut Vec<u8>, changes: &[Change]| {
        out.extend_from_slice(
            &u32::try_from(changes.len())
                .unwrap_or(u32::MAX)
                .to_le_bytes(),
        );
        for c in changes {
            match c {
                Change::Set(k, v) => {
                    out.push(1);
                    put_bytes(out, k);
                    put_bytes(out, v);
                }
                Change::Delete(k) => {
                    out.push(0);
                    put_bytes(out, k);
                }
            }
        }
    };
    match file {
        File::Log { seq, changes } => {
            out.extend_from_slice(LOG);
            out.push(VERSION);
            out.extend_from_slice(&seq.to_le_bytes());
            put_changes(&mut out, changes);
        }
        File::Run {
            first,
            last,
            changes,
        } => {
            out.extend_from_slice(RUN);
            out.push(VERSION);
            out.extend_from_slice(&first.to_le_bytes());
            out.extend_from_slice(&last.to_le_bytes());
            put_changes(&mut out, changes);
        }
        File::Part {
            seq,
            index,
            entries,
        } => {
            out.extend_from_slice(PART);
            out.push(VERSION);
            out.extend_from_slice(&seq.to_le_bytes());
            out.extend_from_slice(&index.to_le_bytes());
            out.extend_from_slice(
                &u32::try_from(entries.len())
                    .unwrap_or(u32::MAX)
                    .to_le_bytes(),
            );
            for (k, v) in entries {
                put_bytes(&mut out, k);
                put_bytes(&mut out, v);
            }
        }
        File::Snap { seq, parts } => {
            out.extend_from_slice(SNAP);
            out.push(VERSION);
            out.extend_from_slice(&seq.to_le_bytes());
            out.extend_from_slice(&u32::try_from(parts.len()).unwrap_or(u32::MAX).to_le_bytes());
            for p in parts {
                out.extend_from_slice(&p.size.to_le_bytes());
                out.extend_from_slice(&p.hash);
            }
        }
    }
    let hash = Sha256::digest(&out);
    out.extend_from_slice(&hash);
    out
}

/// The SHA-256 of `bytes`.
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// Why a file did not decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Damage {
    /// Shorter than its magic, version and hash, or cut off inside a field.
    Short,
    /// Its trailing SHA-256 is not the hash of what comes before it.
    Hash,
    /// Not a state file of this version, or not in the canonical form.
    Form,
}

/// A reader over a body.
struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Damage> {
        let (head, rest) = self.bytes.split_at_checked(n).ok_or(Damage::Short)?;
        self.bytes = rest;
        Ok(head)
    }

    fn u8(&mut self) -> Result<u8, Damage> {
        Ok(*self.take(1)?.first().ok_or(Damage::Short)?)
    }

    fn u32(&mut self) -> Result<u32, Damage> {
        let b: [u8; 4] = self.take(4)?.try_into().map_err(|_| Damage::Short)?;
        Ok(u32::from_le_bytes(b))
    }

    fn u64(&mut self) -> Result<u64, Damage> {
        let b: [u8; 8] = self.take(8)?.try_into().map_err(|_| Damage::Short)?;
        Ok(u64::from_le_bytes(b))
    }

    fn bytes(&mut self, max: usize) -> Result<Vec<u8>, Damage> {
        let len = usize::try_from(self.u32()?).map_err(|_| Damage::Form)?;
        if len > max {
            return Err(Damage::Form);
        }
        Ok(self.take(len)?.to_vec())
    }

    fn changes(&mut self, sorted: bool) -> Result<Vec<Change>, Damage> {
        let count = self.u32()?;
        let mut changes: Vec<Change> = Vec::new();
        for _ in 0..count {
            let change = match self.u8()? {
                1 => Change::Set(self.bytes(MAX_KEY)?, self.bytes(MAX_VALUE)?),
                0 => Change::Delete(self.bytes(MAX_KEY)?),
                _ => return Err(Damage::Form),
            };
            if sorted && changes.last().is_some_and(|p| p.key() >= change.key()) {
                return Err(Damage::Form);
            }
            changes.push(change);
        }
        Ok(changes)
    }
}

/// The file `bytes` holds, if they are whole and canonical.
pub fn decode(bytes: &[u8]) -> Result<File, Damage> {
    let split = bytes.len().checked_sub(HASH).ok_or(Damage::Short)?;
    let (body, hash) = bytes.split_at(split);
    if body.len() < 5 {
        return Err(Damage::Short);
    }
    if Sha256::digest(body).as_slice() != hash {
        return Err(Damage::Hash);
    }
    let mut r = Reader { bytes: body };
    let magic = r.take(4)?;
    if r.u8()? != VERSION {
        return Err(Damage::Form);
    }
    let file = match magic {
        m if m == LOG => {
            let seq = r.u64()?;
            File::Log {
                seq,
                changes: r.changes(false)?,
            }
        }
        m if m == RUN => {
            let (first, last) = (r.u64()?, r.u64()?);
            if first > last {
                return Err(Damage::Form);
            }
            File::Run {
                first,
                last,
                changes: r.changes(true)?,
            }
        }
        m if m == PART => {
            let (seq, index) = (r.u64()?, r.u32()?);
            let count = r.u32()?;
            let mut entries: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
            for _ in 0..count {
                let (k, v) = (r.bytes(MAX_KEY)?, r.bytes(MAX_VALUE)?);
                if entries.last().is_some_and(|(p, _)| *p >= k) {
                    return Err(Damage::Form);
                }
                entries.push((k, v));
            }
            File::Part {
                seq,
                index,
                entries,
            }
        }
        m if m == SNAP => {
            let seq = r.u64()?;
            let count = r.u32()?;
            let mut parts = Vec::new();
            for _ in 0..count {
                let size = r.u64()?;
                let hash: [u8; 32] = r.take(32)?.try_into().map_err(|_| Damage::Short)?;
                parts.push(PartRef { size, hash });
            }
            File::Snap { seq, parts }
        }
        _ => return Err(Damage::Form),
    };
    if !r.bytes.is_empty() {
        return Err(Damage::Form);
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use proptest::prelude::*;

    fn key() -> impl Strategy<Value = Vec<u8>> {
        prop::collection::vec(any::<u8>(), 0..12)
    }

    fn change() -> impl Strategy<Value = Change> {
        prop_oneof![
            (key(), prop::collection::vec(any::<u8>(), 0..12)).prop_map(|(k, v)| Change::Set(k, v)),
            key().prop_map(Change::Delete),
        ]
    }

    fn file() -> impl Strategy<Value = File> {
        prop_oneof![
            (any::<u64>(), prop::collection::vec(change(), 0..6))
                .prop_map(|(seq, changes)| File::Log { seq, changes }),
            (
                any::<u32>(),
                0u32..9,
                prop::collection::btree_map(key(), prop::option::of(key()), 0..6)
            )
                .prop_map(|(first, span, by_key)| File::Run {
                    first: u64::from(first),
                    last: u64::from(first) + u64::from(span),
                    changes: by_key
                        .into_iter()
                        .map(|(k, v)| match v {
                            Some(v) => Change::Set(k, v),
                            None => Change::Delete(k),
                        })
                        .collect(),
                }),
            (
                any::<u64>(),
                any::<u32>(),
                prop::collection::btree_map(key(), key(), 0..6)
            )
                .prop_map(|(seq, index, m)| File::Part {
                    seq,
                    index,
                    entries: m.into_iter().collect()
                }),
            (
                any::<u64>(),
                prop::collection::vec((any::<u64>(), any::<[u8; 32]>()), 0..4)
            )
                .prop_map(|(seq, p)| File::Snap {
                    seq,
                    parts: p
                        .into_iter()
                        .map(|(size, hash)| PartRef { size, hash })
                        .collect()
                }),
        ]
    }

    /// A run's changes must be one per key in key order; the strategy above builds them so.
    fn canonical(f: &File) -> bool {
        match f {
            File::Run { changes, .. } => changes.windows(2).all(|w| w[0].key() < w[1].key()),
            _ => true,
        }
    }

    proptest! {
        /// Every file decodes to itself.
        #[test]
        fn a_file_round_trips(f in file()) {
            prop_assume!(canonical(&f));
            prop_assert_eq!(decode(&encode(&f)), Ok(f));
        }

        /// A file cut short anywhere, or with any byte changed, does not decode, and nothing
        /// panics.
        #[test]
        fn damage_is_always_seen(f in file(), cut in any::<usize>(), at in any::<usize>(), x in 1u8..) {
            let bytes = encode(&f);
            let cut = cut % bytes.len();
            prop_assert!(decode(&bytes[..cut]).is_err());
            let mut flipped = bytes.clone();
            let at = at % flipped.len();
            flipped[at] ^= x;
            prop_assert!(decode(&flipped).is_err());
        }

        /// Any bytes at all decode or fail without panicking.
        #[test]
        fn decoding_is_safe(bytes in prop::collection::vec(any::<u8>(), 0..200)) {
            let _ = decode(&bytes);
        }

        /// Names round-trip, and a name parses only as its text was written.
        #[test]
        fn names_round_trip(a in any::<u64>(), b in any::<u64>(), i in any::<u32>()) {
            let (lo, hi) = (a.min(b), a.max(b));
            for n in [Name::Log(a), Name::Run(lo, hi), Name::Snap(a), Name::Part(a, i & 0xffff)] {
                prop_assert_eq!(Name::parse(&n.text()), Some(n));
            }
        }
    }

    #[test]
    fn names_are_file_names() {
        assert_eq!(Name::Log(1).text(), "log-0000000000000001");
        assert_eq!(
            Name::Run(2, 65).text(),
            "run-0000000000000002-0000000000000041"
        );
        assert_eq!(Name::Snap(65).text(), "snap-0000000000000041");
        assert_eq!(Name::Part(65, 3).text(), "snap-0000000000000041.0003");
        for bad in [
            "log-1",
            "log-000000000000000G",
            "LOG-0000000000000001",
            "run-0000000000000002-0000000000000001",
            "snap-0000000000000041.3",
            "lost-log-0000000000000001",
            "~log-0000000000000001",
        ] {
            assert_eq!(Name::parse(bad), None, "{bad}");
        }
    }

    /// An unsorted run, or one with a key twice, is not canonical.
    #[test]
    fn an_unsorted_run_is_refused() {
        let run = File::Run {
            first: 1,
            last: 2,
            changes: vec![Change::Delete(b"b".to_vec()), Change::Delete(b"a".to_vec())],
        };
        assert_eq!(decode(&encode(&run)), Err(Damage::Form));
    }
}
