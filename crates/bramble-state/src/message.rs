//! Messages on a link's state channel, and their encoding.
//!
//! Every message starts with a version byte and a kind byte. Integers are fixed-width
//! big-endian, lists carry a `u16` count, and decoding is strict: one valid encoding per
//! message, no trailing bytes, nothing longer than [`MAX_MESSAGE`].

use alloc::vec::Vec;

use crate::MapDigest;
use crate::codec::{Malformed, Reader, put_u16};
use crate::entry::Raw;
use crate::tree::{Branch, MAX_DEPTH};

/// The only message format version this crate reads and writes.
pub(crate) const VERSION: u8 = 1;

/// The largest message, in bytes, that a node sends or accepts.
pub(crate) const MAX_MESSAGE: usize = 65_536;

const ROOT: u8 = 1;
const PUSH: u8 = 2;
const ASK: u8 = 3;
const ANSWER: u8 = 4;

const SPLIT: u8 = 1;
const LEAF: u8 = 2;

/// The fixed part of a push and of an ask: version, kind, count.
pub(crate) const LIST_HEADER: usize = 4;
/// The fixed part of an answer: version, kind, digest, entry count, part count.
pub(crate) const ANSWER_HEADER: usize = 2 + 32 + 8 + 2;
/// The bytes of a summary: key hash, counter, writer.
pub(crate) const SUMMARY: usize = 32 + 8 + 32;
/// The bytes of a split part: form and bitmap.
pub(crate) const SPLIT_PART: usize = 3;
/// The fixed part of a leaf part: form, complete, count.
pub(crate) const LEAF_PART: usize = 4;

/// One entry the asker holds in a leaf branch: its key hash and version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Summary {
    pub(crate) key_hash: [u8; 32],
    pub(crate) counter: u64,
    pub(crate) writer: [u8; 32],
}

/// One branch the asker asks about, with what it holds there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    /// The asker holds several entries here: the short digest of each child it holds entries
    /// in (`None` for the others).
    Split {
        branch: Branch,
        children: [Option<[u8; 8]>; 16],
    },
    /// The asker holds few entries here: their summaries, ascending by key hash.
    Leaf {
        branch: Branch,
        summaries: Vec<Summary>,
    },
}

impl Item {
    pub(crate) fn branch(&self) -> Branch {
        match self {
            Self::Split { branch, .. } | Self::Leaf { branch, .. } => *branch,
        }
    }

    pub(crate) fn is_split(&self) -> bool {
        matches!(self, Self::Split { .. })
    }

    pub(crate) fn encoded_len(&self) -> usize {
        match self {
            Self::Split { branch, children } => branch
                .encoded_len()
                .saturating_add(1 + 2)
                .saturating_add(children.iter().flatten().count().saturating_mul(8)),
            Self::Leaf { branch, summaries } => branch
                .encoded_len()
                .saturating_add(1 + 2)
                .saturating_add(summaries.len().saturating_mul(SUMMARY)),
        }
    }
}

/// The answer to one item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// Bit `n` set: child `n` differs and the responder holds entries in it.
    Split(u16),
    /// Entries in the branch the asker lacks or holds an older version of; `complete` unless
    /// the message was cut.
    Leaf { complete: bool, entries: Vec<Raw> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Message {
    /// The sender's map digest and entry count, and whether it wants the receiver's root in
    /// reply (it has just begun to count the receiver as a member peer).
    Root {
        digest: MapDigest,
        count: u64,
        reply: bool,
    },
    /// Entries the sender just wrote.
    Push(Vec<Raw>),
    /// "Here is what I hold in these branches; tell me what differs."
    Ask(Vec<Item>),
    /// The one reply to an ask: the responder's root, and a part per item, in order, for the
    /// first items (all of them unless the message was cut).
    Answer {
        digest: MapDigest,
        count: u64,
        parts: Vec<Part>,
    },
}

/// Writes a root message.
pub(crate) fn root(digest: &MapDigest, count: u64, reply: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + 32 + 8 + 1);
    out.push(VERSION);
    out.push(ROOT);
    out.extend_from_slice(digest.as_bytes());
    out.extend_from_slice(&count.to_be_bytes());
    out.push(u8::from(reply));
    out
}

/// Writes a push of already encoded entries (at most `u16::MAX`, and the caller keeps the
/// message within [`MAX_MESSAGE`]).
pub(crate) fn push(entries: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(VERSION);
    out.push(PUSH);
    put_u16(&mut out, entries.len());
    for entry in entries {
        out.extend_from_slice(entry);
    }
    out
}

/// Writes an ask.
pub(crate) fn ask(items: &[Item]) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(VERSION);
    out.push(ASK);
    // The asker fills an ask only up to `MAX_MESSAGE` bytes.
    put_u16(&mut out, items.len());
    for item in items {
        match item {
            Item::Split { branch, children } => {
                branch.encode(&mut out);
                out.push(SPLIT);
                let mut bits = 0u16;
                for (n, child) in children.iter().enumerate() {
                    if child.is_some() {
                        bits |= 1 << n;
                    }
                }
                out.extend_from_slice(&bits.to_be_bytes());
                for child in children.iter().flatten() {
                    out.extend_from_slice(child);
                }
            }
            Item::Leaf { branch, summaries } => {
                branch.encode(&mut out);
                out.push(LEAF);
                put_u16(&mut out, summaries.len());
                for s in summaries {
                    out.extend_from_slice(&s.key_hash);
                    out.extend_from_slice(&s.counter.to_be_bytes());
                    out.extend_from_slice(&s.writer);
                }
            }
        }
    }
    out
}

/// An answer's parts as they are built: each leaf part's entries already encoded.
pub(crate) enum OutPart {
    Split(u16),
    Leaf {
        complete: bool,
        entries: Vec<Vec<u8>>,
    },
}

/// Writes an answer.
pub(crate) fn answer(digest: &MapDigest, count: u64, parts: &[OutPart]) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(VERSION);
    out.push(ANSWER);
    out.extend_from_slice(digest.as_bytes());
    out.extend_from_slice(&count.to_be_bytes());
    put_u16(&mut out, parts.len());
    for part in parts {
        match part {
            OutPart::Split(bits) => {
                out.push(SPLIT);
                out.extend_from_slice(&bits.to_be_bytes());
            }
            OutPart::Leaf { complete, entries } => {
                out.push(LEAF);
                out.push(u8::from(*complete));
                put_u16(&mut out, entries.len());
                for entry in entries {
                    out.extend_from_slice(entry);
                }
            }
        }
    }
    out
}

fn entries(r: &mut Reader<'_>) -> Result<Vec<Raw>, Malformed> {
    let count = r.u16()?;
    let mut out = Vec::new();
    for _ in 0..count {
        out.push(Raw::read(r)?);
    }
    Ok(out)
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
        let message = match r.u8()? {
            ROOT => Self::Root {
                digest: MapDigest::from_bytes(r.array()?),
                count: r.u64()?,
                reply: r.flag()?,
            },
            PUSH => Self::Push(entries(&mut r)?),
            ASK => {
                let count = r.u16()?;
                let mut items = Vec::new();
                for _ in 0..count {
                    let branch = Branch::read(&mut r)?;
                    let item = match r.u8()? {
                        SPLIT if branch.depth() < MAX_DEPTH => {
                            let bits = r.u16()?;
                            let mut children = [None; 16];
                            for (n, child) in children.iter_mut().enumerate() {
                                if bits & (1 << n) != 0 {
                                    *child = Some(r.array()?);
                                }
                            }
                            Item::Split { branch, children }
                        }
                        LEAF => {
                            let n = r.u16()?;
                            let mut summaries: Vec<Summary> = Vec::new();
                            for _ in 0..n {
                                let s = Summary {
                                    key_hash: r.array()?,
                                    counter: r.u64()?,
                                    writer: r.array()?,
                                };
                                if summaries.last().is_some_and(|l| l.key_hash >= s.key_hash) {
                                    return Err(Malformed);
                                }
                                summaries.push(s);
                            }
                            Item::Leaf { branch, summaries }
                        }
                        _ => return Err(Malformed),
                    };
                    items.push(item);
                }
                Self::Ask(items)
            }
            ANSWER => {
                let digest = MapDigest::from_bytes(r.array()?);
                let count = r.u64()?;
                let n = r.u16()?;
                let mut parts = Vec::new();
                for _ in 0..n {
                    let part = match r.u8()? {
                        SPLIT => Part::Split(r.u16()?),
                        LEAF => Part::Leaf {
                            complete: r.flag()?,
                            entries: entries(&mut r)?,
                        },
                        _ => return Err(Malformed),
                    };
                    parts.push(part);
                }
                Self::Answer {
                    digest,
                    count,
                    parts,
                }
            }
            _ => return Err(Malformed),
        };
        r.finish()?;
        Ok(message)
    }
}
