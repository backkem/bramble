//! Byte-level helpers: a bounds-checked reader, fixed-width big-endian integers, hashing.
//!
//! Copied in small from `bramble-membership` and `bramble-gossip`, whose helpers are private:
//! every integer that reaches bytes has a fixed width, so encodings are canonical by
//! construction and identical on 32- and 64-bit targets.

use alloc::vec::Vec;

use sha2::{Digest as _, Sha256};

/// Bytes that are not a valid encoding. Messages that fail to decode are dropped and stored
/// entries that fail are forgotten, so the reason is not kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Malformed;

/// Domain-separation prefixes: ASCII followed by one zero byte, so none is a prefix of another.
pub(crate) const KEY_HASH: &[u8] = b"bramble-state key\0";
pub(crate) const ENTRY_HASH: &[u8] = b"bramble-state entry\0";

/// SHA-256 over a domain prefix and `bytes`.
pub(crate) fn hash(domain: &[u8], bytes: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(domain);
    h.update(bytes);
    h.finalize().into()
}

/// Reads a byte slice front to back. Every read is bounds-checked.
pub(crate) struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    /// How many bytes have been read.
    pub(crate) fn pos(&self) -> usize {
        self.pos
    }

    /// The bytes from `from` to the current position.
    pub(crate) fn since(&self, from: usize) -> &'a [u8] {
        self.bytes.get(from..self.pos).unwrap_or_default()
    }

    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8], Malformed> {
        let end = self.pos.checked_add(n).ok_or(Malformed)?;
        let head = self.bytes.get(self.pos..end).ok_or(Malformed)?;
        self.pos = end;
        Ok(head)
    }

    pub(crate) fn array<const N: usize>(&mut self) -> Result<[u8; N], Malformed> {
        self.take(N)?.try_into().map_err(|_| Malformed)
    }

    pub(crate) fn u8(&mut self) -> Result<u8, Malformed> {
        Ok(u8::from_be_bytes(self.array()?))
    }

    pub(crate) fn u16(&mut self) -> Result<u16, Malformed> {
        Ok(u16::from_be_bytes(self.array()?))
    }

    pub(crate) fn u64(&mut self) -> Result<u64, Malformed> {
        Ok(u64::from_be_bytes(self.array()?))
    }

    /// A presence byte: `0` for absent, `1` for present. Anything else is malformed, so that
    /// each value has one encoding.
    pub(crate) fn flag(&mut self) -> Result<bool, Malformed> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Malformed),
        }
    }

    /// Succeeds only if every byte was read.
    pub(crate) fn finish(self) -> Result<(), Malformed> {
        if self.pos == self.bytes.len() {
            Ok(())
        } else {
            Err(Malformed)
        }
    }
}

/// Appends `n` as a `u16`. Callers keep `n` within range (see each call); a value out of range
/// would be written as `u16::MAX`, which the receiving decoder rejects.
pub(crate) fn put_u16(out: &mut Vec<u8>, n: usize) {
    let n = u16::try_from(n).unwrap_or(u16::MAX);
    out.extend_from_slice(&n.to_be_bytes());
}

/// Writes bytes as lowercase hex.
pub(crate) fn write_hex(f: &mut core::fmt::Formatter<'_>, bytes: &[u8]) -> core::fmt::Result {
    for b in bytes {
        write!(f, "{b:02x}")?;
    }
    Ok(())
}
