//! Shared test helpers: keys, an independent hand encoder for grants and invites, and a
//! generator of membership histories across several replicas.
#![allow(dead_code, reason = "each test binary uses a different part")]

use bramble_membership::{GrantId, GrantSet, Invite, MeshId, NodeId, OwnerSecret, SecretKey};
use ed25519_dalek::{Signer as _, SigningKey};
use proptest::prelude::*;
use proptest::test_runner::Config;

pub(crate) const GRANT_SIGNATURE: &[u8] = b"bramble-membership grant signature\0";
pub(crate) const INVITE_SIGNATURE: &[u8] = b"bramble-membership invite signature\0";

/// Keys used by histories are `key(1)` to `key(KEYS)`. `key(1)` founds the mesh.
pub(crate) const KEYS: u8 = 6;
/// A key no history ever admits.
pub(crate) const OUTSIDER: u8 = 99;
pub(crate) const REPLICAS: usize = 3;
pub(crate) const NONCE: [u8; 32] = [0x5e; 32];

pub(crate) fn key(i: u8) -> SecretKey {
    SecretKey::from_bytes(&[i; 32])
}

pub(crate) fn node(i: u8) -> NodeId {
    key(i).node_id()
}

/// 64 cases unless `PROPTEST_CASES` says otherwise. No failure files: the wasm runs have no
/// file system, and failing seeds are printed anyway.
pub(crate) fn config() -> Config {
    let cases = match std::env::var("PROPTEST_CASES") {
        Ok(_) => Config::default().cases,
        Err(_) => 64,
    };
    Config {
        cases,
        failure_persistence: None,
        ..Config::default()
    }
}

// ---- The hand encoder. Written from docs/protocol.md, independent of the crate. ----

fn signing(i: u8) -> SigningKey {
    SigningKey::from_bytes(&[i; 32])
}

/// Appends the signature of `signer` over `domain || body` to `body`.
pub(crate) fn sign_onto(signer: u8, domain: &[u8], mut body: Vec<u8>) -> Vec<u8> {
    let mut message = domain.to_vec();
    message.extend_from_slice(&body);
    body.extend_from_slice(&signing(signer).sign(&message).to_bytes());
    body
}

/// Like [`sign_onto`], but derives the signing nonce from `nonce_key` instead of the key's
/// own hash prefix. The result is a second valid signature over the same message.
pub(crate) fn sign_onto_with_nonce(
    signer: u8,
    domain: &[u8],
    mut body: Vec<u8>,
    nonce_key: [u8; 32],
) -> Vec<u8> {
    use ed25519_dalek::hazmat::{ExpandedSecretKey, raw_sign};
    let mut expanded = ExpandedSecretKey::from(&[signer; 32]);
    expanded.hash_prefix = nonce_key;
    let mut message = domain.to_vec();
    message.extend_from_slice(&body);
    let signature = raw_sign::<sha2::Sha512>(&expanded, &message, &signing(signer).verifying_key());
    body.extend_from_slice(&signature.to_bytes());
    body
}

pub(crate) fn forge_invite(signer: u8, mesh: MeshId, token: [u8; 16]) -> Vec<u8> {
    let mut body = vec![1];
    body.extend_from_slice(mesh.as_bytes());
    body.extend_from_slice(node(signer).as_bytes());
    body.extend_from_slice(&token);
    sign_onto(signer, INVITE_SIGNATURE, body)
}

/// The body of a non-seed grant up to and including its parents. Parents are written in the
/// order given.
pub(crate) fn body_head(kind: u8, signer: u8, mesh: MeshId, parents: &[GrantId]) -> Vec<u8> {
    let mut body = vec![1, kind];
    body.extend_from_slice(mesh.as_bytes());
    body.extend_from_slice(node(signer).as_bytes());
    body.extend_from_slice(&u16::try_from(parents.len()).unwrap().to_be_bytes());
    for parent in parents {
        body.extend_from_slice(parent.as_bytes());
    }
    body
}

fn sorted(parents: &[GrantId]) -> Vec<GrantId> {
    let mut parents = parents.to_vec();
    parents.sort();
    parents.dedup();
    parents
}

pub(crate) fn forge_add(
    signer: u8,
    mesh: MeshId,
    parents: &[GrantId],
    subject: NodeId,
    invite: &[u8],
) -> Vec<u8> {
    let mut body = body_head(2, signer, mesh, &sorted(parents));
    body.extend_from_slice(subject.as_bytes());
    body.extend_from_slice(&u16::try_from(invite.len()).unwrap().to_be_bytes());
    body.extend_from_slice(invite);
    sign_onto(signer, GRANT_SIGNATURE, body)
}

pub(crate) fn forge_remove(
    signer: u8,
    mesh: MeshId,
    parents: &[GrantId],
    subject: NodeId,
) -> Vec<u8> {
    let mut body = body_head(3, signer, mesh, &sorted(parents));
    body.extend_from_slice(subject.as_bytes());
    sign_onto(signer, GRANT_SIGNATURE, body)
}

// ---- Histories. ----

/// The owner key of rooted histories: `[OWNER; 32]`, as the vectors' owner.
pub(crate) const OWNER: u8 = 0x0e;

pub(crate) fn owner() -> OwnerSecret {
    OwnerSecret::from_bytes(&[OWNER; 32])
}

pub(crate) fn forge_owner_add(
    signer: u8,
    mesh: MeshId,
    parents: &[GrantId],
    subject: NodeId,
) -> Vec<u8> {
    let mut body = body_head(5, signer, mesh, &sorted(parents));
    body.extend_from_slice(subject.as_bytes());
    sign_onto(signer, GRANT_SIGNATURE, body)
}

pub(crate) fn forge_root(signer: u8, nonce: [u8; 32]) -> Vec<u8> {
    let mut body = vec![1, 4];
    body.extend_from_slice(node(signer).as_bytes());
    body.extend_from_slice(&0u16.to_be_bytes());
    body.extend_from_slice(&nonce);
    sign_onto(signer, GRANT_SIGNATURE, body)
}

/// One step of a history. Indices are reduced modulo whatever they index.
#[derive(Clone, Debug)]
pub(crate) enum Op {
    /// A member of `replica` issues an invite with a token from a small range, so tokens repeat.
    Invite { replica: u8, issuer: u8, token: u8 },
    /// A member of `replica` admits key `subject` with one of the invites issued so far, in any
    /// replica. The same invite used in two replicas before they sync is a duplicate token.
    Admit {
        replica: u8,
        issuer: u8,
        invite: u8,
        subject: u8,
    },
    /// The owner admits key `subject` in `replica`, its heads as parents (decision 0059). Refused
    /// in a claimed mesh, which has no owner key.
    OwnerAdmit { replica: u8, subject: u8 },
    /// `to` merges what `from` holds.
    Sync { from: u8, to: u8 },
}

/// A history: whether the mesh is rooted (every replica starts from the owner's rooted seed and
/// nothing else) or claimed (by `key(1)`), and its steps.
#[derive(Clone, Debug)]
pub(crate) struct History {
    pub(crate) rooted: bool,
    pub(crate) ops: Vec<Op>,
}

fn op() -> impl Strategy<Value = Op> {
    let replica = 0..REPLICAS as u8;
    prop_oneof![
        2 => (replica.clone(), any::<u8>(), 0..3u8)
            .prop_map(|(replica, issuer, token)| Op::Invite { replica, issuer, token }),
        4 => (replica.clone(), any::<u8>(), any::<u8>(), 1..=KEYS).prop_map(
            |(replica, issuer, invite, subject)| Op::Admit { replica, issuer, invite, subject }
        ),
        1 => (replica.clone(), 1..=KEYS)
            .prop_map(|(replica, subject)| Op::OwnerAdmit { replica, subject }),
        2 => (replica.clone(), replica)
            .prop_map(|(from, to)| Op::Sync { from, to }),
    ]
}

/// Histories of both kinds of mesh.
pub(crate) fn history() -> impl Strategy<Value = History> {
    (any::<bool>(), proptest::collection::vec(op(), 0..40))
        .prop_map(|(rooted, ops)| History { rooted, ops })
}

/// Histories of rooted meshes only.
pub(crate) fn rooted_history() -> impl Strategy<Value = History> {
    proptest::collection::vec(op(), 0..40).prop_map(|ops| History { rooted: true, ops })
}

/// The outcome of a history: what each replica holds, every invite issued, and their union.
pub(crate) struct Run {
    pub(crate) replicas: Vec<GrantSet>,
    pub(crate) invites: Vec<Invite>,
    pub(crate) union: GrantSet,
}

/// The key of the `pick`-th member of `set`, cycling; `None` while it has none (a rooted mesh
/// before the owner admits anyone).
fn member_key(set: &GrantSet, pick: u8) -> Option<SecretKey> {
    let members: Vec<NodeId> = set.resolve().iter().copied().collect();
    let chosen = *members.get(usize::from(pick) % members.len().max(1))?;
    Some(
        (1..=KEYS)
            .map(key)
            .find(|k| k.node_id() == chosen)
            .expect("every member is one of the history's keys"),
    )
}

pub(crate) fn run(history: &History) -> Run {
    let start = if history.rooted {
        GrantSet::root(&owner(), NONCE)
    } else {
        GrantSet::claim(&key(1), NONCE)
    };
    let mut replicas = vec![start; REPLICAS];
    let mut invites: Vec<Invite> = Vec::new();
    for op in &history.ops {
        match *op {
            Op::Invite {
                replica,
                issuer,
                token,
            } => {
                let set = &replicas[usize::from(replica)];
                let Some(issuer) = member_key(set, issuer) else {
                    continue;
                };
                invites.push(set.invite(&issuer, [token; 16]).unwrap());
            }
            Op::Admit {
                replica,
                issuer,
                invite,
                subject,
            } => {
                if invites.is_empty() {
                    continue;
                }
                let invite = invites[usize::from(invite) % invites.len()].clone();
                let set = &mut replicas[usize::from(replica)];
                let Some(issuer) = member_key(set, issuer) else {
                    continue;
                };
                // Refusals (already a member, token used, inviter not yet known here) are part
                // of normal operation.
                let _ = set.admit(&issuer, &invite, node(subject));
            }
            Op::OwnerAdmit { replica, subject } => {
                // Refused in a claimed mesh, and for a member already.
                let _ = replicas[usize::from(replica)].admit_as_owner(&owner(), node(subject));
            }
            Op::Sync { from, to } => {
                let from = replicas[usize::from(from)].clone();
                replicas[usize::from(to)].merge(&from).unwrap();
            }
        }
    }
    let mut union = replicas[0].clone();
    for replica in &replicas[1..] {
        union.merge(replica).unwrap();
    }
    Run {
        replicas,
        invites,
        union,
    }
}
