//! Messages on a link's store channel, and their encoding.
//!
//! Every message starts with a version byte and a kind byte, then a `u16` count of at least one
//! item. Integers are fixed-width big-endian, and decoding is strict: one valid encoding per
//! message, no trailing bytes, nothing longer than [`MAX_MESSAGE`].

use alloc::vec::Vec;

use crate::ObjectHash;
use crate::codec::{Malformed, Reader, put_u16, put_u32};

/// The only message format version this crate reads and writes.
pub(crate) const VERSION: u8 = 1;

/// The largest message, in bytes, that a node sends or accepts.
pub(crate) const MAX_MESSAGE: usize = 65_536;

/// The most object bytes one data item carries.
pub(crate) const PIECE: u32 = 32_768;

const OFFER: u8 = 1;
const STATUS: u8 = 2;
const FETCH: u8 = 3;
const DATA: u8 = 4;
const REFUSALS: u8 = 5;

/// Version, kind and count.
pub(crate) const HEADER: usize = 4;
/// The bytes of an offer item: a hash.
pub(crate) const OFFER_ITEM: usize = 32;
/// The bytes of a status item: hash and flag.
pub(crate) const STATUS_ITEM: usize = 33;
/// The fixed bytes of a data item: hash, offset, flag, and the length of present bytes.
pub(crate) const DATA_ITEM: usize = 41;

/// One piece asked for: `len` bytes of `hash` from `offset`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Want {
    pub(crate) hash: ObjectHash,
    pub(crate) offset: u32,
    pub(crate) len: u32,
}

/// The cost of a piece in the answer to a fetch: its bytes and the item around them.
pub(crate) fn answer_cost(len: u32) -> usize {
    usize::try_from(len)
        .unwrap_or(usize::MAX)
        .saturating_add(DATA_ITEM)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Message {
    /// "I hold these objects, durably. Which of them do you hold?" Strictly ascending.
    Offer(Vec<ObjectHash>),
    /// For each object, whether the sender holds it durably. Strictly ascending. The answer to
    /// an offer, and sent unasked when the sender takes a copy that someone offered.
    Status(Vec<(ObjectHash, bool)>),
    /// Pieces asked for, in order. Their answer fits one message.
    Fetch(Vec<Want>),
    /// The answer to one fetch: per piece, in order, its bytes or `None` (not held).
    Data(Vec<(ObjectHash, u32, Option<Vec<u8>>)>),
    /// For each object, whether the sender refuses it for room (decision 0072), or withdraws
    /// its refusal. Strictly ascending; the shape of a status.
    Refusals(Vec<(ObjectHash, bool)>),
}

pub(crate) fn offer(hashes: &[ObjectHash]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER.saturating_add(hashes.len().saturating_mul(32)));
    out.push(VERSION);
    out.push(OFFER);
    put_u16(&mut out, hashes.len());
    for h in hashes {
        out.extend_from_slice(h.as_bytes());
    }
    out
}

pub(crate) fn status(items: &[(ObjectHash, bool)]) -> Vec<u8> {
    flags(STATUS, items)
}

pub(crate) fn refusals(items: &[(ObjectHash, bool)]) -> Vec<u8> {
    flags(REFUSALS, items)
}

/// A status or a refusals message: hashes, each with a flag.
fn flags(kind: u8, items: &[(ObjectHash, bool)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER.saturating_add(items.len().saturating_mul(33)));
    out.push(VERSION);
    out.push(kind);
    put_u16(&mut out, items.len());
    for (h, held) in items {
        out.extend_from_slice(h.as_bytes());
        out.push(u8::from(*held));
    }
    out
}

pub(crate) fn fetch(wants: &[Want]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER.saturating_add(wants.len().saturating_mul(40)));
    out.push(VERSION);
    out.push(FETCH);
    put_u16(&mut out, wants.len());
    for w in wants {
        out.extend_from_slice(w.hash.as_bytes());
        out.extend_from_slice(&w.offset.to_be_bytes());
        out.extend_from_slice(&w.len.to_be_bytes());
    }
    out
}

pub(crate) fn data(items: &[(ObjectHash, u32, Option<Vec<u8>>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(VERSION);
    out.push(DATA);
    put_u16(&mut out, items.len());
    for (h, offset, bytes) in items {
        out.extend_from_slice(h.as_bytes());
        out.extend_from_slice(&offset.to_be_bytes());
        match bytes {
            None => out.push(0),
            Some(b) => {
                out.push(1);
                put_u32(&mut out, b.len());
                out.extend_from_slice(b);
            }
        }
    }
    out
}

impl Message {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, Malformed> {
        if bytes.len() > MAX_MESSAGE {
            return Err(Malformed);
        }
        let mut r = Reader::new(bytes);
        if r.u8()? != VERSION {
            return Err(Malformed);
        }
        let kind = r.u8()?;
        let count = r.u16()?;
        if count == 0 {
            return Err(Malformed);
        }
        let message = match kind {
            OFFER => {
                let mut hashes: Vec<ObjectHash> = Vec::new();
                for _ in 0..count {
                    let h = ObjectHash::from_bytes(r.array()?);
                    if hashes.last().is_some_and(|l| *l >= h) {
                        return Err(Malformed);
                    }
                    hashes.push(h);
                }
                Self::Offer(hashes)
            }
            STATUS | REFUSALS => {
                let mut items: Vec<(ObjectHash, bool)> = Vec::new();
                for _ in 0..count {
                    let h = ObjectHash::from_bytes(r.array()?);
                    let held = r.flag()?;
                    if items.last().is_some_and(|(l, _)| *l >= h) {
                        return Err(Malformed);
                    }
                    items.push((h, held));
                }
                if kind == STATUS {
                    Self::Status(items)
                } else {
                    Self::Refusals(items)
                }
            }
            FETCH => {
                let mut wants = Vec::new();
                let mut cost = HEADER;
                for _ in 0..count {
                    let hash = ObjectHash::from_bytes(r.array()?);
                    let offset = r.u32()?;
                    let len = r.u32()?;
                    if len == 0 || len > PIECE {
                        return Err(Malformed);
                    }
                    cost = cost.saturating_add(answer_cost(len));
                    wants.push(Want { hash, offset, len });
                }
                // The answer must fit one message.
                if cost > MAX_MESSAGE {
                    return Err(Malformed);
                }
                Self::Fetch(wants)
            }
            DATA => {
                let mut items = Vec::new();
                for _ in 0..count {
                    let hash = ObjectHash::from_bytes(r.array()?);
                    let offset = r.u32()?;
                    let bytes = if r.flag()? {
                        let len = r.u32()?;
                        if len == 0 || len > PIECE {
                            return Err(Malformed);
                        }
                        let len = usize::try_from(len).map_err(|_| Malformed)?;
                        Some(r.take(len)?.to_vec())
                    } else {
                        None
                    };
                    items.push((hash, offset, bytes));
                }
                Self::Data(items)
            }
            _ => return Err(Malformed),
        };
        r.finish()?;
        Ok(message)
    }
}

// The answer to a fetch of one whole piece fits one message, with room to spare.
const _: () = assert!(HEADER + DATA_ITEM + PIECE as usize <= MAX_MESSAGE);
