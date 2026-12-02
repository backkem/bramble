//! The tree repair walks: branches of the key-hash space, and their digests.
//!
//! A **branch** is the set of key hashes that start with given nibbles (half-bytes): the root
//! has none, each branch has sixteen children, and a branch of depth 64 is one key hash. A
//! branch's digest is the XOR of the entry hashes of the entries in it, and its count is how
//! many there are. XOR makes a digest independent of how the branch is cut, and lets a node
//! keep the digests of the top levels up to date in constant time per change.

use alloc::vec::Vec;

use crate::codec::{Malformed, Reader};

/// The deepest branch: one nibble per half-byte of a 32-byte key hash.
pub(crate) const MAX_DEPTH: u8 = 64;

/// A branch of the key-hash space.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Branch {
    depth: u8,
    /// The first `depth` nibbles; every bit after them is zero.
    prefix: [u8; 32],
}

/// The nibble of `hash` at `depth` (0 is the high half of the first byte).
pub(crate) fn nibble(hash: &[u8; 32], depth: u8) -> u8 {
    let byte = hash.get(usize::from(depth / 2)).copied().unwrap_or(0);
    if depth.is_multiple_of(2) {
        byte >> 4
    } else {
        byte & 0x0f
    }
}

impl Branch {
    pub(crate) const ROOT: Self = Self {
        depth: 0,
        prefix: [0; 32],
    };

    pub(crate) const fn depth(&self) -> u8 {
        self.depth
    }

    /// Child `n` (0 to 15), or `None` for a branch of the greatest depth.
    pub(crate) fn child(&self, n: u8) -> Option<Self> {
        if self.depth >= MAX_DEPTH || n > 0x0f {
            return None;
        }
        let mut prefix = self.prefix;
        let i = usize::from(self.depth / 2);
        let byte = prefix.get_mut(i)?;
        if self.depth.is_multiple_of(2) {
            *byte |= n << 4;
        } else {
            *byte |= n;
        }
        Some(Self {
            depth: self.depth.saturating_add(1),
            prefix,
        })
    }

    /// The lowest and highest key hash in the branch.
    pub(crate) fn range(&self) -> ([u8; 32], [u8; 32]) {
        let mut hi = self.prefix;
        for (i, byte) in hi.iter_mut().enumerate() {
            let first = i.saturating_mul(2);
            let d = usize::from(self.depth);
            if first >= d {
                *byte = 0xff;
            } else if first.saturating_add(1) == d {
                *byte |= 0x0f;
            }
        }
        (self.prefix, hi)
    }

    /// The index of this branch among its level's branches, for depths 1 and 2.
    pub(crate) fn index(&self) -> usize {
        let first = usize::from(self.prefix.first().copied().unwrap_or(0));
        match self.depth {
            1 => first >> 4,
            _ => first,
        }
    }

    pub(crate) fn encoded_len(&self) -> usize {
        usize::from(self.depth).div_ceil(2).saturating_add(1)
    }

    /// Depth, then the prefix in `ceil(depth / 2)` bytes.
    pub(crate) fn encode(&self, out: &mut Vec<u8>) {
        out.push(self.depth);
        let n = usize::from(self.depth).div_ceil(2);
        out.extend_from_slice(self.prefix.get(..n).unwrap_or_default());
    }

    /// Strict: a depth of at most 64, and for an odd depth a zero low nibble in the last byte.
    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self, Malformed> {
        let depth = r.u8()?;
        if depth > MAX_DEPTH {
            return Err(Malformed);
        }
        let n = usize::from(depth).div_ceil(2);
        let bytes = r.take(n)?;
        if depth % 2 == 1 && bytes.last().is_some_and(|b| b & 0x0f != 0) {
            return Err(Malformed);
        }
        let mut prefix = [0u8; 32];
        prefix.get_mut(..n).ok_or(Malformed)?.copy_from_slice(bytes);
        Ok(Self { depth, prefix })
    }
}

/// The digest and count of a set of entries: the XOR of their entry hashes, and how many.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Acc {
    pub(crate) xor: [u8; 32],
    pub(crate) count: u64,
}

impl Acc {
    pub(crate) fn add(&mut self, hash: &[u8; 32]) {
        self.flip(hash);
        self.count = self.count.saturating_add(1);
    }

    pub(crate) fn remove(&mut self, hash: &[u8; 32]) {
        self.flip(hash);
        self.count = self.count.saturating_sub(1);
    }

    fn flip(&mut self, hash: &[u8; 32]) {
        for (a, b) in self.xor.iter_mut().zip(hash) {
            *a ^= b;
        }
    }

    /// The short digest a split item carries: the first 8 bytes.
    pub(crate) fn short(&self) -> [u8; 8] {
        let mut out = [0u8; 8];
        out.copy_from_slice(self.xor.get(..8).unwrap_or(&[0; 8]));
        out
    }
}
