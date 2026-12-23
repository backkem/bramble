//! The crossing's reader (decision 0081, section 4): what a node of membership version 2 held in
//! its stored blob (`gossip/stored`), read once by the node that crosses, for what goes on: its
//! key and incarnation, the old mesh, the owner key of its rooted seed and the members the old
//! grant set counted.
//!
//! It decides nothing, and it checks no signature. The blob is the box's own, beside its own
//! secret key, and version 2 kept in it only grants it had checked: each admissible on its past,
//! none taking anyone back (version 2 refused a removal), so every admission in it counted and
//! its members are the claimed seed's issuer and the subjects of its admissions. What it yields
//! goes on as words: the owner key to the access core, which is then of the mesh that owner's
//! seed founds and takes that seed only (`Core::awaiting`); the members to the owner's tool, which
//! signs them or leaves them out. The bytes are parsed strictly, as `docs/protocol.md`'s "The old
//! release's stored blob" gives them: every version, length, kind and order, and no byte after
//! the last. It stays until the release after the move, as the record says.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use bramble_access::hook::MeshId;
use bramble_keys::{NodeId, OwnerKey, SecretKey};
use sha2::{Digest as _, Sha256};

use crate::Error;
use crate::codec::{Malformed, Reader};
use crate::held::Held;

/// The blob's version, its grant set's, a grant's and an invite's: version 2 wrote `1` in each.
const VERSION: u8 = 1;
/// A grant's id: SHA-256 over this and its signed body.
const GRANT_ID: &[u8] = b"bramble-membership grant id\0";
/// A grant's kinds: a claimed mesh's seed, an admission by an invite, a removal (never held), a
/// rooted seed, an admission by the owner.
const SEED: u8 = 1;
const ADD: u8 = 2;
const ROOT: u8 = 4;
const OWNER_ADD: u8 = 5;
/// An invite: version, mesh, issuer, token, signature.
const INVITE_LEN: usize = 1 + 32 + 32 + 16 + 64;

/// What a version 2 node held, for its crossing.
pub struct Crossing {
    key: SecretKey,
    incarnation: u64,
    old: Option<[u8; 32]>,
    owner: Option<[u8; 32]>,
    members: Vec<[u8; 32]>,
}

impl Crossing {
    /// Reads a version 2 stored blob. Fails with [`Error::Stored`] for bytes version 2 did not
    /// write.
    pub fn read(stored: &[u8]) -> Result<Crossing, Error> {
        read(stored).map_err(|_| Error::Stored)
    }

    /// The node's id: its key, which it keeps.
    pub fn node(&self) -> [u8; 32] {
        *self.key.node_id().as_bytes()
    }

    /// The node key, for the core that signs as it.
    pub fn key(&self) -> &SecretKey {
        &self.key
    }

    /// The mesh it was a member of; `None` for a node of no mesh, or one that held only an invite
    /// (which does not cross).
    pub fn old_mesh(&self) -> Option<[u8; 32]> {
        self.old
    }

    /// The owner key of its mesh's rooted seed; `None` for a mesh a node claimed (which does not
    /// cross by itself: its owner makes a key and enters each box) and for no mesh.
    pub fn owner(&self) -> Option<[u8; 32]> {
        self.owner
    }

    /// The node keys the old grant set counted members, ascending.
    pub fn members(&self) -> &[[u8; 32]] {
        &self.members
    }

    /// The node's `gossip/held` blob after the crossing: its key and incarnation, the mesh it
    /// awaits (the core's, from [`Crossing::owner`]) or none, and no invite.
    pub fn held(&self, awaiting: Option<MeshId>) -> Vec<u8> {
        Held::encode(&self.key, self.incarnation, awaiting, None)
    }
}

/// The blob: version, key, incarnation, a grant set or none, an invite or none (never both).
fn read(bytes: &[u8]) -> Result<Crossing, Malformed> {
    let mut r = Reader::new(bytes);
    if r.u8()? != VERSION {
        return Err(Malformed);
    }
    let key = SecretKey::from_bytes(&r.array()?);
    let incarnation = r.u64()?;
    let set = if r.flag()? {
        Some(grant_set(r.bytes_u32()?)?)
    } else {
        None
    };
    let invited = r.flag()?;
    if invited {
        invite(r.bytes_u16()?)?;
    }
    r.finish()?;
    let (old, owner, members) = match set {
        Some(_) if invited => return Err(Malformed),
        Some(set) => (Some(set.mesh), set.owner, set.members.into_iter().collect()),
        None => (None, None, Vec::new()),
    };
    Ok(Crossing {
        key,
        incarnation,
        old,
        owner,
        members,
    })
}

/// What a grant set says, for the crossing.
struct Set {
    mesh: [u8; 32],
    owner: Option<[u8; 32]>,
    members: BTreeSet<[u8; 32]>,
}

/// A grant set: version, count, then each grant with its `u32` length, the seed first and the
/// rest in ascending (depth, id), each grant's parents before it.
fn grant_set(bytes: &[u8]) -> Result<Set, Malformed> {
    let mut r = Reader::new(bytes);
    if r.u8()? != VERSION {
        return Err(Malformed);
    }
    let count = r.u32()?;
    if count == 0 {
        return Err(Malformed);
    }
    let seed = grant(r.bytes_u32()?)?;
    if seed.mesh.is_some() {
        return Err(Malformed);
    }
    let mut set = Set {
        mesh: seed.id,
        owner: None,
        members: BTreeSet::new(),
    };
    match seed.kind {
        Kind::Seed => {
            set.members.insert(seed.issuer);
        }
        Kind::Root => set.owner = Some(seed.issuer),
        Kind::Add(_) | Kind::OwnerAdd(_) => return Err(Malformed),
    }
    let mut depths: BTreeMap<[u8; 32], u32> = BTreeMap::new();
    depths.insert(seed.id, 0);
    let mut last = (0u32, seed.id);
    for _ in 1..count {
        let grant = grant(r.bytes_u32()?)?;
        if grant.mesh != Some(set.mesh) {
            return Err(Malformed);
        }
        let mut depth = 0u32;
        for parent in &grant.parents {
            depth = depth.max(*depths.get(parent).ok_or(Malformed)?);
        }
        let depth = depth.checked_add(1).ok_or(Malformed)?;
        if (depth, grant.id) <= last {
            return Err(Malformed);
        }
        last = (depth, grant.id);
        depths.insert(grant.id, depth);
        match grant.kind {
            Kind::Add(subject) | Kind::OwnerAdd(subject) => {
                set.members.insert(subject);
            }
            Kind::Seed | Kind::Root => return Err(Malformed),
        }
    }
    r.finish()?;
    Ok(set)
}

/// A grant's kind, with its subject where it admits one.
enum Kind {
    Seed,
    Root,
    Add([u8; 32]),
    OwnerAdd([u8; 32]),
}

/// A grant, as read.
struct Grant {
    id: [u8; 32],
    mesh: Option<[u8; 32]>,
    issuer: [u8; 32],
    parents: Vec<[u8; 32]>,
    kind: Kind,
}

/// A grant: version, kind, the mesh (none for a seed), the issuer's key, the parents (`u16`
/// count, strictly ascending, none for a seed and at least one otherwise), what the kind holds,
/// and a signature of 64 bytes; its id the SHA-256 of [`GRANT_ID`] and all but the signature.
fn grant(bytes: &[u8]) -> Result<Grant, Malformed> {
    let mut r = Reader::new(bytes);
    if r.u8()? != VERSION {
        return Err(Malformed);
    }
    let kind = r.u8()?;
    let first = match kind {
        SEED | ROOT => true,
        ADD | OWNER_ADD => false,
        _ => return Err(Malformed),
    };
    let mesh = if first { None } else { Some(r.array()?) };
    let issuer: [u8; 32] = r.array()?;
    match kind {
        ROOT | OWNER_ADD => OwnerKey::from_bytes(issuer).map(|_| ()),
        _ => NodeId::from_bytes(issuer).map(|_| ()),
    }
    .map_err(|_| Malformed)?;
    let count = r.u16()?;
    let mut parents: Vec<[u8; 32]> = Vec::new();
    for _ in 0..count {
        let parent: [u8; 32] = r.array()?;
        if parents.last().is_some_and(|last| *last >= parent) {
            return Err(Malformed);
        }
        parents.push(parent);
    }
    if first != parents.is_empty() {
        return Err(Malformed);
    }
    let kind = match kind {
        SEED => {
            r.array::<32>()?;
            Kind::Seed
        }
        ROOT => {
            r.array::<32>()?;
            Kind::Root
        }
        ADD => {
            let subject = node(r.array()?)?;
            invite(r.bytes_u16()?)?;
            Kind::Add(subject)
        }
        _ => Kind::OwnerAdd(node(r.array()?)?),
    };
    let body = bytes
        .get(..bytes.len().checked_sub(64).ok_or(Malformed)?)
        .ok_or(Malformed)?;
    r.array::<64>()?;
    r.finish()?;
    Ok(Grant {
        id: Sha256::new()
            .chain_update(GRANT_ID)
            .chain_update(body)
            .finalize()
            .into(),
        mesh,
        issuer,
        parents,
        kind,
    })
}

/// A node key, as version 2 took one: the canonical encoding of a point not of small order.
fn node(bytes: [u8; 32]) -> Result<[u8; 32], Malformed> {
    NodeId::from_bytes(bytes).map_err(|_| Malformed)?;
    Ok(bytes)
}

/// An invite: version, mesh, the issuer's node key, a token of 16 bytes and a signature.
fn invite(bytes: &[u8]) -> Result<(), Malformed> {
    if bytes.len() != INVITE_LEN || bytes.first() != Some(&VERSION) {
        return Err(Malformed);
    }
    let issuer: [u8; 32] = bytes
        .get(33..65)
        .ok_or(Malformed)?
        .try_into()
        .map_err(|_| Malformed)?;
    node(issuer).map(|_| ())
}

#[cfg(test)]
mod tests;
