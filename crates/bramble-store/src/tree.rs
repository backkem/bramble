//! Chunks and chunk lists: how an object of more than one chunk is cut and named (decision
//! 0072).
//!
//! An object is cut into **chunks** of [`CHUNK`] bytes, the last one shorter, each a file under
//! its own SHA-256. An object of at most one chunk is that one file. For a larger one the
//! chunks' hashes, in order, make a **chunk list**: 32 bytes each, nothing else, cut into list
//! files of at most [`FANOUT`] hashes (one chunk's worth), and their hashes into a list above,
//! until one list file is left: the object's **root**. The cut is a function of the size alone.
//!
//! ```text
//!  level 2 (root)   [h(L1,0) h(L1,1)]                       one list file
//!  level 1          [h(c0) … h(c32767)]  [h(c32768) …]      list files of ≤ 32,768 hashes
//!  level 0          c0 c1 … (1 MiB each, the last shorter)  the chunks
//! ```

use alloc::vec::Vec;

use crate::ObjectHash;
use crate::codec::Malformed;

/// The size of a chunk: 1 MiB. An object of at most this many bytes is one chunk, its own
/// single file; a larger one is cut into chunks of exactly this size, the last one shorter.
pub const CHUNK: u32 = 1 << 20;

/// Hashes in one list file: one chunk's worth.
pub(crate) const FANOUT: usize = 32_768;

const HASH: usize = 32;

/// The number of files at each level of the tree of an object of `size` bytes, from the chunks
/// (level 0) to the root alone, with `fanout` hashes per list. Empty for an object of at most
/// one chunk (`chunk` bytes), which has no tree.
pub(crate) fn shape_with(size: u64, chunk: u32, fanout: usize) -> Vec<u64> {
    let chunk = u64::from(chunk);
    let fanout = u64::try_from(fanout).unwrap_or(u64::MAX).max(2);
    if size <= chunk || chunk == 0 {
        return Vec::new();
    }
    let mut n = size.div_ceil(chunk);
    let mut levels = alloc::vec![n];
    while n > 1 {
        n = n.div_ceil(fanout);
        levels.push(n);
    }
    levels
}

/// [`shape_with`] at the store's own chunk and list sizes.
#[cfg(test)]
fn shape(size: u64) -> Vec<u64> {
    shape_with(size, CHUNK, FANOUT)
}

/// An object's tree as far as this box knows it: its size and shape, the root, and the hashes
/// of the files at each level that have been read so far, in order. A level is known from the
/// start as its lists above are read; the chunks (level 0) are the last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Tree {
    size: u64,
    chunk: u32,
    fanout: usize,
    shape: Vec<u64>,
    /// `levels[k]`: the hashes of the files at level `k` read so far; the top is the root alone.
    levels: Vec<Vec<ObjectHash>>,
}

impl Tree {
    /// The tree of an object of `size` bytes whose root is `root`, nothing below it known yet.
    /// `None` for an object of at most one chunk.
    pub(crate) fn new(size: u64, root: ObjectHash) -> Option<Self> {
        Self::new_with(size, root, CHUNK, FANOUT)
    }

    pub(crate) fn new_with(size: u64, root: ObjectHash, chunk: u32, fanout: usize) -> Option<Self> {
        let shape = shape_with(size, chunk, fanout);
        if shape.is_empty() {
            return None;
        }
        let mut levels: Vec<Vec<ObjectHash>> = shape.iter().map(|_| Vec::new()).collect();
        if let Some(top) = levels.last_mut() {
            top.push(root);
        }
        Some(Self {
            size,
            chunk,
            fanout,
            shape,
            levels,
        })
    }

    /// The tree of an object whose chunks' hashes are `chunks`, in order, and the bytes of each
    /// of its list files, from the lowest level up, the root last.
    pub(crate) fn build(size: u64, chunks: Vec<ObjectHash>) -> (Self, Vec<(ObjectHash, Vec<u8>)>) {
        Self::build_with(size, chunks, CHUNK, FANOUT)
    }

    pub(crate) fn build_with(
        size: u64,
        chunks: Vec<ObjectHash>,
        chunk: u32,
        fanout: usize,
    ) -> (Self, Vec<(ObjectHash, Vec<u8>)>) {
        let shape = shape_with(size, chunk, fanout);
        let mut lists = Vec::new();
        let mut levels = alloc::vec![chunks];
        while levels.last().is_some_and(|l| l.len() > 1) {
            let below = levels.last().map(Vec::as_slice).unwrap_or_default();
            let mut level = Vec::new();
            for group in below.chunks(fanout.max(2)) {
                let bytes = encode_list(group);
                let hash = ObjectHash::of(&bytes);
                level.push(hash);
                lists.push((hash, bytes));
            }
            levels.push(level);
        }
        (
            Self {
                size,
                chunk,
                fanout,
                shape,
                levels,
            },
            lists,
        )
    }

    /// The root: the one list file at the top.
    pub(crate) fn root(&self) -> ObjectHash {
        self.levels
            .last()
            .and_then(|l| l.first())
            .copied()
            .unwrap_or(ObjectHash::from_bytes([0; 32]))
    }

    /// The top level's index.
    pub(crate) fn top(&self) -> usize {
        self.shape.len().saturating_sub(1)
    }

    /// How many files level `level` has once whole.
    pub(crate) fn count(&self, level: usize) -> u64 {
        self.shape.get(level).copied().unwrap_or(0)
    }

    /// The hash of file `i` of level `level`, if it is known yet.
    pub(crate) fn file(&self, level: usize, i: u64) -> Option<ObjectHash> {
        let i = usize::try_from(i).ok()?;
        self.levels.get(level)?.get(i).copied()
    }

    /// How many files of level `level` are known.
    pub(crate) fn known(&self, level: usize) -> u64 {
        self.levels
            .get(level)
            .map_or(0, |l| u64::try_from(l.len()).unwrap_or(u64::MAX))
    }

    /// The length of file `i` of level `level`: a chunk's bytes, or a list's 32 per hash.
    pub(crate) fn len(&self, level: usize, i: u64) -> u32 {
        if level == 0 {
            let chunk = u64::from(self.chunk);
            let start = i.saturating_mul(chunk);
            let len = self.size.saturating_sub(start).min(chunk);
            return u32::try_from(len).unwrap_or(0);
        }
        let below = self.count(level.saturating_sub(1));
        let fanout = u64::try_from(self.fanout).unwrap_or(u64::MAX);
        let start = i.saturating_mul(fanout);
        let hashes = below.saturating_sub(start).min(fanout);
        u32::try_from(hashes.saturating_mul(32)).unwrap_or(0)
    }

    /// Takes the bytes of list `i` of level `level` (at least 1), which must be the next list of
    /// its level not read yet, and of its length: its hashes become the next files of the level
    /// below. The caller has checked the bytes against the list's hash.
    pub(crate) fn take_list(
        &mut self,
        level: usize,
        i: u64,
        bytes: &[u8],
    ) -> Result<(), Malformed> {
        if level == 0 || level > self.top() {
            return Err(Malformed);
        }
        let fanout = u64::try_from(self.fanout).unwrap_or(u64::MAX);
        if self.known(level.saturating_sub(1)) != i.saturating_mul(fanout)
            || i >= self.known(level)
            || u64::try_from(bytes.len()).ok() != Some(u64::from(self.len(level, i)))
        {
            return Err(Malformed);
        }
        let below = self
            .levels
            .get_mut(level.saturating_sub(1))
            .ok_or(Malformed)?;
        let (hashes, rest) = bytes.as_chunks::<HASH>();
        if !rest.is_empty() {
            return Err(Malformed);
        }
        below.extend(hashes.iter().map(|h| ObjectHash::from_bytes(*h)));
        Ok(())
    }

    /// Whether every level is known: every chunk's hash.
    pub(crate) fn is_known(&self) -> bool {
        (0..self.shape.len()).all(|k| self.known(k) == self.count(k))
    }

    /// Every file of the tree once known, each once, with its length: lists and chunks.
    pub(crate) fn files(&self) -> alloc::collections::BTreeMap<ObjectHash, u32> {
        let mut out = alloc::collections::BTreeMap::new();
        for (k, level) in self.levels.iter().enumerate() {
            for (i, hash) in level.iter().enumerate() {
                let i = u64::try_from(i).unwrap_or(u64::MAX);
                out.entry(*hash).or_insert_with(|| self.len(k, i));
            }
        }
        out
    }

    /// The hashes of the chunks, in order, as far as they are known.
    #[cfg(test)]
    fn chunks(&self) -> &[ObjectHash] {
        self.levels.first().map(Vec::as_slice).unwrap_or_default()
    }
}

/// A list file's bytes: the hashes, 32 bytes each, in order.
pub(crate) fn encode_list(hashes: &[ObjectHash]) -> Vec<u8> {
    let mut out = Vec::with_capacity(hashes.len().saturating_mul(HASH));
    for h in hashes {
        out.extend_from_slice(h.as_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunks_of(bytes: &[u8], chunk: usize) -> Vec<ObjectHash> {
        bytes.chunks(chunk).map(ObjectHash::of).collect()
    }

    #[test]
    fn shapes() {
        assert!(shape(0).is_empty());
        assert!(shape(u64::from(CHUNK)).is_empty());
        assert_eq!(shape(u64::from(CHUNK) + 1), [2, 1]);
        assert_eq!(shape(64 << 20), [64, 1]);
        assert_eq!(shape(32 << 30), [32_768, 1]);
        assert_eq!(shape((32 << 30) + 1), [32_769, 2, 1]);
        // A u64 size has at most three list levels above the chunks.
        assert_eq!(shape(u64::MAX).len(), 4);
    }

    #[test]
    fn a_built_tree_is_read_back_from_its_root() {
        // Small chunks and lists, so that three list levels fit a test: 4-byte chunks, 2 per list.
        for size in 5..200u64 {
            let bytes: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
            let chunks = chunks_of(&bytes, 4);
            let (built, lists) = Tree::build_with(size, chunks.clone(), 4, 2);
            assert!(built.is_known());
            let mut tree = Tree::new_with(size, built.root(), 4, 2).unwrap();
            let by_hash: alloc::collections::BTreeMap<_, _> = lists.into_iter().collect();
            for level in (1..=tree.top()).rev() {
                for i in 0..tree.count(level) {
                    let hash = tree.file(level, i).unwrap();
                    let list = &by_hash[&hash];
                    assert_eq!(list.len() as u32, tree.len(level, i));
                    tree.take_list(level, i, list).unwrap();
                }
            }
            assert!(tree.is_known());
            assert_eq!(tree.chunks(), chunks.as_slice());
            assert_eq!(tree, built);
            for (i, c) in bytes.chunks(4).enumerate() {
                assert_eq!(tree.len(0, i as u64) as usize, c.len());
            }
        }
    }

    #[test]
    fn a_list_out_of_order_or_of_the_wrong_length_is_refused() {
        let bytes = [7u8; 40];
        let (built, lists) = Tree::build_with(40, chunks_of(&bytes, 4), 4, 2);
        let mut tree = Tree::new_with(40, built.root(), 4, 2).unwrap();
        let root = &lists.last().unwrap().1;
        assert!(tree.take_list(tree.top(), 0, &root[1..]).is_err());
        assert!(tree.take_list(1, 0, &lists[0].1).is_err());
        tree.take_list(tree.top(), 0, root).unwrap();
        assert!(tree.take_list(tree.top(), 0, root).is_err());
    }
}
