//! The grant set: the grants one node holds for one mesh.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use core::fmt;

use crate::codec::{Reader, SET_DIGEST, VERSION, put_u32, sha256};
use crate::resolve::{Resolution, resolve};
use crate::{
    Digest, Error, Grant, GrantId, GrantKind, Invite, Issuer, Members, MeshId, NodeId, OwnerKey,
    OwnerSecret, SecretKey,
};

/// The grants one node holds for one mesh.
///
/// The type holds three invariants: the set is rooted at exactly one seed, it is closed under
/// parents, and every grant in it is admissible. [`merge`](Self::merge) is set union, and
/// [`resolve`](Self::resolve) turns the set into its [`Members`]. A node that is not in any
/// mesh (an unclaimed node) simply has no grant set.
///
/// Grants are kept in a canonical parents-first order: by depth (the length of the longest
/// parent chain down to the seed), then by id. [`iter`](Self::iter) and
/// [`to_bytes`](Self::to_bytes) use it.
#[derive(Clone, PartialEq, Eq)]
pub struct GrantSet {
    mesh: MeshId,
    grants: BTreeMap<GrantId, Entry>,
    order: BTreeSet<(u32, GrantId)>,
    heads: BTreeSet<GrantId>,
}

#[derive(Clone, PartialEq, Eq)]
struct Entry {
    grant: Grant,
    depth: u32,
}

impl GrantSet {
    /// Founds a new mesh: signs a seed with `key` and returns the grant set holding it. `key`
    /// becomes the first member. `nonce` is caller-supplied (normally random) and makes the
    /// mesh id unique.
    pub fn claim(key: &SecretKey, nonce: [u8; 32]) -> Self {
        Self::rooted(Grant::seed(key, nonce))
    }

    /// Roots a new mesh at an owner key (decision 0059): signs a rooted seed with `owner` and
    /// returns the set holding it. The mesh id is a function of the owner key and `nonce` alone,
    /// so whoever holds the same two makes the same mesh. The set has no members yet: the owner
    /// is never a node, and admits nodes with [`admit_as_owner`](Self::admit_as_owner).
    pub fn root(owner: &OwnerSecret, nonce: [u8; 32]) -> Self {
        Self::rooted(Grant::root(owner, nonce))
    }

    /// An **admission** (decision 0059): the rooted seed of `owner` and `nonce` and one owner add
    /// of `subject`, whose one parent is the seed. Whoever holds the owner key can make it
    /// without holding any other grant; a node given it is a member of the mesh with no member
    /// asked. It names its subject, so it is not a secret. Fails with [`Error::OwnerAsNode`] if
    /// `subject` is the owner key.
    pub fn admission(owner: &OwnerSecret, nonce: [u8; 32], subject: NodeId) -> Result<Self, Error> {
        let mut set = Self::root(owner, nonce);
        set.admit_as_owner(owner, subject)?;
        Ok(set)
    }

    /// Starts a grant set from a seed received from elsewhere, for example by a node that has
    /// just been admitted: a seed of a claimed mesh or a rooted seed. Fails with
    /// [`Error::NotSeed`] if `seed` is neither.
    pub fn from_seed(seed: Grant) -> Result<Self, Error> {
        match seed.kind() {
            GrantKind::Seed { .. } | GrantKind::Root { .. } => Ok(Self::rooted(seed)),
            _ => Err(Error::NotSeed),
        }
    }

    /// The mesh's owner key: the issuer of its rooted seed (decision 0059), which admits nodes
    /// with owner adds and signs the owner's requests to a box (decision 0052). `None` for a
    /// claimed mesh, which has no owner key.
    pub fn owner(&self) -> Option<OwnerKey> {
        let seed = self.grants.get(&self.mesh_seed_id())?;
        match (seed.grant.kind(), seed.grant.issuer()) {
            (GrantKind::Root { .. }, Issuer::Owner(owner)) => Some(owner),
            _ => None,
        }
    }

    fn rooted(seed: Grant) -> Self {
        let id = seed.id();
        let mut set = Self {
            mesh: MeshId::of_seed(id),
            grants: BTreeMap::new(),
            order: BTreeSet::new(),
            heads: BTreeSet::new(),
        };
        set.grants.insert(
            id,
            Entry {
                grant: seed,
                depth: 0,
            },
        );
        set.order.insert((0, id));
        set.heads.insert(id);
        set
    }

    /// The mesh this set belongs to: the id of its seed.
    pub fn mesh(&self) -> MeshId {
        self.mesh
    }

    /// How many grants the set holds. Never zero: it always holds its seed.
    #[allow(clippy::len_without_is_empty, reason = "never empty")]
    pub fn len(&self) -> usize {
        self.grants.len()
    }

    /// Whether the set holds the grant with this id.
    pub fn contains(&self, id: &GrantId) -> bool {
        self.grants.contains_key(id)
    }

    /// The grant with this id, if the set holds it.
    pub fn get(&self, id: &GrantId) -> Option<&Grant> {
        self.grants.get(id).map(|e| &e.grant)
    }

    /// The grants in canonical parents-first order, starting with the seed. Inserting them in
    /// this order into a set started from the seed rebuilds this set.
    pub fn iter(&self) -> impl Iterator<Item = &Grant> {
        self.order
            .iter()
            .filter_map(|(_, id)| self.grants.get(id))
            .map(|e| &e.grant)
    }

    /// The heads: the grants no other grant in the set names as a parent, in ascending order.
    /// A grant authored now gets these as its parents.
    pub fn heads(&self) -> impl Iterator<Item = &GrantId> {
        self.heads.iter()
    }

    /// Resolves the set: who is in, which grants are effective, and which tokens were used
    /// for more than one node. A pure function of the grants held.
    pub fn resolve(&self) -> Members {
        resolve(self, None).into()
    }

    /// A digest of the set, for comparing two sets cheaply: SHA-256 over a domain prefix and
    /// the grant ids in ascending order. It covers what the grants say, not their signature
    /// bytes, as grant ids do.
    pub fn digest(&self) -> Digest {
        let mut parts: Vec<&[u8]> = Vec::with_capacity(self.grants.len().saturating_add(1));
        parts.push(SET_DIGEST);
        parts.extend(self.grants.keys().map(|id| id.as_bytes().as_slice()));
        Digest::from_bytes(sha256(&parts))
    }

    /// Inserts a grant if it is admissible. Returns whether the set gained a grant it did not
    /// hold.
    ///
    /// A grant is admissible if it belongs to this mesh, its parents are all in the set and
    /// none is an ancestor of another, its issuer had authority in its causal past (its
    /// ancestors, resolved on their own), and its kind's own rule holds. The issuer had
    /// authority if it is a node that was a member there, or, for an owner add, if it is the
    /// owner key the set's rooted seed names. For `Add`: the invite is for this mesh, the
    /// invite's issuer was a member in the causal past, and the token had not already admitted
    /// a different node there. For `Add` and an owner add in a rooted mesh: the subject is not
    /// the owner key. Admissibility depends only on ancestors, which never change, so the order
    /// grants arrive in does not matter.
    ///
    /// Errors: [`Error::WrongMesh`], [`Error::MissingParents`] (naming them; insert those
    /// first), [`Error::RedundantParent`], [`Error::IssuerNotMember`], [`Error::NotOwner`],
    /// [`Error::OwnerAsNode`], [`Error::InviterNotMember`], [`Error::TokenUsed`],
    /// [`Error::RemoveNotSupported`] and [`Error::TooLarge`]. On error the set is unchanged.
    ///
    /// If the set already holds the grant's id with other signature bytes (only the issuer can
    /// make a second valid signature), it keeps the lexicographically lower bytes, so that merge
    /// is exact set union whatever the order. That does not count as gaining a grant.
    pub fn insert(&mut self, grant: Grant) -> Result<bool, Error> {
        let id = grant.id();
        if let Some(entry) = self.grants.get_mut(&id) {
            if grant.as_bytes() < entry.grant.as_bytes() {
                entry.grant = grant;
            }
            return Ok(false);
        }
        if !u32::try_from(self.grants.len()).is_ok_and(|n| n < u32::MAX) {
            return Err(Error::TooLarge);
        }
        let depth = self.admissible(&grant)?;
        for parent in grant.parents() {
            self.heads.remove(parent);
        }
        self.heads.insert(id);
        self.order.insert((depth, id));
        self.grants.insert(id, Entry { grant, depth });
        Ok(true)
    }

    /// Checks that `grant` (not yet in the set) is admissible, and returns its depth.
    fn admissible(&self, grant: &Grant) -> Result<u32, Error> {
        // A seed has no mesh id; a second seed founds another mesh.
        if grant.mesh() != Some(self.mesh) {
            return Err(Error::WrongMesh);
        }
        let missing: Vec<GrantId> = grant
            .parents()
            .iter()
            .filter(|p| !self.grants.contains_key(p))
            .copied()
            .collect();
        if !missing.is_empty() {
            return Err(Error::MissingParents(missing));
        }
        let above = self.ancestors(
            grant
                .parents()
                .iter()
                .filter_map(|p| self.grants.get(p))
                .flat_map(|e| e.grant.parents().iter().copied()),
        );
        if grant.parents().iter().any(|p| above.contains(p)) {
            return Err(Error::RedundantParent);
        }
        let mut depth = 0u32;
        for parent in grant.parents() {
            if let Some(e) = self.grants.get(parent) {
                depth = depth.max(e.depth);
            }
        }
        let depth = depth.checked_add(1).ok_or(Error::TooLarge)?;

        let mut past = above;
        past.extend(grant.parents().iter().copied());
        let view = resolve(self, Some(&past));
        match grant.issuer() {
            Issuer::Node(node) => {
                if !view.members.contains(&node) {
                    return Err(Error::IssuerNotMember);
                }
            }
            // The seed is in every grant's causal past, and with it the owner key.
            Issuer::Owner(owner) => {
                if self.owner() != Some(owner) {
                    return Err(Error::NotOwner);
                }
            }
        }
        match grant.kind() {
            GrantKind::Seed { .. } | GrantKind::Root { .. } => return Err(Error::WrongMesh),
            GrantKind::Add { subject, invite } => {
                self.check_subject(subject)?;
                self.check_add(&view, subject, invite)?;
            }
            GrantKind::OwnerAdd { subject } => self.check_subject(subject)?,
            // Rung 4: the removal rule goes here, judged on `view` like `Add`.
            GrantKind::Remove { .. } => return Err(Error::RemoveNotSupported),
        }
        Ok(depth)
    }

    /// The owner is never a node: no grant admits the owner key (decision 0059).
    fn check_subject(&self, subject: &NodeId) -> Result<(), Error> {
        match self.owner() {
            Some(owner) if owner.as_bytes() == subject.as_bytes() => Err(Error::OwnerAsNode),
            _ => Ok(()),
        }
    }

    /// The rule for an `Add` of `subject` with `invite`, judged against `view`.
    fn check_add(&self, view: &Resolution, subject: &NodeId, invite: &Invite) -> Result<(), Error> {
        if invite.mesh() != self.mesh {
            return Err(Error::WrongMesh);
        }
        if !view.members.contains(&invite.issuer()) {
            return Err(Error::InviterNotMember);
        }
        match view.uses.get(&(invite.issuer(), invite.token())) {
            Some(nodes) if nodes.iter().any(|node| node != subject) => Err(Error::TokenUsed),
            _ => Ok(()),
        }
    }

    /// `start` and all their ancestors.
    fn ancestors(&self, start: impl Iterator<Item = GrantId>) -> BTreeSet<GrantId> {
        let mut seen = BTreeSet::new();
        let mut stack: Vec<GrantId> = start.collect();
        while let Some(id) = stack.pop() {
            if seen.insert(id)
                && let Some(e) = self.grants.get(&id)
            {
                stack.extend(e.grant.parents().iter().copied());
            }
        }
        seen
    }

    /// Merges `other` into this set: set union. Fails with [`Error::WrongMesh`] if `other`
    /// belongs to another mesh, and leaves this set unchanged.
    ///
    /// Commutative, associative and idempotent. It cannot otherwise fail: every grant in
    /// `other` is admissible there, admissibility depends only on a grant's ancestors, and a
    /// grant's id fixes its ancestors, so it is admissible here too.
    pub fn merge(&mut self, other: &GrantSet) -> Result<(), Error> {
        if other.mesh != self.mesh {
            return Err(Error::WrongMesh);
        }
        for (id, theirs) in &other.grants {
            match self.grants.get_mut(id) {
                Some(mine) => {
                    if theirs.grant.as_bytes() < mine.grant.as_bytes() {
                        mine.grant = theirs.grant.clone();
                    }
                }
                None => {
                    self.order.insert((theirs.depth, *id));
                    self.grants.insert(*id, theirs.clone());
                }
            }
        }
        let named: BTreeSet<GrantId> = self
            .grants
            .values()
            .flat_map(|e| e.grant.parents().iter().copied())
            .collect();
        self.heads = self
            .grants
            .keys()
            .filter(|id| !named.contains(id))
            .copied()
            .collect();
        Ok(())
    }

    /// Issues an invite to this mesh, signed by `key`. Fails with
    /// [`Error::IssuerNotMember`] unless `key` is a member.
    pub fn invite(&self, key: &SecretKey, token: [u8; 16]) -> Result<Invite, Error> {
        if !resolve(self, None).members.contains(&key.node_id()) {
            return Err(Error::IssuerNotMember);
        }
        Ok(Invite::sign(key, self.mesh, token))
    }

    /// Admits `subject`, which presented `invite`: signs an `Add` with `key`, whose parents are
    /// the current heads, inserts it, and returns it for spreading.
    ///
    /// Fails, leaving the set unchanged, if `key` is not a member
    /// ([`Error::IssuerNotMember`]), `subject` already is ([`Error::AlreadyMember`]), the invite
    /// is for another mesh ([`Error::WrongMesh`]), its issuer is not a member
    /// ([`Error::InviterNotMember`]), or its token already admitted another node
    /// ([`Error::TokenUsed`]).
    pub fn admit(
        &mut self,
        key: &SecretKey,
        invite: &Invite,
        subject: NodeId,
    ) -> Result<Grant, Error> {
        let view = resolve(self, None);
        if !view.members.contains(&key.node_id()) {
            return Err(Error::IssuerNotMember);
        }
        if view.members.contains(&subject) {
            return Err(Error::AlreadyMember);
        }
        self.check_subject(&subject)?;
        self.check_add(&view, &subject, invite)?;
        let parents: Vec<GrantId> = self.heads.iter().copied().collect();
        let kind = GrantKind::Add {
            subject,
            invite: invite.clone(),
        };
        let grant = Grant::sign(key, self.mesh, &parents, &kind)?;
        self.insert(grant.clone())?;
        Ok(grant)
    }

    /// Admits `subject` on the owner's word (decision 0059): signs an owner add with `owner`,
    /// whose parents are the current heads, inserts it, and returns it for spreading. No invite
    /// and no member is needed.
    ///
    /// Fails, leaving the set unchanged, if `owner` is not the owner key this set's rooted seed
    /// names ([`Error::NotOwner`]; always, in a claimed mesh), `subject` is the owner key
    /// ([`Error::OwnerAsNode`]), or `subject` is already a member ([`Error::AlreadyMember`]).
    pub fn admit_as_owner(&mut self, owner: &OwnerSecret, subject: NodeId) -> Result<Grant, Error> {
        if self.owner() != Some(owner.owner_key()) {
            return Err(Error::NotOwner);
        }
        self.check_subject(&subject)?;
        if resolve(self, None).members.contains(&subject) {
            return Err(Error::AlreadyMember);
        }
        let parents: Vec<GrantId> = self.heads.iter().copied().collect();
        let grant = Grant::owner_add(owner, self.mesh, &parents, subject)?;
        self.insert(grant.clone())?;
        Ok(grant)
    }

    /// The canonical encoding of the whole set, for persistence: a version byte, the grant
    /// count as a `u32`, then each grant as a `u32` length and its exact bytes, in canonical
    /// parents-first order.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.push(VERSION);
        // `insert` keeps the count within `u32`, and a grant is far smaller than 4 GiB, so
        // these lengths always fit.
        let _ = put_u32(&mut out, self.grants.len());
        for grant in self.iter() {
            let _ = put_u32(&mut out, grant.as_bytes().len());
            out.extend_from_slice(grant.as_bytes());
        }
        out
    }

    /// Decodes a set written by [`to_bytes`](Self::to_bytes), re-validating every grant as
    /// [`insert`](Self::insert) does. Only the canonical encoding is accepted: grants must
    /// appear exactly once, in canonical order, starting with the seed.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut r = Reader::new(bytes);
        let version = r.u8()?;
        if version != VERSION {
            return Err(Error::UnknownVersion(version));
        }
        let count = r.u32()?;
        if count == 0 {
            return Err(Error::NotSeed);
        }
        let mut set = Self::from_seed(Grant::decode(r.bytes_u32()?)?)?;
        let mut last = (0, set.mesh_seed_id());
        for _ in 1..count {
            let grant = Grant::decode(r.bytes_u32()?)?;
            let id = grant.id();
            if set.contains(&id) {
                return Err(Error::NotCanonical);
            }
            set.insert(grant)?;
            let key = (set.grants.get(&id).map_or(0, |e| e.depth), id);
            if key <= last {
                return Err(Error::NotCanonical);
            }
            last = key;
        }
        r.finish()?;
        Ok(set)
    }

    fn mesh_seed_id(&self) -> GrantId {
        GrantId::from_bytes(*self.mesh.as_bytes())
    }
}

impl fmt::Debug for GrantSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GrantSet")
            .field("mesh", &self.mesh)
            .field("len", &self.grants.len())
            .field("heads", &self.heads)
            .finish()
    }
}
