//! A box's records read back at its start (`Core::restore`; decision 0081, section 3): restoring
//! in any order is inserting in order, and a value that did not keep leaves the box incomplete
//! and says which.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
extern crate std;

use std::sync::OnceLock;

use proptest::prelude::*;

use super::NOW;
use super::fixture::{Key, every_kind};
use super::resolution::{
    bound_twice, different_rank, ended_key, equal_rank, left_for_good, named_twice,
    saw_and_did_not, sealed_twice,
};
use crate::hook::{Addresses, Core, Inserted, MeshId, RecordId, Sign as _, record_id};

/// Record sets of every kind and every case of resolution, each in the order it was made.
fn sets() -> &'static [Vec<Vec<u8>>] {
    static SETS: OnceLock<Vec<Vec<Vec<u8>>>> = OnceLock::new();
    SETS.get_or_init(|| {
        alloc::vec![
            every_kind().mesh.made,
            saw_and_did_not().mesh.made,
            different_rank().mesh.made,
            equal_rank("").mesh.made,
            bound_twice().mesh.made,
            named_twice().mesh.made,
            sealed_twice().mesh.made,
            ended_key().mesh.made,
            left_for_good().mesh.made,
        ]
    })
}

fn mesh_of(records: &[Vec<u8>]) -> MeshId {
    // A seed's id does not depend on the mesh it is read in.
    let seed = record_id(MeshId::from_bytes([0; 32]), &records[0]).unwrap();
    MeshId::from_bytes(*seed.as_bytes())
}

fn id_of(mesh: MeshId, record: &[u8]) -> RecordId {
    record_id(mesh, record).unwrap()
}

fn fresh(mesh: MeshId) -> Core {
    Core::new(
        mesh,
        Box::new(Key::of("this box")),
        Addresses::default(),
        NOW - 3_600_000,
    )
}

fn in_order(records: &[Vec<u8>]) -> Core {
    let mut core = fresh(mesh_of(records));
    for r in records {
        assert!(matches!(core.insert(r), Ok(Inserted::New(_))));
    }
    core
}

/// The records as a box keeps them, `(id, value)`, in the order `order` gives.
fn kept(mesh: MeshId, records: &[Vec<u8>], order: &[usize]) -> Vec<([u8; 32], Vec<u8>)> {
    order
        .iter()
        .map(|&k| (*id_of(mesh, &records[k]).as_bytes(), records[k].clone()))
        .collect()
}

fn restore(core: &mut Core, kept: &[([u8; 32], Vec<u8>)]) -> Vec<String> {
    core.restore(kept.iter().map(|(k, v)| (&k[..], v.as_slice())))
}

/// Two cores alike in every way a box reads: the set's bytes, its resolution, and the face.
fn alike(a: &Core, b: &Core) {
    assert_eq!(a.set().encode(), b.set().encode());
    assert!(
        a.set().resolution() == b.set().resolution(),
        "the resolution"
    );
    assert_eq!(a.digest(), b.digest());
    assert_eq!(a.members(), b.members());
    assert_eq!(a.heads(), b.heads());
    assert_eq!(a.membership_heads(), b.membership_heads());
    assert_eq!(a.conflicts(), b.conflicts());
    assert_eq!(a.incomplete(), b.incomplete());
}

/// A permutation of `0..n` from `seed`: Fisher and Yates, with a linear congruential stream.
fn shuffled(n: usize, seed: u64) -> Vec<usize> {
    let mut order: Vec<usize> = (0..n).collect();
    let mut x = seed | 1;
    for k in (1..n).rev() {
        x = x
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let j = (x >> 33) as usize % (k + 1);
        order.swap(k, j);
    }
    order
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Law: restoring a box's records in any order is inserting them in the order they were
    /// made; nothing is said and nothing is lacking.
    #[test]
    fn restoring_in_any_order_is_inserting_in_order(which in 0usize..9, seed in any::<u64>()) {
        let records = &sets()[which];
        let mesh = mesh_of(records);
        let mut restored = fresh(mesh);
        let lines = restore(&mut restored, &kept(mesh, records, &shuffled(records.len(), seed)));
        prop_assert!(lines.is_empty(), "{lines:?}");
        alike(&restored, &in_order(records));
        prop_assert!(!restored.incomplete());
    }
}

#[test]
fn the_reverse_of_the_order_made_restores_too() {
    for records in sets() {
        let mesh = mesh_of(records);
        let mut restored = fresh(mesh);
        let order: Vec<usize> = (0..records.len()).rev().collect();
        assert_eq!(
            restore(&mut restored, &kept(mesh, records, &order)),
            [""; 0]
        );
        alike(&restored, &in_order(records));
    }
}

#[test]
fn a_value_that_did_not_keep_says_which_and_leaves_the_box_incomplete() {
    let records = &sets()[0];
    let mesh = mesh_of(records);
    let all: Vec<usize> = (0..records.len()).collect();
    let good = kept(mesh, records, &all);
    let last = records.len() - 1;
    let (last_id, last_value) = good[last].clone();

    // The last record's value damaged: named, incomplete, the rest restored.
    let mut damaged = good.clone();
    damaged[last].1[20] ^= 1;
    let mut core = fresh(mesh);
    let lines = restore(&mut core, &damaged);
    assert_eq!(lines.len(), 1);
    let hex = crate::model::hex16(&last_id);
    assert!(
        lines[0].starts_with(&alloc::format!("access restore no key={hex} reason="))
            && lines[0].ends_with(" incomplete=yes\n"),
        "{}",
        lines[0]
    );
    assert!(core.incomplete());
    assert_eq!(core.ids().count(), records.len() - 1);
    // Gossip gives the record again: it enters, and the box is complete.
    assert!(matches!(core.insert(&last_value), Ok(Inserted::New(_))));
    assert!(!core.incomplete());
    alike(&core, &in_order(records));

    // Another record's value under the last one's key: not its key's, and the last is lacking
    // until it enters.
    let mut swapped = good.clone();
    swapped[last].1 = good[0].1.clone();
    let mut core = fresh(mesh);
    let lines = restore(&mut core, &swapped);
    assert!(
        lines
            .iter()
            .any(|l| l.contains("reason=not-its-key incomplete=yes")),
        "{lines:?}"
    );
    assert!(core.incomplete());
    assert!(matches!(core.insert(&last_value), Ok(Inserted::New(_))));
    assert!(!core.incomplete());

    // A key that is no id: named by what it holds, and incomplete until the next start.
    let mut core = fresh(mesh);
    let mut odd: Vec<(&[u8], &[u8])> = good.iter().map(|(k, v)| (&k[..], v.as_slice())).collect();
    odd.push((b"access", b"no record"));
    let lines = core.restore(odd);
    assert_eq!(
        lines,
        ["access restore no key=616363657373 reason=not-its-key incomplete=yes\n"]
    );
    assert!(core.incomplete());

    // A record whose parent was not read back: it and what rests on it, each named.
    let mut core = fresh(mesh);
    let without: Vec<_> = good
        .iter()
        .enumerate()
        .filter(|(k, _)| *k != 1)
        .map(|(_, kv)| kv.clone())
        .collect();
    let lines = restore(&mut core, &without);
    assert!(!lines.is_empty());
    assert!(
        lines
            .iter()
            .all(|l| l.contains("reason=missing-parents incomplete=yes")),
        "{lines:?}"
    );
    assert!(core.incomplete());
    // Gossip gives them again, parents first: the box is whole and complete.
    for r in records {
        let _ = core.insert(r);
    }
    assert!(!core.incomplete());
    alike(&core, &in_order(records));
}

#[test]
fn a_record_not_admissible_is_refused_and_changes_nothing_else() {
    let records = &sets()[0];
    let mesh = mesh_of(records);
    let e = every_kind();
    let all: Vec<usize> = (0..records.len()).collect();
    let mut good = kept(mesh, records, &all);
    // The owner's grant of node a again, while node a is a member: never admissible.
    let again = e.mesh.owner().membership(
        Key::of("node a").public(),
        None,
        &[id_of(mesh, &records[1])],
    );
    let id = id_of(mesh, &again);
    good.push((*id.as_bytes(), again));
    let mut core = fresh(mesh);
    let lines = restore(&mut core, &good);
    assert_eq!(
        lines,
        [alloc::format!(
            "access restore no key={} reason=authority\n",
            crate::model::hex16(id.as_bytes())
        )]
    );
    assert!(!core.incomplete());
    alike(&core, &in_order(records));
}
