//! The records' bytes (`spec/records.md`, sections 1 to 4): each kind made and read back, one
//! encoding per value, every change to a record refused, and the threshold signature of RFC 9591
//! read by the same verifier.

extern crate std;

use alloc::vec::Vec;

use proptest::prelude::*;
use sha2::{Digest as _, Sha256};

use super::fixture::{Key, Mesh, OWNER_NONCE, every_kind, unhex, unhex_vec};
use crate::cbor::Dec;
use crate::hook::Sign;
use crate::model::{MeshId, RecordId};
use crate::record::{Claims, RecordKind, Unsealed, open, to_be_signed, verify};
use crate::set::Refused;
use crate::view::{owner_id, scope_id, standing_id};

/// The payload of a record's bytes.
pub(super) fn payload(record: &[u8]) -> Vec<u8> {
    let mut d = Dec::new(record);
    d.array().unwrap();
    d.bytes().unwrap();
    d.map().unwrap();
    d.end();
    d.bytes().unwrap().to_vec()
}

#[test]
fn the_owner_key_is_bramble_owners() {
    // bramble-owner's tests/vectors/derived.txt: the owner key of its fixed secret.
    let m = Mesh::fixed();
    assert_eq!(
        m.owner_key.public(),
        unhex::<32>("0beef5a9e679e6a3e134fe27837bff32c7cb5f5d44ea09bcb0e542bad6a4c0cc")
    );
    let seed = open(&m.seed.bytes, None).unwrap();
    assert_eq!(seed.kind, RecordKind::Seed);
    assert_eq!(
        seed.claims.cti.as_deref(),
        Some(&unhex::<32>(OWNER_NONCE)[..])
    );
    assert_eq!(MeshId(seed.id.0), m.seed.mesh);
    assert_eq!(m.seed.owner, owner_id(m.seed.mesh));
    assert_eq!(m.seed.system, scope_id(m.seed.mesh, "system"));
    assert_eq!(m.seed.standing[6], standing_id(m.seed.mesh, 7));
}

#[test]
fn every_kind_reads_back_as_it_was_written() {
    let e = every_kind();
    let mesh = e.mesh.id();
    for (what, bytes) in e.records.iter().chain(&e.outside) {
        let r = open(bytes, Some(mesh)).unwrap_or_else(|u| panic!("{what}: {u:?}"));
        // The claims encode to the payload they were read from: one encoding per value.
        let again = r.claims.encode();
        assert_eq!(again, payload(bytes), "{what}");
        let seed = r.kind == RecordKind::Seed;
        let tbs = to_be_signed(&r.kid, (!seed).then_some(mesh), &again);
        assert_eq!(RecordId(Sha256::digest(&tbs).into()), r.id, "{what}");
    }
}

#[test]
fn the_kinds_outside_the_set_never_enter_it() {
    let mut e = every_kind();
    let mesh = e.mesh.id();
    for (what, bytes) in e.outside.clone() {
        assert!(open(&bytes, Some(mesh)).is_ok(), "{what}");
        assert_eq!(e.mesh.refuse(&bytes), Refused::NotForTheSet, "{what}");
    }
}

#[test]
fn a_record_of_another_mesh_does_not_open() {
    let e = every_kind();
    let (_, statement) = &e.records[3];
    assert_eq!(
        open(statement, Some(MeshId([0x6d; 32]))).map(|r| r.id),
        Err(Unsealed::Signature)
    );
    assert_eq!(open(statement, None).map(|r| r.id), Err(Unsealed::NoMesh));
}

#[test]
fn every_change_to_a_record_is_refused() {
    let e = every_kind();
    let mesh = e.mesh.id();
    for (what, bytes) in e.records.iter().chain(&e.outside) {
        for i in 0..bytes.len() {
            let mut changed = bytes.clone();
            changed[i] ^= 0x01;
            assert!(open(&changed, Some(mesh)).is_err(), "{what}: byte {i}");
        }
        for n in 0..bytes.len() {
            assert!(open(&bytes[..n], Some(mesh)).is_err(), "{what}: cut at {n}");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert_eq!(
            open(&longer, Some(mesh)).map(|r| r.id),
            Err(Unsealed::Encoding(crate::cbor::Bad::Trailing)),
            "{what}"
        );
    }
}

/// A change to a payload: a byte replaced, removed or put in.
#[derive(Clone, Debug)]
enum Change {
    Replace(usize, u8),
    Remove(usize),
    Insert(usize, u8),
}

fn change() -> impl Strategy<Value = Change> {
    prop_oneof![
        (any::<usize>(), any::<u8>()).prop_map(|(i, b)| Change::Replace(i, b)),
        any::<usize>().prop_map(Change::Remove),
        (any::<usize>(), any::<u8>()).prop_map(|(i, b)| Change::Insert(i, b)),
    ]
}

fn apply(bytes: &mut Vec<u8>, change: &Change) {
    let n = bytes.len();
    match *change {
        Change::Replace(i, b) => bytes[i % n] = b,
        Change::Remove(i) => {
            bytes.remove(i % n);
        }
        Change::Insert(i, b) => bytes.insert(i % (n + 1), b),
    }
}

/// The payloads of every kind, made once.
fn payloads() -> &'static [Vec<u8>] {
    static ALL: std::sync::OnceLock<Vec<Vec<u8>>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let e = every_kind();
        e.records
            .iter()
            .chain(&e.outside)
            .map(|(_, b)| payload(b))
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2_048, ..ProptestConfig::default() })]

    /// Section 1: one valid encoding per value. Whatever a changed payload decodes to, it
    /// encodes back to exactly those bytes.
    #[test]
    fn a_payload_has_one_encoding(which in any::<usize>(), changes in prop::collection::vec(change(), 1..4)) {
        let all = payloads();
        let mut bytes = all[which % all.len()].clone();
        for c in &changes {
            apply(&mut bytes, c);
        }
        if let Ok(claims) = Claims::decode(&bytes) {
            prop_assert_eq!(claims.encode(), bytes);
        }
    }
}

/// RFC 9591, Appendix E.1: FROST(Ed25519, SHA-512)'s group public key, the message it signs and
/// the group's signature, from the RFC's text.
pub(super) const FROST_KEY: &str =
    "15d21ccd7ee42959562fc8aa63224c8851fb3ec85a3faf66040d380fb9738673";
pub(super) const FROST_MESSAGE: &str = "74657374";
pub(super) const FROST_SIGNATURE: &str = "36282629c383bb820a88b71cae937d41f2f2adfcc3d02e55507e2fb9e2dd3cbebd9d2b0844e49ae0f3fa935161e1419aab7b47d21a37ebeae1f17d4987b3160b";

#[test]
fn the_core_verifies_a_frost_signature() {
    let key: [u8; 32] = unhex(FROST_KEY);
    let signature: [u8; 64] = unhex(FROST_SIGNATURE);
    let message = unhex_vec(FROST_MESSAGE);
    // A threshold key's signature is an Ed25519 signature: the strict verifier takes it.
    assert!(verify(&key, &message, &signature));
    let mut other = signature;
    other[0] ^= 1;
    assert!(!verify(&key, &message, &other));
}

#[test]
fn a_key_that_is_not_a_point_or_is_weak_signs_nothing() {
    let m = Mesh::fixed();
    let k = Key::of("anything");
    let tbs = b"x";
    let good = k.sign(tbs);
    assert!(verify(&k.public(), tbs, &good));
    // The identity point, of small order, and a y that is not canonical.
    let mut identity = [0u8; 32];
    identity[0] = 1;
    assert!(!verify(&identity, tbs, &good));
    let non_canonical = [0xff; 32];
    assert!(!verify(&non_canonical, tbs, &good));
    drop(m);
}
