//! The home that lasts: the files under the paths the settings keep, on the device's own disk.
//!
//! A file's bytes are in pieces of [`PIECE`], each a value named by its SHA-256
//! ([`piece_name`]), so a file that grows writes its last piece and two versions of a home share
//! what they have in common. The value [`INDEX`] says which files there are and which pieces each
//! is ([`Index`]). A change is written in this order: the new pieces, then the index, whole and in
//! one write, then the pieces it no longer names are deleted. Whatever instant the box dies, the
//! index on the disk names pieces that are there: the home as it was at the last index written.
//!
//! A home that is only a cache may have a bound ([`past`]): the files changed longest ago are the ones
//! not kept.
//!
//! What is kept of a file is its bytes, its mode, owner and time of change; of a directory and a
//! symbolic link the same. Sockets, pipes and devices are not kept, and two names of one file
//! become two files.

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest as _, Sha256};

use crate::settings::{plain, within};

/// The bytes of a file's piece; its last may be shorter.
pub const PIECE: usize = 256 * 1024;
/// The index's name on the disk.
pub const INDEX: &str = "index";
/// The most a home holds, in bytes: what the guest's files in memory may be, and it holds the whole home.
pub const ROOM: u64 = 2 << 30;
/// The most paths a home was shown to start with again: each costs a start some work, however small it is.
pub const ROOM_PATHS: usize = 120_000;
/// From three quarters of either on the owner is told that it is getting full.
pub const NEARLY: u64 = ROOM / 4 * 3;
/// See [`NEARLY`].
pub const NEARLY_PATHS: usize = ROOM_PATHS / 4 * 3;
/// The longest wait from one look at the home to the next, in milliseconds: what a box that loses
/// its power may lose of a large home.
pub const REST_MOST: u64 = 10_000;
/// What a piece's name starts with.
pub const PIECES: &str = "piece-";
/// The index's first bytes, with its version.
const MAGIC: &[u8] = b"bramble-workbench home 1\n";

/// The SHA-256 of a piece.
pub type Hash = [u8; 32];

/// The SHA-256 of `bytes`.
pub fn hash(bytes: &[u8]) -> Hash {
    Sha256::digest(bytes).into()
}

/// A piece's name on the disk.
pub fn piece_name(hash: &Hash) -> String {
    let mut name = PIECES.to_owned();
    for b in hash {
        name.push_str(&format!("{b:02x}"));
    }
    name
}

/// What a kept path is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A directory.
    Dir,
    /// A file: its length and its pieces, in order.
    File {
        /// Its length in bytes.
        size: u64,
        /// The pieces' hashes, one for each [`PIECE`] bytes begun.
        pieces: Vec<Hash>,
    },
    /// A symbolic link and where it points.
    Link(Vec<u8>),
}

/// One kept path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its permission bits, `0o7777` at most.
    pub mode: u32,
    /// Its owner.
    pub uid: u32,
    /// Its group.
    pub gid: u32,
    /// When it was changed: seconds since 1970, and nanoseconds.
    pub changed: (i64, u32),
    /// What it is.
    pub kind: Kind,
}

/// The home: every kept path, absolute, and what it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index(pub BTreeMap<Vec<u8>, Entry>);

/// Why an index is not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Damaged(pub &'static str);

/// Reads an index's fields.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], Damaged> {
        let (got, rest) = self.0.split_at_checked(len).ok_or(Damaged("cut short"))?;
        self.0 = rest;
        Ok(got)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Damaged> {
        self.take(N)?.try_into().map_err(|_| Damaged("cut short"))
    }
    fn u32(&mut self) -> Result<u32, Damaged> {
        Ok(u32::from_be_bytes(self.array()?))
    }
    fn u64(&mut self) -> Result<u64, Damaged> {
        Ok(u64::from_be_bytes(self.array()?))
    }
    fn text(&mut self) -> Result<Vec<u8>, Damaged> {
        let len = u16::from_be_bytes(self.array()?);
        Ok(self.take(usize::from(len))?.to_vec())
    }

    /// A path and what it is.
    fn entry(&mut self) -> Result<(Vec<u8>, Entry), Damaged> {
        let path = self.text()?;
        let (mode, uid, gid) = (self.u32()?, self.u32()?, self.u32()?);
        let changed = (i64::from_be_bytes(self.array()?), self.u32()?);
        if mode > 0o7777 || changed.1 >= 1_000_000_000 {
            return Err(Damaged("a mode or a time that is none"));
        }
        let kind = match self.array()? {
            [b'd'] => Kind::Dir,
            [b'f'] => {
                let size = self.u64()?;
                let mut pieces = Vec::new();
                for _ in 0..pieces_of(size) {
                    pieces.push(self.array()?);
                }
                Kind::File { size, pieces }
            }
            [b'l'] => Kind::Link(self.text()?),
            _ => return Err(Damaged("a kind this version does not know")),
        };
        let entry = Entry {
            mode,
            uid,
            gid,
            changed,
            kind,
        };
        Ok((path, entry))
    }
}

/// How many pieces a file of `size` bytes has.
pub fn pieces_of(size: u64) -> u64 {
    size.div_ceil(PIECE as u64)
}

impl Index {
    /// The index's bytes: one form for each home. None when a path or a link is longer than the
    /// form holds (65,535 bytes; Linux takes 4,096).
    pub fn encode(&self) -> Option<Vec<u8>> {
        let mut out = Writing::default();
        for (path, entry) in &self.0 {
            out.put(path, entry)?;
        }
        Some(out.end())
    }

    /// Reads an index's bytes back, and only what [`Index::encode`] writes.
    pub fn decode(bytes: &[u8]) -> Result<Index, Damaged> {
        let mut from = Reading::new(bytes.to_vec())?;
        while !from.go(usize::MAX)? {}
        Ok(from.index)
    }

    /// The bytes of its files.
    pub fn bytes(&self) -> u64 {
        (self.0.values())
            .map(|e| match e.kind {
                Kind::File { size, .. } => size,
                _ => 0,
            })
            .fold(0, u64::saturating_add)
    }

    /// Every piece the index names.
    pub fn pieces(&self) -> BTreeSet<Hash> {
        self.0
            .values()
            .filter_map(|e| match &e.kind {
                Kind::File { pieces, .. } => Some(pieces),
                _ => None,
            })
            .flatten()
            .copied()
            .collect()
    }

    /// The entries under `keep`, in an order in which a directory comes before what is in it.
    pub fn under<'a>(&'a self, keep: &'a [u8]) -> impl Iterator<Item = (&'a [u8], &'a Entry)> {
        self.0
            .iter()
            .map(|(path, e)| (path.as_slice(), e))
            .filter(move |(path, _)| within(path, keep))
    }
}

/// An index's bytes, made path after path, in order: a large home's in slices.
pub struct Writing {
    out: Vec<u8>,
    sum: Sha256,
    summed: usize,
}

impl Default for Writing {
    fn default() -> Self {
        Writing {
            out: MAGIC.to_vec(),
            sum: Sha256::new(),
            summed: 0,
        }
    }
}

impl Writing {
    /// The next path and what it is; none when it is longer than the form holds.
    pub fn put(&mut self, path: &[u8], e: &Entry) -> Option<()> {
        fn text(out: &mut Vec<u8>, bytes: &[u8]) -> Option<()> {
            out.extend_from_slice(&u16::try_from(bytes.len()).ok()?.to_be_bytes());
            out.extend_from_slice(bytes);
            Some(())
        }
        let out = &mut self.out;
        text(out, path)?;
        for n in [e.mode, e.uid, e.gid] {
            out.extend_from_slice(&n.to_be_bytes());
        }
        out.extend_from_slice(&e.changed.0.to_be_bytes());
        out.extend_from_slice(&e.changed.1.to_be_bytes());
        match &e.kind {
            Kind::Dir => out.push(b'd'),
            Kind::File { size, pieces } => {
                out.push(b'f');
                out.extend_from_slice(&size.to_be_bytes());
                for piece in pieces {
                    out.extend_from_slice(piece);
                }
            }
            Kind::Link(target) => {
                out.push(b'l');
                text(out, target)?;
            }
        }
        self.sum();
        Some(())
    }

    fn sum(&mut self) {
        self.sum
            .update(self.out.get(self.summed..).unwrap_or_default());
        self.summed = self.out.len();
    }

    /// The whole index.
    pub fn end(mut self) -> Vec<u8> {
        self.sum();
        self.out.extend_from_slice(&self.sum.finalize());
        self.out
    }
}

/// An index's bytes, read in steps: a large home's in slices. Its sum first, so that nothing of
/// damaged bytes is taken for a path.
pub struct Reading {
    bytes: Vec<u8>,
    /// Where its own SHA-256 begins.
    end: usize,
    sum: Sha256,
    summed: usize,
    /// Where the next path begins.
    at: usize,
    /// What was read so far.
    pub index: Index,
}

impl Reading {
    /// Of `bytes`, none of them read yet.
    pub fn new(bytes: Vec<u8>) -> Result<Reading, Damaged> {
        let end = bytes.len().checked_sub(32).ok_or(Damaged("cut short"))?;
        Ok(Reading {
            bytes,
            end,
            sum: Sha256::new(),
            summed: 0,
            at: MAGIC.len(),
            index: Index::default(),
        })
    }

    /// Goes on for about `most` bytes; whether all is read.
    pub fn go(&mut self, most: usize) -> Result<bool, Damaged> {
        let short = Damaged("cut short");
        if self.summed < self.end {
            let to = self.summed.saturating_add(most.max(1)).min(self.end);
            self.sum
                .update(self.bytes.get(self.summed..to).ok_or(short)?);
            self.summed = to;
            if to < self.end {
                return Ok(false);
            }
            if self.sum.clone().finalize().as_slice() != self.bytes.get(self.end..).ok_or(short)? {
                return Err(Damaged("not the bytes that were written"));
            }
            if !self.bytes.starts_with(MAGIC) || self.end < MAGIC.len() {
                return Err(Damaged("not an index of this version"));
            }
            return Ok(self.at == self.end);
        }
        let mut from = Reader(self.bytes.get(self.at..self.end).ok_or(short)?);
        let until = from.0.len().saturating_sub(most);
        while !from.0.is_empty() && from.0.len() >= until {
            let (path, entry) = from.entry()?;
            if !plain(&path)
                || self
                    .index
                    .0
                    .last_key_value()
                    .is_some_and(|(k, _)| *k >= path)
            {
                return Err(Damaged("a path that is not plain, or out of order"));
            }
            self.index.0.insert(path, entry);
        }
        self.at = self.end - from.0.len();
        Ok(from.0.is_empty())
    }
}

/// Which of `files`, each its path, when it was changed and its size, are not kept, so that no more
/// than `most` bytes are: from the newest change to the oldest, each that still finds room stays.
pub fn past<'a>(
    files: impl Iterator<Item = (&'a [u8], (i64, u32), u64)>,
    most: u64,
) -> BTreeSet<&'a [u8]> {
    let mut files: Vec<_> = files.map(|(path, at, size)| (at, path, size)).collect();
    files.sort_unstable();
    let mut room = most;
    (files.into_iter().rev())
        .filter(|(_, _, size)| match room.checked_sub(*size) {
            Some(left) => {
                room = left;
                false
            }
            None => true,
        })
        .map(|(_, path, _)| path)
        .collect()
}

/// How long to wait, in milliseconds, before looking at the home again after a look at `paths`
/// paths that read `bytes` bytes: a second, or ten times what the look took, if that is longer, and
/// [`REST_MOST`] at most. A device's clock stands still while it computes, so the time is reckoned
/// from the work.
pub fn rest(paths: usize, bytes: u64) -> u64 {
    (work(paths, bytes) / 100).clamp(1000, REST_MOST)
}

/// About how long looking at `paths` paths and reading `bytes` bytes takes, in microseconds.
pub fn work(paths: usize, bytes: u64) -> u64 {
    (paths as u64).saturating_mul(5).saturating_add(bytes / 100)
}

/// What the owner is told of a home of `bytes` bytes in `paths` paths: none while there is room.
pub fn full(bytes: u64, paths: usize) -> Option<String> {
    let tenth = |b: u64| format!("{}.{}", b >> 30, ((b % (1 << 30)) * 10) >> 30);
    (bytes >= NEARLY || paths >= NEARLY_PATHS).then(|| {
        format!(
            "Your home is getting full: {} GB of {}, {} thousand files of {}. Delete what you no longer \
             need: a home that does not fit may not start again.",
            tenth(bytes),
            ROOM >> 30,
            paths / 1000,
            ROOM_PATHS / 1000
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn entries() -> impl Strategy<Value = Index> {
        let kind = prop_oneof![
            Just(Kind::Dir),
            (0u64..(3 * PIECE as u64)).prop_map(|size| Kind::File {
                size,
                pieces: (0..pieces_of(size)).map(|i| [i as u8; 32]).collect(),
            }),
            proptest::collection::vec(any::<u8>(), 0..20).prop_map(Kind::Link),
        ];
        let entry = (
            0u32..=0o7777,
            any::<(u32, u32, i64)>(),
            0u32..1_000_000_000,
            kind,
        )
            .prop_map(|(mode, (uid, gid, s), ns, kind)| Entry {
                mode,
                uid,
                gid,
                changed: (s, ns),
                kind,
            });
        let path = proptest::collection::vec("[a-z]{1,3}", 1..4)
            .prop_map(|parts| format!("/{}", parts.join("/")).into_bytes());
        proptest::collection::btree_map(path, entry, 0..12).prop_map(Index)
    }

    proptest! {
        /// An index is read back to itself; no other bytes are read at all.
        #[test]
        fn an_index_is_read_back(index in entries(), at in any::<prop::sample::Index>(), bit in 0u8..8, step in 0usize..300) {
            let mut bytes = index.encode().unwrap();
            // In steps of any length the same.
            let mut from = Reading::new(bytes.clone()).unwrap();
            while !from.go(step).unwrap() {}
            prop_assert_eq!(&from.index, &index);
            prop_assert_eq!(Index::decode(&bytes).unwrap(), index);
            let at = at.index(bytes.len());
            bytes[at] ^= 1 << bit;
            prop_assert!(Index::decode(&bytes).is_err());
        }

        /// Bytes that end as an index does, and are none, are refused and never panic.
        #[test]
        fn what_is_no_index_is_refused(tail in proptest::collection::vec(any::<u8>(), 0..80)) {
            let mut bytes = MAGIC.to_vec();
            bytes.extend(tail);
            let sum = hash(&bytes);
            bytes.extend(sum);
            if let Ok(index) = Index::decode(&bytes) {
                prop_assert_eq!(index.encode().unwrap(), bytes);
            }
        }
    }

    #[test]
    fn the_index_has_one_form() {
        // A golden vector: a home of a directory, a file of two pieces and a link.
        let entry = |mode, kind| Entry {
            mode,
            uid: 1000,
            gid: 1000,
            changed: (1_800_000_000, 5),
            kind,
        };
        let file = Kind::File {
            size: PIECE as u64 + 1,
            pieces: vec![hash(b"a"), hash(b"b")],
        };
        let index = Index(BTreeMap::from([
            (b"/keep".to_vec(), entry(0o755, Kind::Dir)),
            (b"/keep/f".to_vec(), entry(0o600, file)),
            (b"/keep/l".to_vec(), entry(0o777, Kind::Link(b"f".to_vec()))),
        ]));
        let bytes = index.encode().unwrap();
        assert_eq!(
            piece_name(&hash(&bytes)),
            "piece-890f01bf0901e034a277e85e80a1b8cdd3763f2f2a0abdb0f86382adfffa05f7"
        );
        assert_eq!(index.pieces().len(), 2);
        assert_eq!(index.under(b"/keep/f").count(), 1);
        assert_eq!(index.under(b"/ke").count(), 0);
    }

    #[test]
    fn a_bounded_home_keeps_what_changed_last() {
        let files = [("/a", 3, 40), ("/b", 1, 10), ("/c", 2, 60), ("/d", 4, 30)];
        let past = |most| -> Vec<String> {
            let files = files.map(|(p, at, size)| (p.as_bytes(), (at, 0), size));
            (past(files.into_iter(), most).iter())
                .map(|p| String::from_utf8_lossy(p).into_owned())
                .collect()
        };
        assert!(past(140).is_empty());
        assert_eq!(past(139), ["/b"]);
        // A large one gives way, and a smaller one older still finds room.
        assert_eq!(past(80), ["/c"]);
        assert_eq!(past(0), ["/a", "/b", "/c", "/d"]);
    }

    #[test]
    fn a_home_getting_full_is_said_before_it_is() {
        assert_eq!(full(NEARLY - 1, NEARLY_PATHS - 1), None);
        let said = full(NEARLY + (1 << 28), 12).unwrap();
        assert!(said.contains("1.7 GB of 2, 0 thousand"), "{said}");
        let said = full(1 << 20, NEARLY_PATHS).unwrap();
        assert!(
            said.contains("0.0 GB of 2, 90 thousand files of 120"),
            "{said}"
        );
    }

    #[test]
    fn a_large_home_is_looked_at_less_often() {
        assert_eq!(rest(500, 0), 1000);
        assert_eq!(rest(100_000, 0), 5000);
        assert_eq!(rest(10, 1 << 30), REST_MOST);
    }
}
