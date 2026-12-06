//! Byte-level helpers shared by the encodings: a bounds-checked reader, fixed-width
//! big-endian integers, domain-separated hashing and hex for display.
//!
//! Every integer that reaches bytes has a fixed width (`u8`, `u16` or `u32`, big-endian), so
//! the encodings are canonical by construction and identical on 32- and 64-bit targets.

use alloc::vec::Vec;
use core::fmt;

use sha2::{Digest as _, Sha256};

use crate::Error;

/// The only format version this crate reads and writes, for grants, invites and grant sets.
pub(crate) const VERSION: u8 = 1;

/// Domain-separation prefixes. Each is ASCII followed by one zero byte, so none is a prefix
/// of another.
pub(crate) const GRANT_SIGNATURE: &[u8] = b"bramble-membership grant signature\0";
pub(crate) const GRANT_ID: &[u8] = b"bramble-membership grant id\0";
pub(crate) const INVITE_SIGNATURE: &[u8] = b"bramble-membership invite signature\0";
pub(crate) const SET_DIGEST: &[u8] = b"bramble-membership grant set digest\0";
pub(crate) const LINK_PROOF: &[u8] = b"bramble-membership link proof\0";
pub(crate) const OWNER_REQUEST: &[u8] = b"bramble-membership owner request\0";
pub(crate) const LEAVING: &[u8] = b"bramble-membership leaving\0";
pub(crate) const INCARNATION: &[u8] = b"bramble-membership incarnation\0";

/// Reads a byte slice front to back. Every read is bounds-checked and returns
/// [`Error::Truncated`] instead of panicking.
pub(crate) struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self.pos.checked_add(n).ok_or(Error::Truncated)?;
        let head = self.bytes.get(self.pos..end).ok_or(Error::Truncated)?;
        self.pos = end;
        Ok(head)
    }

    pub(crate) fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        self.take(N)?.try_into().map_err(|_| Error::Truncated)
    }

    pub(crate) fn u8(&mut self) -> Result<u8, Error> {
        Ok(u8::from_be_bytes(self.array()?))
    }

    pub(crate) fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_be_bytes(self.array()?))
    }

    pub(crate) fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_be_bytes(self.array()?))
    }

    /// A slice whose length is given by a preceding `u16`.
    pub(crate) fn bytes_u16(&mut self) -> Result<&'a [u8], Error> {
        let len = self.u16()?;
        self.take(usize::from(len))
    }

    /// A slice whose length is given by a preceding `u32`.
    pub(crate) fn bytes_u32(&mut self) -> Result<&'a [u8], Error> {
        let len = usize::try_from(self.u32()?).map_err(|_| Error::TooLarge)?;
        self.take(len)
    }

    /// Everything read so far.
    pub(crate) fn consumed(&self) -> &'a [u8] {
        self.bytes.get(..self.pos).unwrap_or_default()
    }

    /// Succeeds only if every byte was read.
    pub(crate) fn finish(self) -> Result<(), Error> {
        if self.pos == self.bytes.len() {
            Ok(())
        } else {
            Err(Error::TrailingBytes)
        }
    }
}

pub(crate) fn put_u16(out: &mut Vec<u8>, n: usize) -> Result<(), Error> {
    let n = u16::try_from(n).map_err(|_| Error::TooLarge)?;
    out.extend_from_slice(&n.to_be_bytes());
    Ok(())
}

pub(crate) fn put_u32(out: &mut Vec<u8>, n: usize) -> Result<(), Error> {
    let n = u32::try_from(n).map_err(|_| Error::TooLarge)?;
    out.extend_from_slice(&n.to_be_bytes());
    Ok(())
}

/// SHA-256 over the concatenation of `parts`.
pub(crate) fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

/// Lowercase hex, two digits per byte.
pub(crate) fn write_hex(f: &mut fmt::Formatter<'_>, bytes: &[u8]) -> fmt::Result {
    for byte in bytes {
        write!(f, "{byte:02x}")?;
    }
    Ok(())
}
