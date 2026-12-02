//! Byte-level helpers: a bounds-checked reader and fixed-width big-endian integers.
//!
//! Copied in small from `bramble-membership`, whose helpers are private: every integer that
//! reaches bytes has a fixed width, so encodings are canonical by construction and identical
//! on 32- and 64-bit targets.

use alloc::vec::Vec;

/// Bytes that are not a valid encoding. Messages that fail to decode are dropped, so the
/// reason is not kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Malformed;

impl From<bramble_membership::Error> for Malformed {
    fn from(_: bramble_membership::Error) -> Self {
        Self
    }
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

    pub(crate) fn u32(&mut self) -> Result<u32, Malformed> {
        Ok(u32::from_be_bytes(self.array()?))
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

    /// A slice whose length is given by a preceding `u16`.
    pub(crate) fn bytes_u16(&mut self) -> Result<&'a [u8], Malformed> {
        let len = self.u16()?;
        self.take(usize::from(len))
    }

    /// A slice whose length is given by a preceding `u32`.
    pub(crate) fn bytes_u32(&mut self) -> Result<&'a [u8], Malformed> {
        let len = usize::try_from(self.u32()?).map_err(|_| Malformed)?;
        self.take(len)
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

/// Appends `n` as a `u32`, under the same rule as [`put_u16`].
pub(crate) fn put_u32(out: &mut Vec<u8>, n: usize) {
    let n = u32::try_from(n).unwrap_or(u32::MAX);
    out.extend_from_slice(&n.to_be_bytes());
}
