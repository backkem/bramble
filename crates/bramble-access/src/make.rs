//! Making records (`spec/records.md`, section 4): each kind's claims, sealed with a signer.
//!
//! What a maker writes is only what the bytes say; whether the record is admissible is the record
//! set's to judge when it is inserted. The tools that make records for people (the owner's
//! console, rung W5) will make them through these.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use sha2::{Digest as _, Sha256};

use crate::hook::Sign;
use crate::model::{
    Action, Conditions, GrantTerms, MeshId, PrincipalId, RecordId, ScopeId, SystemKind, Target,
};
use crate::record::{Act, Claims, CoseKey, RecordKind, Stated, SubjectText, Who, seal};
use crate::view::{node_id, owner_id, scope_id, standing_id};

/// A mesh's seed, and the ids it gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Seed {
    /// The seed's bytes.
    pub(crate) bytes: Vec<u8>,
    /// The mesh id: the seed's record id.
    pub(crate) mesh: MeshId,
    /// The owner's principal id.
    pub(crate) owner: PrincipalId,
    /// `system`'s and `default`'s ids.
    pub(crate) system: ScopeId,
    pub(crate) default: ScopeId,
    /// The standing grants' ids, G1 to G7.
    pub(crate) standing: [RecordId; 7],
}

/// The seed of the owner key `owner` signs with, its `cti` the mesh nonce (`bramble-owner`'s
/// derivation; the caller supplies it).
pub(crate) fn seed(owner: &dyn Sign, nonce: [u8; 32]) -> Seed {
    let claims = seed_claims(owner.public(), nonce);
    let bytes = seal(&claims, None, owner);
    // The seed's id is the mesh id, which covers no signature: the same for a signer that signs
    // elsewhere and answers later (`bramble-owner`'s `to_sign`, decision 0081, "The page") as for
    // one that signs here, and what `open` computes for every reader of a seed that holds.
    let mesh = seed_mesh(owner.public(), nonce);
    Seed {
        owner: owner_id(mesh),
        system: scope_id(mesh, "system"),
        default: scope_id(mesh, "default"),
        standing: [1, 2, 3, 4, 5, 6, 7].map(|n| standing_id(mesh, n)),
        bytes,
        mesh,
    }
}

/// The claims of the seed of `owner` and `nonce`.
fn seed_claims(owner: [u8; 32], nonce: [u8; 32]) -> Claims {
    Claims {
        kind: Some(RecordKind::Seed),
        cti: Some(nonce.to_vec()),
        cnf: Some(CoseKey::Ed25519(owner)),
        ..Claims::default()
    }
}

/// The mesh the seed of `owner` and `nonce` founds: the seed's record id, the SHA-256 of its
/// `ToBeSigned`, which covers no signature (`spec/records.md`, section 2). So anyone who holds the
/// owner key computes it, and it is [`seed`]'s mesh for every signer of `owner`.
pub(crate) fn seed_mesh(owner: [u8; 32], nonce: [u8; 32]) -> MeshId {
    let payload = seed_claims(owner, nonce).encode();
    let tbs = crate::record::to_be_signed(&owner, None, &payload);
    MeshId(Sha256::digest(&tbs).into())
}

/// A principal of a mesh that makes records with one of its credentials (`spec/hook.md`,
/// section 1): the owner or a member node. What it makes is what the bytes say; whether it is
/// admissible is [`Core::insert`](crate::hook::Core::insert)'s to judge.
pub struct Issuer<'a> {
    pub(crate) mesh: MeshId,
    pub(crate) id: PrincipalId,
    pub(crate) key: &'a dyn Sign,
}

impl Issuer<'_> {
    /// The owner, signing with the owner key or a credential bound to the owner.
    pub fn owner(mesh: MeshId, key: &dyn Sign) -> Issuer<'_> {
        Issuer {
            mesh,
            id: owner_id(mesh),
            key,
        }
    }

    /// A member node, signing with its node key.
    pub fn node(mesh: MeshId, key: &dyn Sign) -> Issuer<'_> {
        Issuer {
            mesh,
            id: node_id(mesh, &key.public()),
            key,
        }
    }

    /// A record of kind `kind` on `parents`, with what `fill` adds.
    pub(crate) fn make(
        &self,
        kind: RecordKind,
        parents: &[RecordId],
        fill: impl FnOnce(&mut Claims),
    ) -> Vec<u8> {
        let mut parents = parents.to_vec();
        parents.sort();
        parents.dedup();
        let mut claims = Claims {
            kind: Some(kind),
            iss: Some(Who::local(self.id)),
            parents: Some(parents),
            ..Claims::default()
        };
        fill(&mut claims);
        seal(&claims, Some(self.mesh), self.key)
    }

    /// A membership grant to the node of `key`, under `invite` (an invite's bytes, when the
    /// issuer is a node), on `parents`.
    pub fn membership(
        &self,
        key: [u8; 32],
        invite: Option<Vec<u8>>,
        parents: &[RecordId],
    ) -> Vec<u8> {
        let node = node_id(self.mesh, &key);
        self.make(RecordKind::Membership, parents, |c| {
            c.sub = Some(SubjectText::Who(Who::local(node)));
            c.cnf = Some(CoseKey::Ed25519(key));
            c.invite = invite;
        })
    }

    /// An invite of this node, its token `token`, on `parents`: kept outside the record set,
    /// carried in the membership grant made under it.
    pub fn invite(&self, token: [u8; 16], parents: &[RecordId]) -> Vec<u8> {
        self.make(RecordKind::Invite, parents, |c| {
            c.cti = Some(token.to_vec())
        })
    }

    /// A statement of a thing of `kind`, in `scope`, first named `name`; a lease if `lease`.
    pub(crate) fn statement(
        &self,
        kind: SystemKind,
        scope: Option<ScopeId>,
        name: &str,
        lease: bool,
        parents: &[RecordId],
    ) -> Vec<u8> {
        self.make(RecordKind::Statement, parents, |c| {
            c.stated = Some(Stated {
                kind,
                scope,
                name: String::from(name),
                thing: None,
                lease,
            });
        })
    }

    /// A name record moving `name` (of `kind`, in `scope`) to `thing`.
    pub(crate) fn name(
        &self,
        kind: SystemKind,
        scope: Option<ScopeId>,
        name: &str,
        thing: [u8; 32],
        parents: &[RecordId],
    ) -> Vec<u8> {
        self.make(RecordKind::Name, parents, |c| {
            c.stated = Some(Stated {
                kind,
                scope,
                name: String::from(name),
                thing: Some(thing),
                lease: false,
            });
        })
    }

    /// A credential binding of `key` to `principal`, until `exp` if given.
    pub(crate) fn binding(
        &self,
        principal: PrincipalId,
        key: [u8; 32],
        exp: Option<u64>,
        parents: &[RecordId],
    ) -> Vec<u8> {
        self.make(RecordKind::Binding, parents, |c| {
            c.sub = Some(SubjectText::Who(Who::local(principal)));
            c.cnf = Some(CoseKey::Ed25519(key));
            c.exp = exp;
        })
    }

    /// `principal` made a member of `group`.
    pub(crate) fn group_member(
        &self,
        principal: Who,
        group: [u8; 32],
        parents: &[RecordId],
    ) -> Vec<u8> {
        self.make(RecordKind::GroupMember, parents, |c| {
            c.sub = Some(SubjectText::Who(principal));
            c.target = Some(Target::Resource(crate::model::Resource {
                scope: None,
                kind: crate::model::Kind::System(SystemKind::Group),
                id: crate::model::ResourceId::Bytes(group),
                sub: None,
            }));
        })
    }

    /// A grant to `subject` of `actions` on `target`, constrained by `conditions` (whose
    /// `until` and `not_before` are its `exp` and `nbf`) and `terms`.
    pub(crate) fn grant(
        &self,
        subject: SubjectText,
        actions: &[Action],
        target: Target,
        conditions: Conditions,
        terms: GrantTerms,
        parents: &[RecordId],
    ) -> Vec<u8> {
        self.make(RecordKind::Grant, parents, |c| {
            c.sub = Some(subject);
            c.actions = Some(actions.iter().cloned().collect::<BTreeSet<_>>());
            c.target = Some(target);
            c.exp = conditions.until;
            c.nbf = conditions.not_before;
            let rest = Conditions {
                until: None,
                not_before: None,
                ..conditions
            };
            c.conditions = (rest != Conditions::default()).then_some(rest);
            c.terms = (terms != GrantTerms::default()).then_some(terms);
        })
    }

    /// A delegation to `audience` of `actions` on `target` until `until`, narrowing `under` if
    /// it is passed on.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn delegation(
        &self,
        audience: Who,
        actions: &[Action],
        target: Target,
        until: u64,
        conditions: Conditions,
        under: Option<RecordId>,
        parents: &[RecordId],
    ) -> Vec<u8> {
        self.make(RecordKind::Delegation, parents, |c| {
            c.may_act = Some(audience);
            c.actions = Some(actions.iter().cloned().collect::<BTreeSet<_>>());
            c.target = Some(target);
            c.exp = Some(until);
            c.nbf = conditions.not_before;
            let rest = Conditions {
                until: None,
                not_before: None,
                ..conditions
            };
            c.conditions = (rest != Conditions::default()).then_some(rest);
            c.under = under;
        })
    }

    /// A taking back of `ends` (kind 9): removing a node is the taking back of its membership
    /// grants (`spec/model.md`, section 6).
    pub fn taking_back(&self, ends: &[RecordId], parents: &[RecordId]) -> Vec<u8> {
        let mut ends = ends.to_vec();
        ends.sort();
        ends.dedup();
        self.make(RecordKind::TakingBack, parents, |c| c.ends = Some(ends))
    }

    /// A sealed value (kind 16) of the secret `secret`, written at `iat`.
    pub(crate) fn sealed(
        &self,
        secret: [u8; 32],
        seal: crate::record::Seal,
        iat: u64,
        parents: &[RecordId],
    ) -> Vec<u8> {
        self.make(RecordKind::Sealed, parents, |c| {
            c.sub = Some(SubjectText::Who(Who::local(PrincipalId(secret))));
            c.iat = Some(iat);
            c.seal = Some(seal);
        })
    }

    /// A secret version (kind 11): the secret `secret` of scope `scope`, its version `number`,
    /// the sealed value whose record id is `value`, written at `iat`.
    pub(crate) fn secret_version(
        &self,
        scope: ScopeId,
        secret: [u8; 32],
        number: u64,
        value: RecordId,
        iat: u64,
        parents: &[RecordId],
    ) -> Vec<u8> {
        self.make(RecordKind::SecretVersion, parents, |c| {
            c.target = Some(Target::Resource(crate::model::Resource {
                scope: Some(scope),
                kind: crate::model::Kind::System(SystemKind::Secret),
                id: crate::model::ResourceId::Bytes(secret),
                sub: None,
            }));
            c.iat = Some(iat);
            c.version = Some(crate::record::VersionClaim { number, value });
        })
    }

    /// The issuer's sealing key for its credential that signs this record.
    pub(crate) fn sealing_key(&self, x25519: [u8; 32], parents: &[RecordId]) -> Vec<u8> {
        self.make(RecordKind::SealingKey, parents, |c| {
            c.cnf = Some(CoseKey::X25519(x25519));
        })
    }

    /// A context (`spec/credentials.md`, section 3): this node, for the box of `audience`, of
    /// `caller`'s request (none: nobody), handed to `instance`, for `user` under `under`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn context(
        &self,
        audience: PrincipalId,
        caller: Option<Who>,
        user: Option<Who>,
        under: Option<RecordId>,
        instance: &str,
        iat: u64,
        cti: [u8; 16],
        parents: &[RecordId],
    ) -> Vec<u8> {
        self.make(RecordKind::Context, parents, |c| {
            c.sub = user.or(caller).map(SubjectText::Who);
            c.aud = Some(Who::local(audience));
            c.iat = Some(iat);
            c.exp = Some(iat.saturating_add(crate::handed::CONTEXT_LIFE));
            c.cti = Some(cti.to_vec());
            c.under = under;
            c.act = Some(Act {
                instance: Some(String::from(instance)),
                caller,
            });
        })
    }

    /// An instance statement (`spec/credentials.md`): `key` is instance `instance` of `service`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn instance(
        &self,
        service: PrincipalId,
        key: [u8; 32],
        instance: &str,
        iat: u64,
        exp: u64,
        parents: &[RecordId],
    ) -> Vec<u8> {
        self.make(RecordKind::Instance, parents, |c| {
            c.sub = Some(SubjectText::Who(Who::local(service)));
            c.cnf = Some(CoseKey::Ed25519(key));
            c.iat = Some(iat);
            c.exp = Some(exp);
            c.act = Some(Act {
                instance: Some(String::from(instance)),
                caller: Some(Who::local(service)),
            });
        })
    }
}
