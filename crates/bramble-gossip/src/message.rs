//! Messages on a link: what two nodes say to each other, and its encoding.
//!
//! Every message starts with a version byte and a kind byte. Integers are fixed-width
//! big-endian, lists carry a `u16` count, and decoding is strict: one valid encoding per
//! message, no trailing bytes, nothing longer than [`MAX_MESSAGE`].

use alloc::vec::Vec;

use bramble_membership::{Digest, Grant, GrantId, Invite, MeshId};

use crate::Refusal;
use crate::codec::{Malformed, Reader, put_u16};

/// The only message format version this crate reads and writes. Version 1 had no beat ages.
pub(crate) const VERSION: u8 = 2;

/// The largest message, in bytes, that a node sends or accepts.
pub(crate) const MAX_MESSAGE: usize = 65_536;

const HELLO: u8 = 1;
const DIGEST: u8 = 2;
const IDS: u8 = 3;
const GRANTS: u8 = 4;
const HEARTBEAT: u8 = 5;
const JOIN: u8 = 6;
const REFUSED: u8 = 7;
const LEAVING: u8 = 8;
const INCARNATION: u8 = 9;

/// The fixed part of a `Grants` message: version, kind and count.
pub(crate) const GRANTS_HEADER: usize = 4;

/// One entry of a heartbeat: a node's beat, and how many ms before the heartbeat was made it
/// rose, by the sender's clock ([`TOO_OLD`](crate::time::TOO_OLD) for "too old to tell").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Beat {
    /// The bytes of the node's id, as sent. Decoding does not check them: a node does, before
    /// it acts on the message, against the ids it knows (see `Node::names_nodes`).
    pub(crate) node: [u8; 32],
    pub(crate) incarnation: u64,
    pub(crate) counter: u64,
    pub(crate) age: u32,
}

/// A member's signed statement about its own incarnation: that it runs in it (a signed
/// incarnation, decision 0065), or that it leaves it (a word of leaving, decision 0063). Its id,
/// the incarnation, and its signature over the mesh, the id and the incarnation
/// ([`Statement::signed`]), each kind under its own domain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Statement {
    /// The bytes of the node's id, as sent. Decoding does not check them: a node does,
    /// against the members it knows, before it checks the signature.
    pub(crate) node: [u8; 32],
    pub(crate) incarnation: u64,
    pub(crate) signature: [u8; 64],
}

impl Statement {
    /// What the signature covers: the mesh id, the node id and the incarnation, 72 bytes.
    pub(crate) fn signed(mesh: &MeshId, node: &[u8; 32], incarnation: u64) -> [u8; 72] {
        let mut out = [0u8; 72];
        let (m, rest) = out.split_at_mut(32);
        let (n, i) = rest.split_at_mut(32);
        m.copy_from_slice(mesh.as_bytes());
        n.copy_from_slice(node);
        i.copy_from_slice(&incarnation.to_be_bytes());
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Message {
    /// The first message on a link, in both directions, and again whenever the sender's mesh
    /// changes. `mesh` is the mesh the sender is in or is joining; `digest` is the digest of
    /// the grants it holds for that mesh, if any.
    Hello {
        mesh: Option<MeshId>,
        digest: Option<Digest>,
    },
    /// The sender's grant set changed; this is its digest now.
    Digest(Digest),
    /// Every grant id the sender holds, ascending: "send me what I lack".
    Ids(Vec<GrantId>),
    /// Grants, parents first. The one reply to an `Ids`.
    Grants(Vec<Grant>),
    /// The sender's digest and its heartbeat vector, ascending by node.
    Heartbeat { digest: Digest, beats: Vec<Beat> },
    /// An invite, presented by a node that wants to be admitted.
    Join(Invite),
    /// The answer to a `Join` that did not lead to an `Add`.
    Refused(Refusal),
    /// A member's word that it is leaving (decision 0063), signed by it and relayed by every
    /// member once.
    Leaving(Statement),
    /// A member's signed incarnation (decision 0065): relayed by every member once, held, and
    /// handed to new links; no beat of a later incarnation of it is taken.
    Incarnation(Statement),
}

impl Message {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.push(VERSION);
        match self {
            Self::Hello { mesh, digest } => {
                out.push(HELLO);
                put_option(&mut out, mesh.as_ref().map(MeshId::as_bytes));
                put_option(&mut out, digest.as_ref().map(Digest::as_bytes));
            }
            Self::Digest(digest) => {
                out.push(DIGEST);
                out.extend_from_slice(digest.as_bytes());
            }
            Self::Ids(ids) => {
                out.push(IDS);
                // A node holds at most `MAX_GRANTS` grants, far fewer than `u16::MAX`.
                put_u16(&mut out, ids.len());
                for id in ids {
                    out.extend_from_slice(id.as_bytes());
                }
            }
            Self::Grants(grants) => {
                out.push(GRANTS);
                // The sender fills a `Grants` message only up to `MAX_MESSAGE` bytes, and
                // leaves out any grant longer than `u16::MAX`.
                put_u16(&mut out, grants.len());
                for grant in grants {
                    put_u16(&mut out, grant.as_bytes().len());
                    out.extend_from_slice(grant.as_bytes());
                }
            }
            Self::Heartbeat { digest, beats } => {
                out.push(HEARTBEAT);
                out.extend_from_slice(digest.as_bytes());
                // One beat per member at most, and members are bounded by grants.
                put_u16(&mut out, beats.len());
                for beat in beats {
                    out.extend_from_slice(&beat.node);
                    out.extend_from_slice(&beat.incarnation.to_be_bytes());
                    out.extend_from_slice(&beat.counter.to_be_bytes());
                    out.extend_from_slice(&beat.age.to_be_bytes());
                }
            }
            Self::Join(invite) => {
                out.push(JOIN);
                put_u16(&mut out, invite.as_bytes().len());
                out.extend_from_slice(invite.as_bytes());
            }
            Self::Refused(reason) => {
                out.push(REFUSED);
                out.push(refusal_code(*reason));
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
                let mesh = option(&mut r)?.map(MeshId::from_bytes);
                let digest = option(&mut r)?.map(Digest::from_bytes);
                if mesh.is_none() && digest.is_some() {
                    return Err(Malformed);
                }
                Self::Hello { mesh, digest }
            }
            DIGEST => Self::Digest(Digest::from_bytes(r.array()?)),
            IDS => {
                let count = r.u16()?;
                let mut ids: Vec<GrantId> = Vec::new();
                for _ in 0..count {
                    let id = GrantId::from_bytes(r.array()?);
                    if ids.last().is_some_and(|last| *last >= id) {
                        return Err(Malformed);
                    }
                    ids.push(id);
                }
                Self::Ids(ids)
            }
            GRANTS => {
                let count = r.u16()?;
                let mut grants = Vec::new();
                for _ in 0..count {
                    grants.push(Grant::decode(r.bytes_u16()?)?);
                }
                Self::Grants(grants)
            }
            HEARTBEAT => {
                let digest = Digest::from_bytes(r.array()?);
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
            JOIN => Self::Join(Invite::decode(r.bytes_u16()?)?),
            REFUSED => Self::Refused(refusal(r.u8()?)?),
            LEAVING => Self::Leaving(statement(&mut r)?),
            INCARNATION => Self::Incarnation(statement(&mut r)?),
            _ => return Err(Malformed),
        };
        r.finish()?;
        Ok(message)
    }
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

fn refusal_code(reason: Refusal) -> u8 {
    match reason {
        Refusal::TokenUsed => 1,
        Refusal::InviterUnknown => 2,
        Refusal::WrongMesh => 3,
        Refusal::NotMember => 4,
        Refusal::Other => 5,
    }
}

fn refusal(code: u8) -> Result<Refusal, Malformed> {
    Ok(match code {
        1 => Refusal::TokenUsed,
        2 => Refusal::InviterUnknown,
        3 => Refusal::WrongMesh,
        4 => Refusal::NotMember,
        5 => Refusal::Other,
        _ => return Err(Malformed),
    })
}
