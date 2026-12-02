//! Grants: immutable signed statements about membership.

use alloc::vec::Vec;
use core::fmt;

use crate::codec::{GRANT_ID, GRANT_SIGNATURE, Reader, VERSION, put_u16, sha256};
use crate::{Error, GrantId, Invite, MeshId, NodeId, SecretKey};

const KIND_SEED: u8 = 1;
const KIND_ADD: u8 = 2;
const KIND_REMOVE: u8 = 3;

/// What a grant says. The part of the body that differs by kind.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum GrantKind {
    /// Founds a mesh. The issuer is its first member. A seed has no parents and no mesh id:
    /// its own id becomes the mesh id.
    #[non_exhaustive]
    Seed {
        /// Caller-supplied bytes that make each mesh's seed, and so its mesh id, unique.
        nonce: [u8; 32],
    },
    /// Admits a node, on the strength of an invite it presented.
    #[non_exhaustive]
    Add {
        /// The node admitted.
        subject: NodeId,
        /// The invite the subject presented.
        invite: Invite,
    },
    /// Removes a node. Encoded and decoded already; a grant set refuses it for now with
    /// [`Error::RemoveNotSupported`].
    #[non_exhaustive]
    Remove {
        /// The node removed.
        subject: NodeId,
    },
}

/// A signed statement about membership: immutable, and identified by its [`GrantId`].
///
/// A `Grant` keeps the exact bytes it was decoded from or signed as, and
/// [`Grant::as_bytes`] hands those same bytes back; it is never re-encoded. Holding a `Grant`
/// means its bytes are well-formed and its signature verifies. Whether it may join a grant
/// set (whether it is admissible) is decided by [`GrantSet::insert`](crate::GrantSet::insert).
#[derive(Clone, PartialEq, Eq)]
pub struct Grant {
    bytes: Vec<u8>,
    id: GrantId,
    mesh: Option<MeshId>,
    issuer: NodeId,
    parents: Vec<GrantId>,
    kind: GrantKind,
}

impl Grant {
    /// Signs a seed. Infallible: a seed has no parents and fixed-size fields.
    pub(crate) fn seed(key: &SecretKey, nonce: [u8; 32]) -> Self {
        let issuer = key.node_id();
        let mut bytes = Vec::with_capacity(132);
        bytes.extend_from_slice(&[VERSION, KIND_SEED]);
        bytes.extend_from_slice(issuer.as_bytes());
        bytes.extend_from_slice(&0u16.to_be_bytes());
        bytes.extend_from_slice(&nonce);
        let id = GrantId::from_bytes(sha256(&[GRANT_ID, &bytes]));
        let signature = key.sign(GRANT_SIGNATURE, &bytes);
        bytes.extend_from_slice(&signature);
        Self {
            bytes,
            id,
            mesh: None,
            issuer,
            parents: Vec::new(),
            kind: GrantKind::Seed { nonce },
        }
    }

    /// Signs a grant that is not a seed. `parents` must be strictly ascending.
    pub(crate) fn sign(
        key: &SecretKey,
        mesh: MeshId,
        parents: &[GrantId],
        kind: &GrantKind,
    ) -> Result<Self, Error> {
        let mut bytes = Vec::new();
        let kind_byte = match kind {
            GrantKind::Seed { .. } => return Err(Error::NotSeed),
            GrantKind::Add { .. } => KIND_ADD,
            GrantKind::Remove { .. } => KIND_REMOVE,
        };
        bytes.extend_from_slice(&[VERSION, kind_byte]);
        bytes.extend_from_slice(mesh.as_bytes());
        bytes.extend_from_slice(key.node_id().as_bytes());
        put_u16(&mut bytes, parents.len())?;
        for parent in parents {
            bytes.extend_from_slice(parent.as_bytes());
        }
        match kind {
            GrantKind::Seed { .. } => return Err(Error::NotSeed),
            GrantKind::Add { subject, invite } => {
                bytes.extend_from_slice(subject.as_bytes());
                put_u16(&mut bytes, invite.as_bytes().len())?;
                bytes.extend_from_slice(invite.as_bytes());
            }
            GrantKind::Remove { subject } => bytes.extend_from_slice(subject.as_bytes()),
        }
        let signature = key.sign(GRANT_SIGNATURE, &bytes);
        bytes.extend_from_slice(&signature);
        // One parse path: what this crate signs is exactly what it accepts.
        Self::decode(&bytes)
    }

    /// Decodes and verifies a grant.
    ///
    /// Checks the format (version, kind, field sizes, strictly ascending parents, no trailing
    /// bytes), that every key is a valid node id, and the issuer's signature, including the
    /// signature of an invite inside an `Add`. Nothing that depends on other grants is checked
    /// here.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut r = Reader::new(bytes);
        let version = r.u8()?;
        if version != VERSION {
            return Err(Error::UnknownVersion(version));
        }
        let kind_byte = r.u8()?;
        if !matches!(kind_byte, KIND_SEED | KIND_ADD | KIND_REMOVE) {
            return Err(Error::UnknownKind(kind_byte));
        }
        let mesh = match kind_byte {
            KIND_SEED => None,
            _ => Some(MeshId::from_bytes(r.array()?)),
        };
        let issuer = NodeId::from_bytes(r.array()?)?;
        let count = r.u16()?;
        let mut parents: Vec<GrantId> = Vec::new();
        for _ in 0..count {
            let parent = GrantId::from_bytes(r.array()?);
            if parents.last().is_some_and(|last| *last >= parent) {
                return Err(Error::Parents);
            }
            parents.push(parent);
        }
        if (kind_byte == KIND_SEED) != parents.is_empty() {
            return Err(Error::Parents);
        }
        let kind = match kind_byte {
            KIND_SEED => GrantKind::Seed { nonce: r.array()? },
            KIND_ADD => GrantKind::Add {
                subject: NodeId::from_bytes(r.array()?)?,
                invite: Invite::decode(r.bytes_u16()?)?,
            },
            KIND_REMOVE => GrantKind::Remove {
                subject: NodeId::from_bytes(r.array()?)?,
            },
            other => return Err(Error::UnknownKind(other)),
        };
        let body = r.consumed();
        let signature = r.array()?;
        r.finish()?;
        issuer.verify(GRANT_SIGNATURE, body, &signature)?;
        Ok(Self {
            bytes: bytes.to_vec(),
            id: GrantId::from_bytes(sha256(&[GRANT_ID, body])),
            mesh,
            issuer,
            parents,
            kind,
        })
    }

    /// The exact encoded bytes: the signed body followed by the 64-byte signature.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The grant's id.
    pub fn id(&self) -> GrantId {
        self.id
    }

    /// The mesh the grant belongs to. `None` for a seed, whose own id is the mesh id.
    pub fn mesh(&self) -> Option<MeshId> {
        self.mesh
    }

    /// The node that signed the grant.
    pub fn issuer(&self) -> NodeId {
        self.issuer
    }

    /// The heads the issuer held when it signed, in ascending order. Empty only for a seed.
    pub fn parents(&self) -> &[GrantId] {
        &self.parents
    }

    /// What the grant says.
    pub fn kind(&self) -> &GrantKind {
        &self.kind
    }
}

impl fmt::Debug for Grant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Grant")
            .field("id", &self.id)
            .field("issuer", &self.issuer)
            .field("parents", &self.parents)
            .field("kind", &self.kind)
            .finish()
    }
}
