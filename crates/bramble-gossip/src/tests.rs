//! Laws of version 3's encodings: every message and the held blob round-trip, decoding is
//! canonical (whatever decodes encodes back to the same bytes), other versions and kinds are
//! rejected, and records cut over several messages keep their order and fit.

extern crate std;

use alloc::vec::Vec;

use bramble_access::hook::{Invite, Issuer, MeshId, RecordId, Sign};
use bramble_keys::SecretKey;
use proptest::prelude::*;

use super::held::Held;
use super::message::{Beat, Statement};
use super::message::{
    MAX_MESSAGE, MAX_RECORD, MAX_WANT, Message, is_older_hello, split_records, split_want,
};

struct Signer(SecretKey);

impl Sign for Signer {
    fn public(&self) -> [u8; 32] {
        *self.0.node_id().as_bytes()
    }
    fn sign(&self, to_be_signed: &[u8]) -> [u8; 64] {
        self.0.sign_record(to_be_signed)
    }
}

fn statement() -> impl Strategy<Value = Statement> {
    (
        any::<[u8; 32]>(),
        any::<u64>(),
        prop::collection::vec(any::<u8>(), 64),
    )
        .prop_map(|(node, incarnation, sig)| {
            let mut signature = [0u8; 64];
            signature.copy_from_slice(&sig);
            Statement {
                node,
                incarnation,
                signature,
            }
        })
}

fn record() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..200)
}

fn message() -> impl Strategy<Value = Message> {
    prop_oneof![
        (any::<Option<[u8; 32]>>(), any::<Option<[u8; 32]>>()).prop_map(|(mesh, digest)| {
            Message::Hello {
                mesh,
                digest: mesh.and(digest),
            }
        }),
        any::<[u8; 32]>().prop_map(Message::Digest),
        record().prop_map(Message::Ranges),
        prop::collection::vec(record(), 1..20).prop_map(Message::Records),
        (
            any::<[u8; 32]>(),
            prop::collection::btree_map(
                any::<[u8; 32]>(),
                (any::<u64>(), any::<u64>(), any::<u32>()),
                0..20
            )
        )
            .prop_map(|(digest, beats)| Message::Heartbeat {
                digest,
                beats: beats
                    .into_iter()
                    .map(|(node, (incarnation, counter, age))| Beat {
                        node,
                        incarnation,
                        counter,
                        age,
                    })
                    .collect(),
            }),
        record().prop_map(Message::Join),
        (1u8..=6).prop_map(Message::Refused),
        statement().prop_map(Message::Leaving),
        statement().prop_map(Message::Incarnation),
        prop::collection::btree_set(any::<[u8; 32]>(), 1..50)
            .prop_map(|ids| Message::Want(ids.into_iter().collect())),
    ]
}

proptest! {
    #[test]
    fn every_message_round_trips(m in message()) {
        let bytes = m.encode();
        prop_assert_eq!(bytes.first(), Some(&3));
        prop_assert_eq!(Message::decode(&bytes), Ok(m));
    }

    /// One valid encoding per message: whatever decodes, from any bytes, encodes back to them.
    #[test]
    fn decoding_is_canonical(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
        if let Ok(m) = Message::decode(&bytes) {
            prop_assert_eq!(m.encode(), bytes);
        }
    }

    /// A message changed by one byte, cut short or lengthened decodes to something else or not
    /// at all, and its re-encoding is the changed bytes (never a panic).
    #[test]
    fn a_changed_message_is_canonical_or_refused(
        m in message(),
        at in any::<prop::sample::Index>(),
        to in any::<u8>(),
        cut in any::<bool>(),
    ) {
        let mut bytes = m.encode();
        if cut {
            bytes.truncate(at.index(bytes.len()));
        } else {
            let i = at.index(bytes.len());
            bytes[i] = to;
        }
        if let Ok(changed) = Message::decode(&bytes) {
            prop_assert_eq!(changed.encode(), bytes);
        }
        let mut longer = m.encode();
        longer.push(to);
        if !matches!(m, Message::Ranges(_)) {
            prop_assert!(Message::decode(&longer).is_err());
        }
    }

    #[test]
    fn other_versions_and_kinds_are_rejected(
        m in message(),
        version in any::<u8>(),
        kind in prop_oneof![Just(0u8), 11u8..=255],
    ) {
        let mut bytes = m.encode();
        bytes[1] = kind;
        prop_assert!(Message::decode(&bytes).is_err());
        let mut bytes = m.encode();
        if version != 3 {
            bytes[0] = version;
            prop_assert!(Message::decode(&bytes).is_err());
        }
    }

    /// Records cut over messages: each fits, each decodes, and together they are the records
    /// given, in the order given.
    #[test]
    fn records_split_keeps_order_and_fits(
        sizes in prop::collection::vec(1usize..=MAX_RECORD, 1..30),
    ) {
        let records: Vec<Vec<u8>> = sizes
            .iter()
            .enumerate()
            .map(|(i, n)| alloc::vec![u8::try_from(i % 251).unwrap_or(0); *n])
            .collect();
        let refs: Vec<&[u8]> = records.iter().map(Vec::as_slice).collect();
        let mut back = Vec::new();
        for m in split_records(&refs) {
            let bytes = m.encode();
            prop_assert!(bytes.len() <= MAX_MESSAGE);
            let Ok(Message::Records(r)) = Message::decode(&bytes) else {
                return Err(TestCaseError::fail("not records"));
            };
            back.extend(r);
        }
        prop_assert_eq!(back, records);
    }

    #[test]
    fn a_held_blob_round_trips_and_decodes_canonically(
        secret in any::<[u8; 32]>(),
        incarnation in any::<u64>(),
        mesh in any::<Option<[u8; 32]>>(),
        bytes in prop::collection::vec(any::<u8>(), 0..120),
    ) {
        let key = SecretKey::from_bytes(&secret);
        let mesh = mesh.map(MeshId::from_bytes);
        let blob = Held::encode(&key, incarnation, mesh, None);
        let held = Held::decode(&blob).map_err(|_| TestCaseError::fail("not read"))?;
        prop_assert_eq!(held.key.to_bytes(), secret);
        prop_assert_eq!(held.incarnation, incarnation);
        prop_assert_eq!(held.mesh, mesh);
        prop_assert!(held.invite.is_none());
        if let Ok(h) = Held::decode(&bytes) {
            prop_assert_eq!(
                Held::encode(&h.key, h.incarnation, h.mesh, h.invite.as_ref()),
                bytes
            );
        }
    }
}

#[test]
fn want_is_cut_ascending_and_fits() {
    let ids: Vec<[u8; 32]> = (0..5000u32)
        .rev()
        .map(|i| {
            let mut id = [0u8; 32];
            id[..4].copy_from_slice(&i.to_be_bytes());
            id
        })
        .collect();
    let messages = split_want(&ids);
    assert_eq!(messages.len(), 5000_usize.div_ceil(MAX_WANT));
    let mut all = Vec::new();
    for m in messages {
        let bytes = m.encode();
        assert!(bytes.len() <= MAX_MESSAGE);
        let Ok(Message::Want(w)) = Message::decode(&bytes) else {
            panic!("not want");
        };
        all.extend(w);
    }
    let mut sorted = ids;
    sorted.sort_unstable();
    assert_eq!(all, sorted);
}

#[test]
fn empty_lists_a_digest_without_a_mesh_and_long_messages_are_rejected() {
    // records with count 0; want with count 0; an empty ranges; join of length 0.
    for bytes in [
        &[3, 4, 0, 0][..],
        &[3, 10, 0, 0],
        &[3, 3],
        &[3, 6, 0, 0],
        &[3, 7, 0],
        &[3, 7, 7],
    ] {
        assert!(Message::decode(bytes).is_err(), "{bytes:?}");
    }
    let mut hello = alloc::vec![3, 1, 0, 1];
    hello.extend_from_slice(&[9; 32]);
    assert!(Message::decode(&hello).is_err());
    let mut ranges = alloc::vec![3, 3];
    ranges.resize(MAX_MESSAGE, 1);
    assert!(Message::decode(&ranges).is_ok());
    ranges.push(1);
    assert!(Message::decode(&ranges).is_err());
    let mut record = alloc::vec![3, 6];
    record.extend_from_slice(&u16::try_from(MAX_RECORD + 1).unwrap_or(0).to_be_bytes());
    record.resize(MAX_RECORD + 5, 1);
    assert!(Message::decode(&record).is_err());
}

#[test]
fn a_version_2_hello_is_told_apart() {
    assert!(is_older_hello(&[2, 1, 0, 0]));
    assert!(!is_older_hello(&[3, 1, 0, 0]));
    assert!(!is_older_hello(&[2, 2]));
    assert!(!is_older_hello(&[]));
}

#[test]
fn a_held_invite_of_another_mesh_is_refused() {
    let key = SecretKey::from_bytes(&[1; 32]);
    let other = MeshId::from_bytes([2; 32]);
    let mesh = MeshId::from_bytes([3; 32]);
    let record = Issuer::node(mesh, &Signer(key.clone()))
        .invite([0x70; 16], &[RecordId::from_bytes([3; 32])]);
    let invite = Invite::new(mesh, record)
        .map_err(|e| std::format!("{e:?}"))
        .unwrap_or_else(|e| panic!("{e}"));
    let blob = Held::encode(&key, 1, Some(mesh), Some(&invite));
    let held = Held::decode(&blob).unwrap_or_else(|_| panic!("not read"));
    assert_eq!(held.invite.as_ref(), Some(&invite));
    let blob = Held::encode(&key, 1, Some(other), Some(&invite));
    assert!(Held::decode(&blob).is_err());
    let blob = Held::encode(&key, 1, None, Some(&invite));
    assert!(Held::decode(&blob).is_err());
}

/// A mesh of `owner`'s with `node` admitted: its core (signing with `node`) and the admission.
fn admitted(owner: &SecretKey, node: &SecretKey) -> (bramble_access::hook::Core, super::Command) {
    use bramble_access::hook::{Addresses, Admission, Core, seed};
    let owner = Signer(owner.clone());
    let (mesh, seed_bytes) = seed(&owner, [7; 32]);
    let seed_id = bramble_access::hook::record_id(mesh, &seed_bytes).unwrap();
    let grant =
        Issuer::owner(mesh, &owner).membership(*node.node_id().as_bytes(), None, &[seed_id]);
    let core = Core::new(
        mesh,
        alloc::boxed::Box::new(Signer(node.clone())),
        Addresses::default(),
        0,
    );
    let admission = Admission::new(alloc::vec![seed_bytes, grant]).unwrap();
    (core, super::Command::Enter { admission })
}

/// A machine handed the core of another mesh takes nothing from it (`Core::mesh`): a member stays
/// one, says nothing of a removal, and refuses the other mesh's admission; a node in no mesh
/// handed a core of another mesh than its admission's is refused `no core`.
#[test]
fn a_core_of_another_mesh_is_not_the_nodes() {
    use super::{Event, Input, Node, Output, Refused, Reply};
    use crate::{Config, Stamp, Time};
    let key = SecretKey::from_bytes(&[1; 32]);
    let (mut ours, enter_ours) = admitted(&SecretKey::from_bytes(&[2; 32]), &key);
    let (mut theirs, enter_theirs) = admitted(&SecretKey::from_bytes(&[3; 32]), &key);
    let reply = |outs: &[Output]| {
        outs.iter().find_map(|o| match o {
            Output::Reply(r) => Some(r.clone()),
            _ => None,
        })
    };
    let removed = |outs: &[Output]| {
        outs.iter()
            .any(|o| matches!(o, Output::Event(Event::Removed(_))))
    };

    // No mesh yet: an admission handed the core of another mesh is refused, and nothing is taken.
    let (mut node, _) =
        Node::boot(Config::default(), None, [1; 32], Time::from_millis(0), None).unwrap();
    let outs = node.handle(
        Time::from_millis(1),
        Stamp::from_unix_millis(0),
        Some(&mut theirs),
        Input::Command(enter_ours.clone()),
    );
    assert_eq!(reply(&outs), Some(Reply::Refused(Refused::NoCore)));
    assert_eq!(node.mesh(), None);

    let outs = node.handle(
        Time::from_millis(2),
        Stamp::from_unix_millis(0),
        Some(&mut ours),
        Input::Command(enter_ours),
    );
    assert_eq!(reply(&outs), Some(Reply::Entered(ours.mesh())));
    assert!(node.is_member());

    // A member handed the other mesh's core: nothing changes, and its admission is refused.
    let outs = node.handle(
        Time::from_millis(3),
        Stamp::from_unix_millis(0),
        Some(&mut theirs),
        Input::Tick,
    );
    assert!(!removed(&outs) && node.is_member());
    let outs = node.handle(
        Time::from_millis(4),
        Stamp::from_unix_millis(0),
        Some(&mut theirs),
        Input::Command(enter_theirs),
    );
    assert_eq!(reply(&outs), Some(Reply::Refused(Refused::OtherMesh)));
    assert!(!removed(&outs) && node.is_member());
    assert_eq!(node.mesh(), Some(ours.mesh()));
    let outs = node.handle(
        Time::from_millis(5),
        Stamp::from_unix_millis(0),
        Some(&mut ours),
        Input::Tick,
    );
    assert!(!removed(&outs) && node.is_member());
}

/// A node whose key was taken back enters again in vain, and is told why in the core's words:
/// its admission is held already, and the core's last line says `ended-key` (`Core::entered`).
#[test]
fn an_ended_key_enters_in_vain_and_is_told_why() {
    use super::{Input, Node, Output, Refused, Reply};
    use crate::{Config, Stamp, Time};
    let owner = SecretKey::from_bytes(&[2; 32]);
    let key = SecretKey::from_bytes(&[1; 32]);
    let (mut core, enter) = admitted(&owner, &key);
    let reply = |outs: &[Output]| {
        outs.iter().find_map(|o| match o {
            Output::Reply(r) => Some(r.clone()),
            _ => None,
        })
    };
    let (mut node, _) =
        Node::boot(Config::default(), None, [1; 32], Time::from_millis(0), None).unwrap();
    let outs = node.handle(
        Time::from_millis(1),
        Stamp::from_unix_millis(0),
        Some(&mut core),
        Input::Command(enter.clone()),
    );
    assert_eq!(reply(&outs), Some(Reply::Entered(core.mesh())));

    let ends = core.membership(key.node_id().as_bytes());
    let back = Issuer::owner(core.mesh(), &Signer(owner.clone()))
        .taking_back(&ends, &core.membership_heads());
    core.insert(&back).unwrap();
    assert!(!core.is_member(key.node_id().as_bytes()));

    let outs = node.handle(
        Time::from_millis(2),
        Stamp::from_unix_millis(0),
        Some(&mut core),
        Input::Command(enter),
    );
    let Some(Reply::Refused(Refused::NotAdmitted(lines))) = reply(&outs) else {
        panic!("{outs:?}");
    };
    assert!(
        lines.last().is_some_and(
            |l| l.starts_with("access enter no key=") && l.ends_with("reason=ended-key\n")
        ),
        "{lines:?}"
    );
}
