//! The laws of a rooted mesh (decision 0059), as property tests and a few examples: the mesh id
//! is the owner key's and the nonce's, the owner admits anywhere in its mesh and nobody else may
//! sign as it, and grants of kinds 4 and 5 merge and order as every grant does.

mod common;

use bramble_membership::{Error, Grant, GrantKind, GrantSet, Issuer, OwnerSecret};
use common::{
    NONCE, OWNER, config, forge_owner_add, history, key, node, owner, rooted_history, run,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(config())]

    /// Law 1: same key, same mesh. Two roots of one owner key and nonce, made apart, are one
    /// mesh and merge to one set; another key or another nonce is another mesh.
    #[test]
    fn same_key_same_mesh(a in any::<[u8; 32]>(), b in any::<[u8; 32]>(), n in any::<[u8; 32]>(), m in any::<[u8; 32]>()) {
        let here = GrantSet::root(&OwnerSecret::from_bytes(&a), n);
        let there = GrantSet::root(&OwnerSecret::from_bytes(&a), n);
        prop_assert_eq!(here.mesh(), there.mesh());
        let mut merged = here.clone();
        prop_assert_eq!(merged.merge(&there), Ok(()));
        prop_assert_eq!(&merged, &here);
        prop_assert_eq!(here.owner(), Some(OwnerSecret::from_bytes(&a).owner_key()));
        let other = GrantSet::root(&OwnerSecret::from_bytes(&b), m);
        if OwnerSecret::from_bytes(&a).owner_key() != OwnerSecret::from_bytes(&b).owner_key() || n != m {
            prop_assert_ne!(other.mesh(), here.mesh());
            prop_assert_eq!(merged.merge(&other), Err(Error::WrongMesh));
        }
    }

    /// Law 2: a rooted seed admits nobody, and no set of a rooted history counts the owner key
    /// as a member.
    #[test]
    fn the_owner_is_never_a_member(h in rooted_history()) {
        prop_assert!(GrantSet::root(&owner(), NONCE).resolve().is_empty());
        let r = run(&h);
        for set in r.replicas.iter().chain([&r.union]) {
            prop_assert!(set.resolve().iter().all(|m| m.as_bytes() != owner().owner_key().as_bytes()));
        }
    }

    /// Law 3: the owner admits anywhere in its mesh: for every set of a rooted history, any one
    /// of its grants as the parent (one grant is an antichain), and any node not the owner key,
    /// the owner add is admissible there and in every superset, and makes its subject a member.
    #[test]
    fn the_owner_admits_anywhere(h in rooted_history(), pick in any::<usize>(), subject in 1..=99u8) {
        prop_assume!(subject != OWNER);
        let r = run(&h);
        let set = &r.replicas[pick % r.replicas.len()];
        let grants: Vec<&Grant> = set.iter().collect();
        let parent = grants[pick % grants.len()].id();
        let add = Grant::decode(&forge_owner_add(OWNER, set.mesh(), &[parent], node(subject))).unwrap();
        for target in [set, &r.union] {
            let mut target = target.clone();
            prop_assert!(target.insert(add.clone()).is_ok());
            prop_assert!(target.resolve().contains(&node(subject)));
        }
    }

    /// Law 4: only the owner. An owner add signed by any other key is refused in a rooted mesh,
    /// and every owner add is refused in a claimed one.
    #[test]
    fn only_the_owner_admits(h in history(), r_h in rooted_history(), signer in 1..=99u8, subject in 1..=99u8) {
        let rooted = run(&r_h).union;
        let claimed = run(&common::History { rooted: false, ops: h.ops }).union;
        let seed = |s: &GrantSet| s.iter().next().unwrap().id();
        if signer != OWNER {
            let forged = Grant::decode(&forge_owner_add(signer, rooted.mesh(), &[seed(&rooted)], node(subject))).unwrap();
            prop_assert_eq!(rooted.clone().insert(forged), Err(Error::NotOwner));
        }
        let in_claimed = Grant::decode(&forge_owner_add(OWNER, claimed.mesh(), &[seed(&claimed)], node(subject))).unwrap();
        prop_assert_eq!(claimed.clone().insert(in_claimed), Err(Error::NotOwner));
        prop_assert_eq!(claimed.clone().admit_as_owner(&owner(), node(subject)), Err(Error::NotOwner));
    }

    /// Law 5: one mesh by construction. Sets grown apart from one rooted seed, by owner adds and
    /// by members' adds with invites, merge to a valid set whose members are the union of
    /// theirs.
    #[test]
    fn groups_are_one_mesh(h in rooted_history()) {
        let r = run(&h);
        let mut members = std::collections::BTreeSet::new();
        for set in &r.replicas {
            members.extend(set.resolve().iter().copied());
        }
        let union: std::collections::BTreeSet<_> = r.union.resolve().iter().copied().collect();
        prop_assert_eq!(union, members);
        let decoded = GrantSet::decode(&r.union.to_bytes());
        prop_assert_eq!(decoded.as_ref(), Ok(&r.union));
    }
}

/// An admission: a rooted seed and one owner add with the seed as its one parent; the subject
/// is a member of it alone, and no one else is.
#[test]
fn an_admission_makes_one_member() {
    let set = GrantSet::admission(&owner(), NONCE, node(2)).unwrap();
    let grants: Vec<&Grant> = set.iter().collect();
    assert_eq!(grants.len(), 2);
    assert!(matches!(grants[0].kind(), GrantKind::Root { nonce, .. } if *nonce == NONCE));
    assert!(matches!(grants[0].issuer(), Issuer::Owner(o) if o == owner().owner_key()));
    assert!(matches!(grants[1].kind(), GrantKind::OwnerAdd { subject, .. } if *subject == node(2)));
    assert_eq!(grants[1].parents(), [grants[0].id()]);
    assert_eq!(set.resolve().iter().copied().collect::<Vec<_>>(), [node(2)]);
    assert_eq!(set.to_bytes().len(), 341);
    // The owner key itself is never admitted, by the owner or by a member.
    assert_eq!(
        GrantSet::admission(
            &owner(),
            NONCE,
            bramble_membership::NodeId::from_bytes(*owner().owner_key().as_bytes()).unwrap()
        ),
        Err(Error::OwnerAsNode)
    );
    // Admitting a member again is refused when authoring, as for `admit`.
    let mut again = set.clone();
    assert_eq!(
        again.admit_as_owner(&owner(), node(2)),
        Err(Error::AlreadyMember)
    );
    // Another owner's key may not admit here.
    let other = OwnerSecret::from_bytes(&[0x0f; 32]);
    assert_eq!(again.admit_as_owner(&other, node(3)), Err(Error::NotOwner));
    // A member admitted by the owner invites and admits as any member does.
    let invite = again.invite(&key(2), [1; 16]).unwrap();
    again.admit(&key(2), &invite, node(3)).unwrap();
    assert!(again.resolve().contains(&node(3)));
}

/// Rooted histories reach what the laws are about: groups apart, members by owner adds and by
/// invites, and syncs that join them.
#[test]
fn rooted_histories_reach_both_kinds_of_add() {
    use proptest::strategy::{Strategy, ValueTree};
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let (mut owner_adds, mut adds) = (0, 0);
    for _ in 0..64 {
        let h = rooted_history().new_tree(&mut runner).unwrap().current();
        let r = run(&h);
        for grant in r.union.iter() {
            match grant.kind() {
                GrantKind::OwnerAdd { .. } => owner_adds += 1,
                GrantKind::Add { .. } => adds += 1,
                _ => {}
            }
        }
    }
    assert!(
        owner_adds > 64 && adds > 32,
        "{owner_adds} owner adds, {adds} adds"
    );
}
