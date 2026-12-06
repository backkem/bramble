//! Grants: immutable signed statements about membership.

use alloc::vec::Vec;
use core::fmt;

use crate::codec::{GRANT_ID, GRANT_SIGNATURE, Reader, VERSION, put_u16, sha256};
use crate::{Error, GrantId, Invite, MeshId, NodeId, OwnerKey, OwnerSecret, SecretKey};

const KIND_SEED: u8 = 1;
const KIND_ADD: u8 = 2;
const KIND_REMOVE: u8 = 3;
/// A rooted seed (decision 0059): signed by the owner key, naming no node.
const KIND_ROOT: u8 = 4;
/// An owner add (decision 0059): the owner key admits one node, with no invite.
const KIND_OWNER_ADD: u8 = 5;

/// What a grant says. The part of the body that differs by kind.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum GrantKind {
    /// Founds a **claimed mesh**. The issuer is its first member. A seed has no parents and no
    /// mesh id: its own id becomes the mesh id.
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
    /// Founds a **rooted mesh** (decision 0059): signed by the mesh's owner key, which is its
    /// issuer, and admitting nobody. No parents and no mesh id, like a [`GrantKind::Seed`]: its
    /// id is the mesh id, a function of the owner key and the nonce alone.
    #[non_exhaustive]
    Root {
        /// Bytes beside the owner key that make the mesh id; the same wherever the owner key
        /// roots the same mesh.
        nonce: [u8; 32],
    },
    /// Admits a node on the owner's word (decision 0059): signed by the owner key the mesh's
    /// rooted seed names, with no invite.
    #[non_exhaustive]
    OwnerAdd {
        /// The node admitted.
        subject: NodeId,
    },
}

/// Who signed a grant: a node, or the owner key of a rooted mesh (decision 0059).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Issuer {
    /// A node, by its key: a seed of a claimed mesh, an `Add`, a `Remove`.
    Node(NodeId),
    /// The owner key: a rooted seed, an owner add. The owner is never a node.
    Owner(OwnerKey),
}

impl Issuer {
    /// The node that signed, if a node did.
    pub fn node(&self) -> Option<NodeId> {
        match self {
            Issuer::Node(node) => Some(*node),
            Issuer::Owner(_) => None,
        }
    }

    /// The 32 bytes of the signing key.
    pub fn as_bytes(&self) -> &[u8; 32] {
        match self {
            Issuer::Node(node) => node.as_bytes(),
            Issuer::Owner(owner) => owner.as_bytes(),
        }
    }
}

impl fmt::Debug for Issuer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // A node prints as its id alone, as before rooted meshes: a grant's `Debug` text, which
        // the simulator's trace hashes, is unchanged for a claimed mesh.
        match self {
            Issuer::Node(node) => fmt::Debug::fmt(node, f),
            Issuer::Owner(owner) => fmt::Debug::fmt(owner, f),
        }
    }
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
    issuer: Issuer,
    parents: Vec<GrantId>,
    kind: GrantKind,
}

/// What signs a grant's body.
enum Signer<'a> {
    Node(&'a SecretKey),
    Owner(&'a OwnerSecret),
}

impl Signer<'_> {
    fn key(&self) -> [u8; 32] {
        match self {
            Signer::Node(k) => *k.node_id().as_bytes(),
            Signer::Owner(k) => *k.owner_key().as_bytes(),
        }
    }

    fn sign(&self, body: &[u8]) -> [u8; 64] {
        match self {
            Signer::Node(k) => k.sign(GRANT_SIGNATURE, body),
            Signer::Owner(k) => k.sign_grant(body),
        }
    }
}

impl Grant {
    /// Signs a seed of a claimed mesh. Infallible: a seed has no parents and fixed-size fields.
    pub(crate) fn seed(key: &SecretKey, nonce: [u8; 32]) -> Self {
        Self::first(&Signer::Node(key), KIND_SEED, nonce)
    }

    /// Signs a rooted seed with the owner key. Infallible, as a seed is.
    pub(crate) fn root(owner: &OwnerSecret, nonce: [u8; 32]) -> Self {
        Self::first(&Signer::Owner(owner), KIND_ROOT, nonce)
    }

    fn first(signer: &Signer<'_>, kind_byte: u8, nonce: [u8; 32]) -> Self {
        let mut bytes = Vec::with_capacity(132);
        bytes.extend_from_slice(&[VERSION, kind_byte]);
        bytes.extend_from_slice(&signer.key());
        bytes.extend_from_slice(&0u16.to_be_bytes());
        bytes.extend_from_slice(&nonce);
        let id = GrantId::from_bytes(sha256(&[GRANT_ID, &bytes]));
        let signature = signer.sign(&bytes);
        bytes.extend_from_slice(&signature);
        let (issuer, kind) = match signer {
            Signer::Node(k) => (Issuer::Node(k.node_id()), GrantKind::Seed { nonce }),
            Signer::Owner(k) => (Issuer::Owner(k.owner_key()), GrantKind::Root { nonce }),
        };
        Self {
            bytes,
            id,
            mesh: None,
            issuer,
            parents: Vec::new(),
            kind,
        }
    }

    /// Signs a grant that is not a seed, with a node's key. `parents` must be strictly
    /// ascending.
    pub(crate) fn sign(
        key: &SecretKey,
        mesh: MeshId,
        parents: &[GrantId],
        kind: &GrantKind,
    ) -> Result<Self, Error> {
        match kind {
            GrantKind::Add { .. } | GrantKind::Remove { .. } => {}
            GrantKind::OwnerAdd { .. } => return Err(Error::NotOwner),
            GrantKind::Seed { .. } | GrantKind::Root { .. } => return Err(Error::NotSeed),
        }
        Self::sign_body(&Signer::Node(key), mesh, parents, kind)
    }

    /// Signs an owner add of `subject` with the owner key. `parents` must be strictly ascending.
    pub(crate) fn owner_add(
        owner: &OwnerSecret,
        mesh: MeshId,
        parents: &[GrantId],
        subject: NodeId,
    ) -> Result<Self, Error> {
        let kind = GrantKind::OwnerAdd { subject };
        Self::sign_body(&Signer::Owner(owner), mesh, parents, &kind)
    }

    fn sign_body(
        signer: &Signer<'_>,
        mesh: MeshId,
        parents: &[GrantId],
        kind: &GrantKind,
    ) -> Result<Self, Error> {
        let mut bytes = Vec::new();
        let kind_byte = match kind {
            GrantKind::Add { .. } => KIND_ADD,
            GrantKind::Remove { .. } => KIND_REMOVE,
            GrantKind::OwnerAdd { .. } => KIND_OWNER_ADD,
            GrantKind::Seed { .. } | GrantKind::Root { .. } => return Err(Error::NotSeed),
        };
        bytes.extend_from_slice(&[VERSION, kind_byte]);
        bytes.extend_from_slice(mesh.as_bytes());
        bytes.extend_from_slice(&signer.key());
        put_u16(&mut bytes, parents.len())?;
        for parent in parents {
            bytes.extend_from_slice(parent.as_bytes());
        }
        match kind {
            GrantKind::Add { subject, invite } => {
                bytes.extend_from_slice(subject.as_bytes());
                put_u16(&mut bytes, invite.as_bytes().len())?;
                bytes.extend_from_slice(invite.as_bytes());
            }
            GrantKind::Remove { subject } | GrantKind::OwnerAdd { subject } => {
                bytes.extend_from_slice(subject.as_bytes());
            }
            GrantKind::Seed { .. } | GrantKind::Root { .. } => return Err(Error::NotSeed),
        }
        let signature = signer.sign(&bytes);
        bytes.extend_from_slice(&signature);
        // One parse path: what this crate signs is exactly what it accepts.
        Self::decode(&bytes)
    }

    /// Decodes and verifies a grant.
    ///
    /// Checks the format (version, kind, field sizes, strictly ascending parents, no trailing
    /// bytes), that every key is a valid key, and the issuer's signature, including the
    /// signature of an invite inside an `Add`. Nothing that depends on other grants is checked
    /// here: an owner add verifies against the owner key in its own issuer field, and whether
    /// that is the mesh's owner is the grant set's to judge.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut r = Reader::new(bytes);
        let version = r.u8()?;
        if version != VERSION {
            return Err(Error::UnknownVersion(version));
        }
        let kind_byte = r.u8()?;
        let first = match kind_byte {
            KIND_SEED | KIND_ROOT => true,
            KIND_ADD | KIND_REMOVE | KIND_OWNER_ADD => false,
            other => return Err(Error::UnknownKind(other)),
        };
        let mesh = if first {
            None
        } else {
            Some(MeshId::from_bytes(r.array()?))
        };
        let key: [u8; 32] = r.array()?;
        let issuer = match kind_byte {
            KIND_ROOT | KIND_OWNER_ADD => Issuer::Owner(OwnerKey::from_bytes(key)?),
            _ => Issuer::Node(NodeId::from_bytes(key)?),
        };
        let count = r.u16()?;
        let mut parents: Vec<GrantId> = Vec::new();
        for _ in 0..count {
            let parent = GrantId::from_bytes(r.array()?);
            if parents.last().is_some_and(|last| *last >= parent) {
                return Err(Error::Parents);
            }
            parents.push(parent);
        }
        if first != parents.is_empty() {
            return Err(Error::Parents);
        }
        let kind = match kind_byte {
            KIND_SEED => GrantKind::Seed { nonce: r.array()? },
            KIND_ROOT => GrantKind::Root { nonce: r.array()? },
            KIND_ADD => GrantKind::Add {
                subject: NodeId::from_bytes(r.array()?)?,
                invite: Invite::decode(r.bytes_u16()?)?,
            },
            KIND_REMOVE => GrantKind::Remove {
                subject: NodeId::from_bytes(r.array()?)?,
            },
            KIND_OWNER_ADD => GrantKind::OwnerAdd {
                subject: NodeId::from_bytes(r.array()?)?,
            },
            other => return Err(Error::UnknownKind(other)),
        };
        let body = r.consumed();
        let signature = r.array()?;
        r.finish()?;
        match issuer {
            Issuer::Node(node) => node.verify(GRANT_SIGNATURE, body, &signature)?,
            Issuer::Owner(owner) => owner.verify_grant(body, &signature)?,
        }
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

    /// The mesh the grant belongs to. `None` for a seed, rooted or not, whose own id is the
    /// mesh id.
    pub fn mesh(&self) -> Option<MeshId> {
        self.mesh
    }

    /// Who signed the grant: a node, or for a rooted seed and an owner add, the owner key.
    pub fn issuer(&self) -> Issuer {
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
