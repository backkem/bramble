//! Strictness: every malformed or non-canonical encoding is rejected with the right error,
//! and signatures and keys are checked under strict Ed25519 rules.

mod common;

use bramble_membership::{Error, Grant, GrantId, GrantSet, Invite, MeshId, NodeId};
use common::{
    GRANT_SIGNATURE, INVITE_SIGNATURE, NONCE, body_head, forge_invite, key, node, sign_onto,
    sign_onto_with_nonce,
};

/// A set holding a seed and one `Add`, plus that `Add`'s invite bytes.
fn small_set() -> (GrantSet, Vec<u8>) {
    let mut set = GrantSet::claim(&key(1), NONCE);
    let invite = set.invite(&key(1), [1; 16]).unwrap();
    set.admit(&key(1), &invite, node(2)).unwrap();
    (set, invite.as_bytes().to_vec())
}

fn seed_id(set: &GrantSet) -> GrantId {
    set.iter().next().unwrap().id()
}

/// Signs a grant body under the grant domain, so the only fault is the one being tested.
fn signed(body: Vec<u8>) -> Vec<u8> {
    sign_onto(1, GRANT_SIGNATURE, body)
}

fn add_body(mesh: MeshId, parents: &[GrantId], invite: &[u8]) -> Vec<u8> {
    let mut body = body_head(2, 1, mesh, parents);
    body.extend_from_slice(node(3).as_bytes());
    body.extend_from_slice(&u16::try_from(invite.len()).unwrap().to_be_bytes());
    body.extend_from_slice(invite);
    body
}

#[test]
fn malformed_grants_are_rejected() {
    let (set, invite) = small_set();
    let mesh = set.mesh();
    let seed = seed_id(&set);
    let heads: Vec<GrantId> = set.heads().copied().collect();
    let good = add_body(mesh, &heads, &invite);
    assert!(Grant::decode(&signed(good.clone())).is_ok());

    let mut version = good.clone();
    version[0] = 2;
    assert_eq!(
        Grant::decode(&signed(version)),
        Err(Error::UnknownVersion(2))
    );

    for kind in [0u8, 6, 255] {
        let mut unknown = good.clone();
        unknown[1] = kind;
        assert_eq!(
            Grant::decode(&signed(unknown)),
            Err(Error::UnknownKind(kind))
        );
    }

    let mut trailing = signed(good.clone());
    trailing.push(0);
    assert_eq!(Grant::decode(&trailing), Err(Error::TrailingBytes));
    assert_eq!(Grant::decode(&[]), Err(Error::Truncated));

    let (low, high) = if seed < heads[0] {
        (seed, heads[0])
    } else {
        (heads[0], seed)
    };
    let unsorted = add_body(mesh, &[high, low], &invite);
    assert_eq!(Grant::decode(&signed(unsorted)), Err(Error::Parents));
    let duplicate = add_body(mesh, &[low, low], &invite);
    assert_eq!(Grant::decode(&signed(duplicate)), Err(Error::Parents));
    let orphan = add_body(mesh, &[], &invite);
    assert_eq!(Grant::decode(&signed(orphan)), Err(Error::Parents));

    // A seed that names a parent.
    let mut seed_with_parent = vec![1, 1];
    seed_with_parent.extend_from_slice(node(1).as_bytes());
    seed_with_parent.extend_from_slice(&1u16.to_be_bytes());
    seed_with_parent.extend_from_slice(seed.as_bytes());
    seed_with_parent.extend_from_slice(&NONCE);
    assert_eq!(
        Grant::decode(&signed(seed_with_parent)),
        Err(Error::Parents)
    );

    // An invite whose length prefix is one short or one long.
    let mut short = add_body(mesh, &heads, &invite);
    let at = short.len() - invite.len() - 1;
    short[at] -= 1;
    assert!(Grant::decode(&signed(short)).is_err());
}

#[test]
fn malformed_invites_are_rejected() {
    let mesh = MeshId::from_bytes([4; 32]);
    let good = forge_invite(1, mesh, [5; 16]);
    let invite = Invite::decode(&good).unwrap();
    assert_eq!(
        (invite.mesh(), invite.issuer(), invite.token()),
        (mesh, node(1), [5; 16])
    );

    let body = &good[..81];
    let mut version = body.to_vec();
    version[0] = 9;
    assert_eq!(
        Invite::decode(&sign_onto(1, INVITE_SIGNATURE, version)),
        Err(Error::UnknownVersion(9))
    );
    let mut trailing = good.clone();
    trailing.push(0);
    assert_eq!(Invite::decode(&trailing), Err(Error::TrailingBytes));
    assert_eq!(Invite::decode(&good[..144]), Err(Error::Truncated));
    // Signed by someone other than the named issuer.
    assert_eq!(
        Invite::decode(&sign_onto(2, INVITE_SIGNATURE, body.to_vec())),
        Err(Error::BadSignature)
    );
}

#[test]
fn signatures_are_domain_separated() {
    let (set, invite) = small_set();
    let heads: Vec<GrantId> = set.heads().copied().collect();
    let body = add_body(set.mesh(), &heads, &invite);
    // The right key and body, signed under the invite domain or none at all.
    assert_eq!(
        Grant::decode(&sign_onto(1, INVITE_SIGNATURE, body.clone())),
        Err(Error::BadSignature)
    );
    assert_eq!(
        Grant::decode(&sign_onto(1, b"", body)),
        Err(Error::BadSignature)
    );
    let invite_body = invite[..81].to_vec();
    assert_eq!(
        Invite::decode(&sign_onto(1, GRANT_SIGNATURE, invite_body)),
        Err(Error::BadSignature)
    );
}

/// The group order L, little-endian.
const L: [u8; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
];

/// `s + L` verifies under lax Ed25519 rules. Strict rules reject it.
#[test]
fn non_canonical_signatures_are_rejected() {
    let (set, invite) = small_set();
    for bytes in set.iter().map(|g| g.as_bytes().to_vec()).chain([invite]) {
        let mut malleated = bytes.clone();
        let s_at = malleated.len() - 32;
        let mut carry = 0u16;
        for (byte, l) in malleated[s_at..].iter_mut().zip(L) {
            let sum = u16::from(*byte) + u16::from(l) + carry;
            *byte = sum as u8;
            carry = sum >> 8;
        }
        assert_eq!(carry, 0);
        let result = if bytes.len() == 145 {
            Invite::decode(&malleated).err()
        } else {
            Grant::decode(&malleated).err()
        };
        assert_eq!(result, Some(Error::BadSignature));
    }
}

/// The field prime p, little-endian.
const P: [u8; 32] = {
    let mut p = [0xff; 32];
    p[0] = 0xed;
    p[31] = 0x7f;
    p
};

#[test]
fn weak_and_non_canonical_keys_are_rejected() {
    let mut identity = [0; 32];
    identity[0] = 1;
    let mut minus_one = P;
    minus_one[0] = 0xec;
    // Points of small order.
    for weak in [identity, [0; 32], minus_one] {
        assert_eq!(NodeId::from_bytes(weak), Err(Error::BadKey), "{weak:?}");
    }
    // Every y in p..2^255, with either sign bit.
    for k in 0..19u8 {
        for sign in [0, 0x80] {
            let mut y = P;
            y[0] = 0xed + k;
            y[31] |= sign;
            assert_eq!(NodeId::from_bytes(y), Err(Error::BadKey), "{y:?}");
        }
    }
    assert_eq!(NodeId::from_bytes(*node(1).as_bytes()), Ok(node(1)));
}

#[test]
fn a_grant_from_a_weak_key_is_rejected() {
    let (set, invite) = small_set();
    let heads: Vec<GrantId> = set.heads().copied().collect();
    let mut body = add_body(set.mesh(), &heads, &invite);
    // Replace the issuer with the identity point.
    let mut identity = [0; 32];
    identity[0] = 1;
    body[34..66].copy_from_slice(&identity);
    assert_eq!(Grant::decode(&signed(body)), Err(Error::BadKey));
}

#[test]
fn grant_sets_decode_only_in_canonical_form() {
    let (mut set, _) = small_set();
    let more = set.invite(&key(2), [2; 16]).unwrap();
    set.admit(&key(2), &more, node(3)).unwrap();
    let grants: Vec<Vec<u8>> = set.iter().map(|g| g.as_bytes().to_vec()).collect();
    let encode = |order: &[&Vec<u8>], count: u32| {
        let mut out = vec![1];
        out.extend_from_slice(&count.to_be_bytes());
        for g in order {
            out.extend_from_slice(&u32::try_from(g.len()).unwrap().to_be_bytes());
            out.extend_from_slice(g);
        }
        out
    };
    let canonical: Vec<&Vec<u8>> = grants.iter().collect();
    assert_eq!(encode(&canonical, 3), set.to_bytes());
    assert_eq!(GrantSet::decode(&encode(&canonical, 3)), Ok(set.clone()));

    let repeated = [&grants[0], &grants[1], &grants[1], &grants[2]];
    assert_eq!(
        GrantSet::decode(&encode(&repeated, 4)),
        Err(Error::NotCanonical)
    );
    let parents_last = [&grants[0], &grants[2], &grants[1]];
    assert!(matches!(
        GrantSet::decode(&encode(&parents_last, 3)),
        Err(Error::MissingParents(_))
    ));
    let no_seed = [&grants[1], &grants[2]];
    assert_eq!(GrantSet::decode(&encode(&no_seed, 2)), Err(Error::NotSeed));
    assert_eq!(GrantSet::decode(&encode(&[], 0)), Err(Error::NotSeed));
    assert_eq!(
        GrantSet::decode(&encode(&canonical, 2)),
        Err(Error::TrailingBytes)
    );
    assert_eq!(
        GrantSet::decode(&encode(&canonical, 4)),
        Err(Error::Truncated)
    );
    let mut version = encode(&canonical, 3);
    version[0] = 0;
    assert_eq!(GrantSet::decode(&version), Err(Error::UnknownVersion(0)));
}

/// Two concurrent grants at the same depth must appear in ascending id order.
#[test]
fn grant_sets_order_siblings_by_id() {
    let mut base = GrantSet::claim(&key(1), NONCE);
    let a = base.invite(&key(1), [1; 16]).unwrap();
    let b = base.invite(&key(1), [2; 16]).unwrap();
    let mut left = base.clone();
    let add_a = left.admit(&key(1), &a, node(2)).unwrap();
    let add_b = base.admit(&key(1), &b, node(3)).unwrap();
    left.merge(&base).unwrap();
    let seed = left.iter().next().unwrap().as_bytes().to_vec();
    let (low, high) = if add_a.id() < add_b.id() {
        (add_a, add_b)
    } else {
        (add_b, add_a)
    };
    let encode = |order: [&[u8]; 3]| {
        let mut out = vec![1];
        out.extend_from_slice(&3u32.to_be_bytes());
        for g in order {
            out.extend_from_slice(&u32::try_from(g.len()).unwrap().to_be_bytes());
            out.extend_from_slice(g);
        }
        out
    };
    assert_eq!(
        encode([&seed, low.as_bytes(), high.as_bytes()]),
        left.to_bytes()
    );
    assert_eq!(
        GrantSet::decode(&encode([&seed, high.as_bytes(), low.as_bytes()])),
        Err(Error::NotCanonical)
    );
}

/// When two valid signatures exist for one statement, every set keeps the lower bytes, so
/// merge stays exact set union.
#[test]
fn one_statement_two_signatures_keeps_the_lower() {
    let (set, _) = small_set();
    let heads: Vec<GrantId> = set.heads().copied().collect();
    let fresh = forge_invite(1, set.mesh(), [3; 16]);
    let body = add_body(set.mesh(), &heads, &fresh);
    // The issuer signs the same body twice with different signing nonces: both verify.
    let one = Grant::decode(&signed(body.clone())).unwrap();
    let two = Grant::decode(&sign_onto_with_nonce(1, GRANT_SIGNATURE, body, [0x42; 32])).unwrap();
    assert_ne!(one.as_bytes(), two.as_bytes());
    assert_eq!(
        one.id(),
        two.id(),
        "the id covers the statement, not the signature"
    );
    let (low, high) = if one.as_bytes() < two.as_bytes() {
        (one, two)
    } else {
        (two, one)
    };

    let mut a = set.clone();
    assert_eq!(a.insert(high.clone()), Ok(true));
    assert_eq!(a.insert(low.clone()), Ok(false), "not a new grant");
    let mut b = set.clone();
    assert_eq!(b.insert(low.clone()), Ok(true));
    assert_eq!(b.insert(high.clone()), Ok(false));
    assert_eq!(a, b);
    assert_eq!(a.get(&low.id()).unwrap().as_bytes(), low.as_bytes());

    let mut with_high = set.clone();
    with_high.insert(high).unwrap();
    let mut with_low = set.clone();
    with_low.insert(low).unwrap();
    let mut ab = with_high.clone();
    ab.merge(&with_low).unwrap();
    let mut ba = with_low.clone();
    ba.merge(&with_high).unwrap();
    assert_eq!(ab, ba);
    assert_eq!(ab.to_bytes(), ba.to_bytes());
    assert_eq!(with_high.digest(), with_low.digest());
}

/// A rooted seed (kind 4) and an owner add (kind 5) are read strictly: a seed's shape with no
/// parents, an owner add's with at least one, a valid owner key as issuer, signed by it, and
/// nothing after (decision 0059).
#[test]
fn rooted_seeds_and_owner_adds_are_strict() {
    const OWNER: u8 = 0x0e;
    let root_body = |count: u16| {
        let mut body = vec![1u8, 4];
        body.extend_from_slice(node(OWNER).as_bytes());
        body.extend_from_slice(&count.to_be_bytes());
        for _ in 0..count {
            body.extend_from_slice(&[7; 32]);
        }
        body.extend_from_slice(&NONCE);
        body
    };
    let root = sign_onto(OWNER, GRANT_SIGNATURE, root_body(0));
    let seed = Grant::decode(&root).unwrap();
    let set = GrantSet::from_seed(seed.clone()).unwrap();
    assert_eq!(
        set.owner().map(|o| *o.as_bytes()),
        Some(*node(OWNER).as_bytes())
    );
    // A rooted seed with a parent.
    assert_eq!(
        Grant::decode(&sign_onto(OWNER, GRANT_SIGNATURE, root_body(1))),
        Err(Error::Parents)
    );
    // Signed by another key than its issuer field names.
    assert_eq!(
        Grant::decode(&sign_onto(1, GRANT_SIGNATURE, root_body(0))),
        Err(Error::BadSignature)
    );
    // A small-order point as the owner key.
    let mut weak = root_body(0);
    weak[2..34].copy_from_slice(&[0; 32]);
    assert_eq!(
        Grant::decode(&sign_onto(OWNER, GRANT_SIGNATURE, weak)),
        Err(Error::BadKey)
    );
    // A byte more, or one less.
    let mut longer = root.clone();
    longer.push(0);
    assert!(Grant::decode(&longer).is_err());
    assert!(Grant::decode(&root[..root.len() - 1]).is_err());

    // An owner add: the layout of a remove, kind 5.
    let add_body = |parents: &[GrantId], subject: NodeId| {
        let mut body = body_head(5, OWNER, set.mesh(), parents);
        body.extend_from_slice(subject.as_bytes());
        body
    };
    let good = sign_onto(OWNER, GRANT_SIGNATURE, add_body(&[seed.id()], node(2)));
    assert_eq!(good.len(), 196);
    assert!(set.clone().insert(Grant::decode(&good).unwrap()).is_ok());
    assert_eq!(
        Grant::decode(&sign_onto(OWNER, GRANT_SIGNATURE, add_body(&[], node(2)))),
        Err(Error::Parents)
    );
    let mut bad_subject = add_body(&[seed.id()], node(2));
    let at = bad_subject.len() - 32;
    bad_subject[at..].copy_from_slice(&[0; 32]);
    assert_eq!(
        Grant::decode(&sign_onto(OWNER, GRANT_SIGNATURE, bad_subject)),
        Err(Error::BadKey)
    );
    // Signed under another domain than a grant.s (an invite.s): refused.
    let as_invite = sign_onto(OWNER, INVITE_SIGNATURE, add_body(&[seed.id()], node(2)));
    assert_eq!(Grant::decode(&as_invite), Err(Error::BadSignature));
    // A rooted seed is never inserted into a set: a second seed is another mesh.
    let other = bramble_membership::OwnerSecret::from_bytes(&[OWNER; 32]);
    let second = GrantSet::root(&other, [1; 32])
        .iter()
        .next()
        .unwrap()
        .clone();
    assert_eq!(set.clone().insert(second), Err(Error::WrongMesh));
    assert_eq!(set.clone().insert(seed), Ok(false));
}
