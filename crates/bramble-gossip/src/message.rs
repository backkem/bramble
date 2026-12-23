//! Version 3's messages (decision 0081, section 2, "Messages"): what two nodes say to each other
//! when the access core's records are what they carry, and its encoding.
//!
//! Every message starts with version `3` and a kind byte. Integers are fixed-width big-endian,
//! lists carry a `u16` count, and decoding is strict: one valid encoding per message, no trailing
//! bytes, nothing longer than [`MAX_MESSAGE`].

use alloc::vec::Vec;

use crate::codec::{Malformed, Reader, put_u16};

/// This version's byte.
pub(crate) const VERSION: u8 = 3;

/// The largest message, in bytes, that a node sends or accepts.
pub(crate) const MAX_MESSAGE: usize = 65_536;

/// The largest record (`spec/records.md`, section 1).
pub(crate) const MAX_RECORD: usize = 16_384;

const HELLO: u8 = 1;
const DIGEST: u8 = 2;
const RANGES: u8 = 3;
const RECORDS: u8 = 4;
const HEARTBEAT: u8 = 5;
const JOIN: u8 = 6;
const REFUSED: u8 = 7;
const LEAVING: u8 = 8;
const INCARNATION: u8 = 9;
const WANT: u8 = 10;

/// The fixed part of a `records` message: version, kind and count.
pub(crate) const RECORDS_HEADER: usize = 4;

/// The fixed part of a `want` message, and the most ids one holds.
const WANT_HEADER: usize = 4;
pub(crate) const MAX_WANT: usize = (MAX_MESSAGE - WANT_HEADER) / 32;

/// One entry of a heartbeat: a node's beat, and how many ms before the heartbeat was made it
/// rose, by the sender's clock ([`TOO_OLD`](crate::time::TOO_OLD) for "too old to tell").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Beat {
    /// The bytes of the node's id, as sent. Decoding does not check them: a node does, before
    /// it acts on the message, against the members its core counts.
    pub(crate) node: [u8; 32],
    pub(crate) incarnation: u64,
    pub(crate) counter: u64,
    pub(crate) age: u32,
}

/// A member's signed statement about its own incarnation: that it runs in it (a signed
/// incarnation, decision 0065), or that it leaves it (a word of leaving, decision 0063). Its id,
/// the incarnation, and its signature over the mesh, the id and the incarnation, each kind under
/// its own domain; the access core checks it (`Core::said`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Statement {
    /// The bytes of the node's id, as sent. Decoding does not check them: the core does.
    pub(crate) node: [u8; 32],
    pub(crate) incarnation: u64,
    pub(crate) signature: [u8; 64],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Message {
    /// The first message on a link, in both directions, and again whenever the sender's mesh
    /// changes: the mesh it is in or is joining, and its record set's digest. A digest without
    /// a mesh is rejected.
    Hello {
        mesh: Option<[u8; 32]>,
        digest: Option<[u8; 32]>,
    },
    /// The sender's record set changed, or answers a digest unequal to its own: its digest now.
    Digest([u8; 32]),
    /// A message of the reconciliation (`spec/records.md`, section 5, "The bytes"), whole: the
    /// core reads and checks it. Not empty.
    Ranges(Vec<u8>),
    /// Records, as received, in canonical order (parents first). At least one, none empty or
    /// longer than a record may be.
    Records(Vec<Vec<u8>>),
    /// The sender's digest and its heartbeat vector, ascending by node.
    Heartbeat { digest: [u8; 32], beats: Vec<Beat> },
    /// An invite record (kind 13), presented by a node that wants to be admitted. The receiver
    /// opens it under its mesh.
    Join(Vec<u8>),
    /// A join refused, or (`3`) a hello naming another mesh: the core's code, `1` to `6`.
    Refused(u8),
    /// A member's word that it is leaving, signed over the mesh id.
    Leaving(Statement),
    /// A member's signed incarnation, signed over the mesh id.
    Incarnation(Statement),
    /// Record ids, strictly ascending, at least one: "give me these".
    Want(Vec<[u8; 32]>),
}

impl Message {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut out = alloc::vec![VERSION];
        match self {
            Self::Hello { mesh, digest } => {
                out.push(HELLO);
                put_option(&mut out, mesh.as_ref());
                put_option(&mut out, digest.as_ref());
            }
            Self::Digest(digest) => {
                out.push(DIGEST);
                out.extend_from_slice(digest);
            }
            Self::Ranges(bytes) => {
                out.push(RANGES);
                out.extend_from_slice(bytes);
            }
            Self::Records(records) => {
                out.push(RECORDS);
                // The sender fills a `records` message only up to `MAX_MESSAGE` bytes
                // (`split_records`), so its count and each length fit a `u16`.
                put_u16(&mut out, records.len());
                for record in records {
                    put_u16(&mut out, record.len());
                    out.extend_from_slice(record);
                }
            }
            Self::Heartbeat { digest, beats } => {
                out.push(HEARTBEAT);
                out.extend_from_slice(digest);
                // One beat per member at most; a sender names no more than fit.
                put_u16(&mut out, beats.len());
                for beat in beats {
                    out.extend_from_slice(&beat.node);
                    out.extend_from_slice(&beat.incarnation.to_be_bytes());
                    out.extend_from_slice(&beat.counter.to_be_bytes());
                    out.extend_from_slice(&beat.age.to_be_bytes());
                }
            }
            Self::Join(record) => {
                out.push(JOIN);
                put_u16(&mut out, record.len());
                out.extend_from_slice(record);
            }
            Self::Refused(code) => {
                out.push(REFUSED);
                out.push(*code);
            }
            Self::Leaving(s) | Self::Incarnation(s) => {
                out.push(if matches!(self, Self::Leaving(_)) {
                    LEAVING
                } else {
                    INCARNATION
                });
                out.extend_from_slice(&s.node);
                out.extend_from_slice(&s.incarnation.to_be_bytes());
                out.extend_from_slice(&s.signature);
            }
            Self::Want(ids) => {
                out.push(WANT);
                // At most `MAX_WANT` ids: the sender cuts the list.
                put_u16(&mut out, ids.len());
                for id in ids {
                    out.extend_from_slice(id);
                }
            }
        }
        out
    }

    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, Malformed> {
        if bytes.len() > MAX_MESSAGE {
            return Err(Malformed);
        }
        let mut r = Reader::new(bytes);
        if r.u8()? != VERSION {
            return Err(Malformed);
        }
        let message = match r.u8()? {
            HELLO => {
                let mesh = option(&mut r)?;
                let digest = option(&mut r)?;
                if mesh.is_none() && digest.is_some() {
                    return Err(Malformed);
                }
                Self::Hello { mesh, digest }
            }
            DIGEST => Self::Digest(r.array()?),
            RANGES => {
                let rest = r.rest();
                if rest.is_empty() {
                    return Err(Malformed);
                }
                Self::Ranges(rest.to_vec())
            }
            RECORDS => {
                let count = r.u16()?;
                if count == 0 {
                    return Err(Malformed);
                }
                let mut records = Vec::new();
                for _ in 0..count {
                    let record = r.bytes_u16()?;
                    if record.is_empty() || record.len() > MAX_RECORD {
                        return Err(Malformed);
                    }
                    records.push(record.to_vec());
                }
                Self::Records(records)
            }
            HEARTBEAT => {
                let digest = r.array()?;
                let count = r.u16()?;
                let mut beats: Vec<Beat> = Vec::new();
                for _ in 0..count {
                    let node: [u8; 32] = r.array()?;
                    if beats.last().is_some_and(|last| last.node >= node) {
                        return Err(Malformed);
                    }
                    beats.push(Beat {
                        node,
                        incarnation: r.u64()?,
                        counter: r.u64()?,
                        age: r.u32()?,
                    });
                }
                Self::Heartbeat { digest, beats }
            }
            JOIN => {
                let record = r.bytes_u16()?;
                if record.is_empty() || record.len() > MAX_RECORD {
                    return Err(Malformed);
                }
                Self::Join(record.to_vec())
            }
            REFUSED => {
                let code = r.u8()?;
                if !(1..=6).contains(&code) {
                    return Err(Malformed);
                }
                Self::Refused(code)
            }
            LEAVING => Self::Leaving(statement(&mut r)?),
            INCARNATION => Self::Incarnation(statement(&mut r)?),
            WANT => {
                let count = r.u16()?;
                if count == 0 {
                    return Err(Malformed);
                }
                let mut ids: Vec<[u8; 32]> = Vec::new();
                for _ in 0..count {
                    let id: [u8; 32] = r.array()?;
                    if ids.last().is_some_and(|last| *last >= id) {
                        return Err(Malformed);
                    }
                    ids.push(id);
                }
                Self::Want(ids)
            }
            _ => return Err(Malformed),
        };
        r.finish()?;
        Ok(message)
    }
}

/// Whether `bytes` are a hello of version 2: what a peer of the older membership says first
/// (decision 0081, "Two versions").
pub(crate) fn is_older_hello(bytes: &[u8]) -> bool {
    bytes.first() == Some(&2) && bytes.get(1) == Some(&HELLO)
}

/// `records` in canonical order, cut into `records` messages of at most [`MAX_MESSAGE`] bytes,
/// the order kept across them. A record that could not go in any message (longer than a record
/// may be) is left out.
pub(crate) fn split_records(records: &[&[u8]]) -> Vec<Message> {
    let mut messages = Vec::new();
    let mut current: Vec<Vec<u8>> = Vec::new();
    let mut size = RECORDS_HEADER;
    for record in records {
        if record.is_empty() || record.len() > MAX_RECORD {
            continue;
        }
        let len = record.len().saturating_add(2);
        if size.saturating_add(len) > MAX_MESSAGE || current.len() >= usize::from(u16::MAX) {
            messages.push(Message::Records(core::mem::take(&mut current)));
            size = RECORDS_HEADER;
        }
        size = size.saturating_add(len);
        current.push(record.to_vec());
    }
    if !current.is_empty() {
        messages.push(Message::Records(current));
    }
    messages
}

/// `ids`, ascending, cut into `want` messages of at most [`MAX_WANT`] ids.
pub(crate) fn split_want(ids: &[[u8; 32]]) -> Vec<Message> {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    ids.chunks(MAX_WANT)
        .map(|c| Message::Want(c.to_vec()))
        .collect()
}

fn statement(r: &mut Reader<'_>) -> Result<Statement, Malformed> {
    Ok(Statement {
        node: r.array()?,
        incarnation: r.u64()?,
        signature: r.array()?,
    })
}

fn put_option(out: &mut Vec<u8>, value: Option<&[u8; 32]>) {
    match value {
        None => out.push(0),
        Some(bytes) => {
            out.push(1);
            out.extend_from_slice(bytes);
        }
    }
}

fn option(r: &mut Reader<'_>) -> Result<Option<[u8; 32]>, Malformed> {
    if r.flag()? {
        Ok(Some(r.array()?))
    } else {
        Ok(None)
    }
}
