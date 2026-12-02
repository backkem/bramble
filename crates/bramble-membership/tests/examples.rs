//! Readable examples of the membership rules, one story each.

mod common;

use bramble_membership::{Error, Grant, GrantKind, GrantSet, MeshId};
use common::{NONCE, forge_remove, key, node};

#[test]
fn claiming_founds_a_mesh_of_one() {
    let set = GrantSet::claim(&key(1), NONCE);
    let seed = set.iter().next().unwrap();
    assert_eq!(set.len(), 1);
    assert_eq!(set.mesh(), MeshId::from_bytes(*seed.id().as_bytes()));
    assert!(seed.parents().is_empty());
    assert_eq!(seed.mesh(), None);
    let members = set.resolve();
    assert_eq!(members.iter().copied().collect::<Vec<_>>(), [node(1)]);
    assert!(members.conflicts().is_empty());
}

#[test]
fn different_nonces_found_different_meshes() {
    let a = GrantSet::claim(&key(1), [1; 32]);
    let mut b = GrantSet::claim(&key(1), [2; 32]);
    assert_ne!(a.mesh(), b.mesh());
    assert_eq!(b.merge(&a), Err(Error::WrongMesh));
    let seed_a = a.iter().next().unwrap().clone();
    assert_eq!(b.insert(seed_a), Err(Error::WrongMesh));
}

#[test]
fn an_invite_admits_one_node_through_any_member() {
    let mut set = GrantSet::claim(&key(1), NONCE);
    let invite = set.invite(&key(1), [1; 16]).unwrap();
    set.admit(&key(1), &invite, node(2)).unwrap();

    // Node 2 is now a member, and can admit someone with an invite node 1 issued.
    let second = set.invite(&key(1), [2; 16]).unwrap();
    let add = set.admit(&key(2), &second, node(3)).unwrap();
    assert_eq!(add.issuer(), node(2));
    assert_eq!(set.resolve().len(), 3);

    // The used token cannot admit another node.
    assert_eq!(set.admit(&key(1), &invite, node(4)), Err(Error::TokenUsed));
    // Nor can a non-member admit anyone, nor can a member be admitted twice.
    let third = set.invite(&key(1), [3; 16]).unwrap();
    assert_eq!(
        set.admit(&key(5), &third, node(4)),
        Err(Error::IssuerNotMember)
    );
    assert_eq!(
        set.admit(&key(1), &third, node(2)),
        Err(Error::AlreadyMember)
    );
    assert_eq!(set.invite(&key(5), [4; 16]), Err(Error::IssuerNotMember));
}

#[test]
fn an_invite_works_only_in_its_own_mesh() {
    let mut ours = GrantSet::claim(&key(1), [1; 32]);
    let theirs = GrantSet::claim(&key(1), [2; 32]);
    let foreign = theirs.invite(&key(1), [1; 16]).unwrap();
    assert_eq!(
        ours.admit(&key(1), &foreign, node(2)),
        Err(Error::WrongMesh)
    );
}

/// One token presented on both sides of a partition. Both nodes stay, and so does everything
/// they did; the conflict is reported so the owner can decide.
#[test]
fn a_token_used_twice_across_a_partition() {
    let base = GrantSet::claim(&key(1), NONCE);
    let invite = base.invite(&key(1), [7; 16]).unwrap();

    let mut left = base.clone();
    let add_2 = left.admit(&key(1), &invite, node(2)).unwrap();
    let mut right = base.clone();
    let add_3 = right.admit(&key(1), &invite, node(3)).unwrap();

    // On the right, node 3 invites node 4 and the founder admits it.
    let invite_4 = right.invite(&key(3), [8; 16]).unwrap();
    let add_4 = right.admit(&key(1), &invite_4, node(4)).unwrap();

    // The partition heals.
    let mut healed = left.clone();
    healed.merge(&right).unwrap();
    let members = healed.resolve();
    assert_eq!(members.iter().copied().collect::<Vec<_>>(), {
        let mut all = vec![node(1), node(2), node(3), node(4)];
        all.sort();
        all
    });
    for add in [&add_2, &add_3, &add_4] {
        assert!(members.is_effective(&add.id()));
    }

    let [conflict] = members.conflicts() else {
        panic!("expected one conflict, got {:?}", members.conflicts())
    };
    assert_eq!(conflict.inviter(), node(1));
    assert_eq!(conflict.token(), [7; 16]);
    let mut adds = vec![add_2.id(), add_3.id()];
    adds.sort();
    assert_eq!(conflict.adds(), adds);
    let mut nodes = vec![node(2), node(3)];
    nodes.sort();
    assert_eq!(conflict.nodes(), nodes);

    // Having seen both uses, no member accepts the token for a third node.
    assert_eq!(
        healed.admit(&key(2), &invite, node(5)),
        Err(Error::TokenUsed)
    );
}

#[test]
fn the_same_node_admitted_twice_is_harmless() {
    // Two members admit the same node concurrently, with the same token.
    let mut base = GrantSet::claim(&key(1), NONCE);
    let first = base.invite(&key(1), [1; 16]).unwrap();
    base.admit(&key(1), &first, node(2)).unwrap();
    let invite = base.invite(&key(1), [2; 16]).unwrap();

    let mut left = base.clone();
    left.admit(&key(1), &invite, node(3)).unwrap();
    let mut right = base.clone();
    right.admit(&key(2), &invite, node(3)).unwrap();
    left.merge(&right).unwrap();

    let members = left.resolve();
    assert_eq!(members.len(), 3);
    assert!(members.conflicts().is_empty());
    assert_eq!(left.heads().count(), 2);
}

#[test]
fn remove_decodes_but_is_not_accepted_yet() {
    let mut set = GrantSet::claim(&key(1), NONCE);
    let invite = set.invite(&key(1), [1; 16]).unwrap();
    let add = set.admit(&key(1), &invite, node(2)).unwrap();

    let remove = Grant::decode(&forge_remove(1, set.mesh(), &[add.id()], node(2))).unwrap();
    assert!(matches!(remove.kind(), GrantKind::Remove { subject, .. } if *subject == node(2)));
    let before = set.clone();
    assert_eq!(set.insert(remove), Err(Error::RemoveNotSupported));
    assert_eq!(set, before);
}

#[test]
fn a_set_starts_only_from_a_seed() {
    let mut set = GrantSet::claim(&key(1), NONCE);
    let invite = set.invite(&key(1), [1; 16]).unwrap();
    let add = set.admit(&key(1), &invite, node(2)).unwrap();
    assert_eq!(GrantSet::from_seed(add.clone()).err(), Some(Error::NotSeed));

    // A set missing the parents of a grant names them.
    let mut other = GrantSet::claim(&key(1), NONCE);
    let second = other.invite(&key(1), [2; 16]).unwrap();
    other.admit(&key(1), &second, node(3)).unwrap();
    let invite_3 = other.invite(&key(3), [3; 16]).unwrap();
    let add_4 = other.admit(&key(3), &invite_3, node(4)).unwrap();
    let mut fresh = GrantSet::from_seed(set.iter().next().unwrap().clone()).unwrap();
    assert_eq!(
        fresh.insert(add_4.clone()),
        Err(Error::MissingParents(add_4.parents().to_vec()))
    );
}

#[test]
fn a_secret_key_round_trips_and_does_not_print() {
    let k = key(1);
    let again = bramble_membership::SecretKey::from_bytes(&k.to_bytes());
    assert_eq!(again.node_id(), k.node_id());
    let shown = format!("{k:?}");
    assert!(!shown.contains("0101010101"), "{shown}");
    assert!(shown.contains(&k.node_id().to_string()));
}
