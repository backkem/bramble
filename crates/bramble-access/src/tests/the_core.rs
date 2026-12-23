//! The core as a type (`spec/hook.md`, section 1): records in through its face, what it gives a
//! peer, its digest, and what an incomplete box answers.

use alloc::boxed::Box;
use alloc::vec::Vec;

use super::fixture::{Key, Mesh, every_kind};
use super::{NOW, ask, named};
use crate::hook::{
    Addresses, Code, Core, Fact, Inserted, Issuer, JoinCode, Joined, MeshId, Point, Reason,
    RecordId, Said, Sign as _, Via,
};
use crate::model::{Caller, Context, SystemKind};

fn core_of(m: &Mesh) -> Core {
    Core::new(
        m.id(),
        Box::new(Key::of("this box")),
        Addresses::default(),
        NOW - 3_600_000,
    )
}

#[test]
fn records_go_in_and_come_out_as_received() {
    let e = every_kind();
    let mut core = core_of(&e.mesh);
    // Before its seed the box knows no authority: nobody reads.
    let lan = [Fact::Via(Via::Lan)];
    let read = ask(
        Point::Store,
        "read",
        named(Some("default"), "bucket", "board", None),
        &lan,
    );
    assert!(!core.ask(NOW, &read).allowed());
    for (what, bytes) in &e.records {
        assert!(matches!(core.insert(bytes), Ok(Inserted::New(_))), "{what}");
    }
    assert!(matches!(
        core.insert(&e.records[1].1),
        Ok(Inserted::Held(_))
    ));
    assert_eq!(core.digest().as_bytes(), &e.mesh.set.digest());
    assert_eq!(
        core.ids().collect::<Vec<_>>(),
        e.mesh.set.ids().collect::<Vec<_>>()
    );
    // Each record's id, from its bytes alone, is one the set holds; bytes that are no record
    // have none.
    let ids: Vec<RecordId> = core.ids().collect();
    for (what, bytes) in &e.records {
        let id = crate::hook::record_id(e.mesh.id(), bytes);
        assert!(id.is_some_and(|id| ids.contains(&id)), "{what}");
    }
    assert_eq!(crate::hook::record_id(e.mesh.id(), b"no record"), None);
    // The roster: the two member nodes, by their keys, ascending.
    let mut nodes = [Key::of("node a").public(), Key::of("node b").public()];
    nodes.sort();
    assert_eq!(core.members(), nodes);
    // G5: anyone reads default's buckets from the LAN.
    assert!(core.ask(NOW, &read).allowed());

    // A peer that is no member (one joining) gets the membership closure, parents first; a
    // member what it lacks. Which it is, the core says from the key the peer proved.
    let closure: Vec<&[u8]> = core.records_for(&Key::of("a stranger").public(), &[]);
    assert_eq!(closure.len(), 3);
    assert_eq!(closure[0], &e.records[0].1[..]);
    let known: Vec<RecordId> = core.ids().take(5).collect();
    let rest = core.records_for(&Key::of("node a").public(), &known);
    assert_eq!(rest.len(), e.records.len() - 5);
    let mut again = core_of(&e.mesh);
    for bytes in core.records_for(&Key::of("node a").public(), &[]) {
        again.insert(bytes).unwrap();
    }
    assert_eq!(again.digest(), core.digest());
}

#[test]
fn a_record_without_its_parents_says_which() {
    let e = every_kind();
    let mut core = core_of(&e.mesh);
    core.insert(&e.records[0].1).unwrap();
    let no = core.insert(&e.records[2].1).unwrap_err();
    assert_eq!(no.reason(), Reason::MissingParents);
    assert_eq!(no.missing().len(), 1);
    assert!(no.line().starts_with("access record no hash="));
    assert!(
        no.line().ends_with(" reason=missing-parents\n"),
        "{}",
        no.line()
    );
}

#[test]
fn an_incomplete_box_answers_only_the_owner() {
    let mut e = every_kind();
    let mut core = core_of(&e.mesh);
    for (_, bytes) in &e.records {
        core.insert(bytes).unwrap();
    }
    // Another profile's record: well formed, of a profile this box does not know.
    let mut other = e.records[3].1.clone();
    // The protected header's alg, -19 (0x32), made -8 (0x27): the header is read before the
    // signature, and names a profile this box does not know.
    assert_eq!(other[5], 0x32);
    other[5] = 0x27;
    // Before the mesh states that it uses another profile, such bytes are refused and change
    // nothing: a member cannot make its peers incomplete with them.
    assert_eq!(core.insert(&other).unwrap_err().reason(), Reason::Profile);
    assert!(!core.incomplete());
    // The owner states that the mesh uses profile `v2`, in a record this box can check.
    let heads = e.mesh.heads();
    let stated = e
        .mesh
        .owner()
        .statement(SystemKind::Profile, None, "v2", false, &heads);
    let stated_id = e.mesh.add(stated.clone());
    assert!(matches!(core.insert(&stated), Ok(Inserted::New(_))));
    assert!(!core.incomplete(), "a statement alone lacks nothing");
    assert_eq!(core.insert(&other).unwrap_err().reason(), Reason::Profile);
    assert!(core.incomplete());
    let lan = [Fact::Via(Via::Lan)];
    let read = ask(
        Point::Store,
        "read",
        named(Some("default"), "bucket", "board", None),
        &lan,
    );
    let no = core.ask(NOW, &read);
    let refusal = no.refusal().unwrap();
    assert_eq!(refusal.code(), Code::Incomplete);
    assert_eq!(refusal.retry_after(), Some(30));
    let owner = Context::of(Caller::Principal(crate::model::PrincipalRef {
        mesh: e.mesh.id(),
        id: e.mesh.seed.owner,
    }));
    let put = ask(
        Point::Store,
        "write",
        named(Some("default"), "bucket", "board", None),
        &[],
    );
    assert!(
        core.ask_as(&owner, NOW, &put).allowed(),
        "root authority stands"
    );
    // A restart forgets what the box lacked: a core that knows the profile would take it, and
    // one that does not is incomplete again only when it is given such a record again.
    let mut restarted = core_of(&e.mesh);
    for bytes in core.records_for(&Key::of("node b").public(), &[]) {
        restarted.insert(bytes).unwrap();
    }
    assert!(!restarted.incomplete());
    assert!(restarted.ask(NOW, &read).allowed());
    // The owner takes the statement back: the mesh no longer says it uses `v2`, and the box
    // that lacked a record of it is complete.
    let heads = e.mesh.heads();
    let back = e.mesh.owner().taking_back(&[stated_id], &heads);
    core.insert(&back).unwrap();
    assert!(!core.incomplete());
    assert!(core.ask(NOW, &read).allowed());
}

/// Runs a reconciliation between two cores to its end, `b` starting, each peer seen by the other
/// as `as_b` and `as_a`: what each gives the other is inserted at once. The messages sent.
fn reconcile(a: &mut Core, as_a: &[u8; 32], b: &mut Core, as_b: &[u8; 32]) -> usize {
    let mut message = Some(b.reconcile_start(as_a));
    let mut messages = 0;
    let mut turn_a = true;
    while let Some(m) = message.take() {
        messages += 1;
        assert!(messages < 32, "no end");
        let (me, other, peer, other_peer) = if turn_a {
            (&mut *a, &mut *b, as_b, as_a)
        } else {
            (&mut *b, &mut *a, as_a, as_b)
        };
        let got = me.reconcile(peer, &m).unwrap();
        let given: Vec<Vec<u8>> = got.give.iter().map(|r| r.to_vec()).collect();
        let reply = got.reply.clone();
        let wanted: Vec<Vec<u8>> = {
            let ids = got.want.clone();
            other
                .wanted(other_peer, &ids)
                .iter()
                .map(|r| r.to_vec())
                .collect()
        };
        for r in &given {
            other.insert(r).unwrap();
        }
        for r in &wanted {
            me.insert(r).unwrap();
        }
        message = reply;
        turn_a = !turn_a;
    }
    messages
}

#[test]
fn two_cores_reconcile_to_one_set() {
    let e = every_kind();
    let node_a = Key::of("node a").public();
    let node_b = Key::of("node b").public();
    // One holds every record, the other the first four: one exchange brings them in step.
    let mut full = core_of(&e.mesh);
    let mut part = core_of(&e.mesh);
    for (k, (_, bytes)) in e.records.iter().enumerate() {
        full.insert(bytes).unwrap();
        if k < 4 {
            part.insert(bytes).unwrap();
        }
    }
    assert_ne!(full.digest(), part.digest());
    reconcile(&mut full, &node_a, &mut part, &node_b);
    assert_eq!(full.digest(), part.digest());
    // In step, there is nothing to say: the first answer is none.
    let start = part.reconcile_start(&node_a);
    assert_eq!(full.reconcile(&node_b, &start).unwrap().reply, None);
    // A peer that is no member is given the membership closure and nothing more, whatever it
    // lists; what it lists that the core holds is not asked for.
    let stranger = Key::of("a stranger").public();
    let mut joining = core_of(&e.mesh);
    reconcile(&mut full, &node_a, &mut joining, &stranger);
    let closure = full.records_for(&stranger, &[]);
    assert_eq!(joining.ids().count(), closure.len());
    // Bytes that are no message are refused in words.
    let no = full.reconcile(&node_b, b"\x01\x05").unwrap_err();
    assert!(
        alloc::string::ToString::to_string(&no)
            .starts_with("a reconciliation message that is not one")
    );
}

/// A core holding every kind of record, its own node admitted by the owner on the membership
/// closure's heads (the whole set's heads hold records outside the closure).
fn member_core() -> (super::fixture::EveryKind, Core) {
    let e = every_kind();
    let mut core = core_of(&e.mesh);
    for (_, bytes) in &e.records {
        core.insert(bytes).unwrap();
    }
    let this = Key::of("this box").public();
    assert!(!core.is_member(&this));
    let on_all = e.mesh.owner().membership(this, None, &core.heads());
    assert_eq!(core.insert(&on_all).unwrap_err().reason(), Reason::Closure);
    let admitted = e
        .mesh
        .owner()
        .membership(this, None, &core.membership_heads());
    assert!(matches!(core.insert(&admitted), Ok(Inserted::New(_))));
    assert!(core.is_member(&this));
    (e, core)
}

#[test]
fn a_member_admits_by_an_invite_once() {
    let (e, mut core) = member_core();
    let mesh = e.mesh.id();
    let this = Key::of("this box");
    let (x, y) = (Key::of("box x").public(), Key::of("box y").public());
    let invite = Issuer::node(mesh, &this).invite([0x51; 16], &core.heads());
    let Ok(Joined::Admitted { id, record }) = core.join(&x, &invite) else {
        panic!("not admitted");
    };
    assert!(core.is_member(&x));
    assert_eq!(core.membership(&x), [id]);
    assert!(core.membership_heads().contains(&id));
    assert_eq!(crate::hook::record_id(mesh, &record), Some(id));
    // Asked again, the key is a member's: nothing is made.
    let digest = core.digest();
    assert_eq!(core.join(&x, &invite), Ok(Joined::Member));
    assert_eq!(core.digest(), digest);
    // The token admitted x: y is refused, `1` on the wire, and its line names y.
    let spent = core.join(&y, &invite).unwrap_err();
    assert_eq!(spent.reason(), Reason::SpentToken);
    assert_eq!(JoinCode::of(spent.reason()).byte(), 1);
    assert_eq!(
        spent.line(),
        alloc::format!(
            "access join no key={} reason=spent-token\n",
            crate::model::hex16(&y)
        )
    );
    // An invite of no member, bytes that are no invite, an invite of another mesh: `2`.
    let stranger = Issuer::node(mesh, &Key::of("a stranger")).invite([0x52; 16], &core.heads());
    let other = Issuer::node(MeshId::from_bytes([9; 32]), &this).invite([0x53; 16], &core.heads());
    for (what, bad) in [
        ("no member's", &stranger[..]),
        ("no invite", b"no invite"),
        ("another mesh's", &other),
    ] {
        let no = core.join(&y, bad).unwrap_err();
        assert_eq!(
            (no.reason(), JoinCode::of(no.reason()).byte()),
            (Reason::Authority, 2),
            "{what}"
        );
    }
    // A key taken back is never admitted again: `5`.
    let taken = e
        .mesh
        .owner()
        .taking_back(&core.membership(&x), &core.membership_heads());
    assert!(matches!(core.insert(&taken), Ok(Inserted::New(_))));
    assert!(!core.is_member(&x));
    let again = Issuer::node(mesh, &this).invite([0x54; 16], &core.heads());
    let ended = core.join(&x, &again).unwrap_err();
    assert_eq!(
        (ended.reason(), JoinCode::of(ended.reason()).byte()),
        (Reason::EndedKey, 5)
    );
    // An invite too large for the grant to carry: `6`.
    let large = alloc::vec![0; 16_384];
    let no = core.join(&y, &large).unwrap_err();
    assert_eq!(
        (no.reason(), JoinCode::of(no.reason()).byte()),
        (Reason::TooLarge, 6)
    );
    // A box whose node is no member admits nobody: `4`.
    let mut outsider = core_of(&e.mesh);
    for (_, bytes) in &e.records {
        outsider.insert(bytes).unwrap();
    }
    let no = outsider.join(&y, &again).unwrap_err();
    assert_eq!(
        (no.reason(), JoinCode::of(no.reason()).byte()),
        (Reason::NotAMember, 4)
    );
}

#[test]
fn the_owner_removes_a_box_by_what_binds_its_key() {
    let (e, mut core) = member_core();
    let node_b = Key::of("node b").public();
    assert!(core.is_member(&node_b));
    let binding = core.membership(&node_b);
    assert_eq!(binding.len(), 1);
    let removal = e
        .mesh
        .owner()
        .taking_back(&binding, &core.membership_heads());
    assert!(matches!(core.insert(&removal), Ok(Inserted::New(_))));
    assert!(!core.is_member(&node_b));
    assert!(!core.members().contains(&node_b));
    // A key nothing binds: nothing.
    assert_eq!(core.membership(&Key::of("nobody").public()), []);
}

#[test]
fn a_join_code_is_one_byte_of_six() {
    for byte in 0..=255u8 {
        match JoinCode::from_byte(byte) {
            Some(code) => {
                assert!((1..=6).contains(&byte));
                assert_eq!(code.byte(), byte);
            }
            None => assert!(byte == 0 || byte > 6),
        }
    }
    let words: Vec<&str> = (1..=6)
        .map(|b| JoinCode::from_byte(b).unwrap().word())
        .collect();
    assert_eq!(
        words,
        [
            "spent-token",
            "authority",
            "other-mesh",
            "not-a-member",
            "ended-key",
            "other"
        ]
    );
    for reason in [Reason::Signature, Reason::Closure, Reason::Parents] {
        assert_eq!(JoinCode::of(reason).byte(), 6);
    }
}

#[test]
fn what_a_node_says_of_its_incarnation_is_checked_over_this_mesh() {
    let e = every_kind();
    let core = core_of(&e.mesh);
    let key = bramble_keys::SecretKey::from_bytes(&[0x21; 32]);
    let node = *key.node_id().as_bytes();
    let over = |mesh: &MeshId, incarnation: u64| {
        let mut signed = mesh.as_bytes().to_vec();
        signed.extend_from_slice(&node);
        signed.extend_from_slice(&incarnation.to_be_bytes());
        signed
    };
    let mesh = e.mesh.id();
    let runs = key.sign_incarnation(&over(&mesh, 7));
    let leaves = key.sign_leaving(&over(&mesh, 7));
    assert!(core.said(Said::Runs, &node, 7, &runs));
    assert!(core.said(Said::Leaves, &node, 7, &leaves));
    // Each kind under its own domain, of its incarnation, by its node, over this mesh.
    assert!(!core.said(Said::Leaves, &node, 7, &runs));
    assert!(!core.said(Said::Runs, &node, 7, &leaves));
    assert!(!core.said(Said::Runs, &node, 8, &runs));
    let other = *bramble_keys::SecretKey::from_bytes(&[0x22; 32])
        .node_id()
        .as_bytes();
    assert!(!core.said(Said::Runs, &other, 7, &runs));
    let elsewhere = key.sign_incarnation(&over(&MeshId::from_bytes([9; 32]), 7));
    assert!(!core.said(Said::Runs, &node, 7, &elsewhere));
    // A key that is no point on the curve says nothing.
    assert!(!core.said(Said::Runs, &[0xff; 32], 7, &runs));
}

/// The records of [`who_ended`]'s mesh, in the order they were made: x admitted by this box and
/// taken back by the owner; y admitted by the owner and gone for good under its own key; z
/// admitted by this box and taken back by the owner and by this box at once, neither seeing the
/// other.
fn three_endings() -> (super::fixture::Mesh, Vec<Vec<u8>>, [[u8; 32]; 3]) {
    let m = super::fixture::Mesh::fixed();
    let mesh = m.id();
    let this = Key::of("this box");
    let (x, y, z) = (Key::of("box x"), Key::of("box y"), Key::of("box z"));
    let mut records = m.made.clone();
    let mut core = Core::new(mesh, Box::new(Key::of("this box")), Addresses::default(), 0);
    fn add(core: &mut Core, records: &mut Vec<Vec<u8>>, bytes: Vec<u8>) {
        assert!(matches!(core.insert(&bytes), Ok(Inserted::New(_))));
        records.push(bytes);
    }
    for r in &records {
        core.insert(r).unwrap();
    }
    let owner = m.owner();
    let by_this = Issuer::node(mesh, &this);
    let r = owner.membership(this.public(), None, &core.membership_heads());
    add(&mut core, &mut records, r);
    let r = owner.membership(y.public(), None, &core.membership_heads());
    add(&mut core, &mut records, r);
    for (k, t) in [(&x, 0x61), (&z, 0x62)] {
        let invite = by_this.invite([t; 16], &core.heads());
        let Ok(Joined::Admitted { record, .. }) = core.join(&k.public(), &invite) else {
            panic!("not admitted");
        };
        records.push(record);
    }
    let r = owner.taking_back(&core.membership(&x.public()), &core.membership_heads());
    add(&mut core, &mut records, r);
    let by_y = Issuer::node(mesh, &y);
    let r = by_y.taking_back(&core.membership(&y.public()), &core.membership_heads());
    add(&mut core, &mut records, r);
    let (ends, on) = (core.membership(&z.public()), core.membership_heads());
    let r = owner.taking_back(&ends, &on);
    add(&mut core, &mut records, r);
    let r = by_this.taking_back(&ends, &on);
    add(&mut core, &mut records, r);
    (m, records, [x.public(), y.public(), z.public()])
}

/// The core says who ended a key (`Core::ended`): the taking back and its issuer, the owner, a
/// node that admitted the box, or the box itself under its own key; both of two concurrent ones;
/// nothing for a key not ended. And the mesh it was made for (`Core::mesh`).
#[test]
fn who_ended() {
    let (m, records, [x, y, z]) = three_endings();
    let mut core = Core::new(
        m.id(),
        Box::new(Key::of("this box")),
        Addresses::default(),
        0,
    );
    for r in &records {
        core.insert(r).unwrap();
    }
    assert_eq!(core.mesh(), m.id());
    let id = |bytes: &[u8]| crate::hook::record_id(m.id(), bytes).unwrap();
    let n = records.len();
    let one = |by| {
        alloc::vec![crate::hook::EndedBy {
            record: id(&records[n - 4]),
            by
        }]
    };
    assert_eq!(core.ended(&x), one(crate::hook::Taker::Owner));
    assert_eq!(
        core.ended(&y),
        alloc::vec![crate::hook::EndedBy {
            record: id(&records[n - 3]),
            by: crate::hook::Taker::Node(y)
        }]
    );
    let mut both = alloc::vec![
        crate::hook::EndedBy {
            record: id(&records[n - 2]),
            by: crate::hook::Taker::Owner
        },
        crate::hook::EndedBy {
            record: id(&records[n - 1]),
            by: crate::hook::Taker::Node(Key::of("this box").public())
        },
    ];
    both.sort();
    assert_eq!(core.ended(&z), both);
    assert!(core.ended(&Key::of("this box").public()).is_empty());
    assert!(core.ended(&Key::of("never bound").public()).is_empty());
    // Why a key is no member, in the core's words.
    let word = |k: &[u8; 32]| core.entered(k).map_err(|no| no.reason().word());
    assert_eq!(word(&Key::of("this box").public()), Ok(()));
    assert_eq!(word(&x), Err("ended-key"));
    assert_eq!(word(&z), Err("ended-key"));
    assert_eq!(word(&Key::of("never bound").public()), Err("not-a-member"));
    assert!(
        core.entered(&x)
            .is_err_and(|no| no.line().starts_with("access enter no key=")
                && no.line().ends_with("reason=ended-key\n"))
    );
}

proptest::proptest! {
    /// Law: who ended a key is a function of the set: the same answer in every order the records
    /// arrive in.
    #[test]
    fn who_ended_is_the_same_in_every_order(seed in proptest::prelude::any::<u64>()) {
        let (m, records, keys) = three_endings();
        // Fisher and Yates over a xorshift stream: the test's own, never the core's.
        let mut order: Vec<usize> = (0..records.len()).collect();
        let mut s = seed | 1;
        for i in (1..order.len()).rev() {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            order.swap(i, usize::try_from(s % (i as u64 + 1)).unwrap());
        }
        let mut whole = Core::new(m.id(), Box::new(Key::of("this box")), Addresses::default(), 0);
        for r in &records {
            whole.insert(r).unwrap();
        }
        let kept: Vec<([u8; 32], &[u8])> = order
            .iter()
            .map(|i| {
                let r = &records[*i];
                (*crate::hook::record_id(m.id(), r).unwrap().as_bytes(), r.as_slice())
            })
            .collect();
        let mut core = Core::new(m.id(), Box::new(Key::of("this box")), Addresses::default(), 0);
        let lines = core.restore(kept.iter().map(|(k, v)| (&k[..], *v)));
        proptest::prop_assert!(lines.is_empty(), "{lines:?}");
        for k in keys {
            proptest::prop_assert_eq!(core.ended(&k), whole.ended(&k));
        }
    }
}

/// The crossing's core (decision 0081, section 4): a box that read the owner key and the nonce
/// from its old membership awaits that seed. It counts nobody until it holds it, refuses another
/// owner's seed, and with the owner's seed and membership grants, in any order of arrival, counts
/// the same members as a core that was given them in order.
#[test]
fn a_box_awaits_its_owners_seed() {
    use crate::hook::{seed, seed_mesh};
    let owner = Key::of("the owner");
    let nonce = [0x5a; 32];
    let this = Key::of("this box");
    let awaiting = || {
        Core::awaiting(
            owner.public(),
            nonce,
            Box::new(Key::of("this box")),
            Addresses::default(),
            0,
        )
    };
    let (mesh, seed_bytes) = seed(&owner, nonce);
    let mut core = awaiting();
    assert_eq!(core.mesh(), mesh);
    assert_eq!(seed_mesh(owner.public(), nonce), mesh);

    // Never hearing: nobody is a member, and the box says why it is none.
    assert!(core.members().is_empty());
    assert_eq!(
        core.entered(&this.public())
            .map_err(|no| no.reason().word()),
        Err("not-a-member")
    );

    // Another owner's seed is of another mesh.
    let (_, other) = seed(&Key::of("another owner"), nonce);
    assert!(core.insert(&other).is_err());

    // The owner's crossing: the seed and one grant per old member, the seed alone as parent.
    let seed_id = crate::hook::record_id(mesh, &seed_bytes).unwrap();
    let boxes = [
        this.public(),
        Key::of("box b").public(),
        Key::of("box c").public(),
    ];
    let issuer = Issuer::owner(mesh, &owner);
    let mut records = alloc::vec![seed_bytes];
    records.extend(
        boxes
            .iter()
            .map(|b| issuer.membership(*b, None, &[seed_id])),
    );
    for r in &records {
        core.insert(r).unwrap();
    }
    let mut want: Vec<[u8; 32]> = boxes.to_vec();
    want.sort();
    assert_eq!(core.members(), want);
    assert_eq!(core.entered(&this.public()).map_err(|_| ()), Ok(()));

    // In every order of arrival, the same.
    for rotate in 0..records.len() {
        let mut order = records.clone();
        order.rotate_left(rotate);
        order.reverse();
        let mut late = awaiting();
        let keys: Vec<(Vec<u8>, Vec<u8>)> = order
            .iter()
            .map(|r| {
                (
                    crate::hook::record_id(mesh, r).unwrap().as_bytes().to_vec(),
                    r.clone(),
                )
            })
            .collect();
        late.restore(keys.iter().map(|(k, v)| (k.as_slice(), v.as_slice())));
        assert_eq!(late.members(), want, "order {rotate}");
        assert_eq!(late.digest(), core.digest());
    }
}

proptest::proptest! {
    /// Law: the mesh of an owner key and a nonce is the id of the seed every signer of that key
    /// makes, whatever the key and the nonce.
    #[test]
    fn the_seeds_mesh_is_its_id(secret in proptest::array::uniform32(proptest::num::u8::ANY),
                                nonce in proptest::array::uniform32(proptest::num::u8::ANY)) {
        let owner = Key::from_seed(secret);
        let (mesh, bytes) = crate::hook::seed(&owner, nonce);
        proptest::prop_assert_eq!(crate::hook::seed_mesh(owner.public(), nonce), mesh);
        proptest::prop_assert_eq!(crate::hook::record_id(mesh, &bytes).map(|r| *r.as_bytes()), Some(*mesh.as_bytes()));
    }
}

/// In step, kept (`spec/freshness.md`): a near peer's stamp and then a slow peer's older one, as
/// gossip hands them on a box linked to both (decision 0087): the core keeps the near one, so a
/// fresh grant is judged by it.
#[test]
fn a_slow_peers_older_stamp_sets_nothing_back() {
    let mut core = core_of(&Mesh::fixed());
    assert_eq!(core.last_in_step(), None, "never in step since its start");
    core.in_step(NOW - 1_000);
    core.in_step(NOW - 12_000);
    assert_eq!(core.last_in_step(), Some(NOW - 1_000));
    core.in_step(NOW);
    assert_eq!(core.last_in_step(), Some(NOW));
}

proptest::proptest! {
    /// Law: the core holds the latest stamp it was given, whatever order they came in.
    #[test]
    fn the_core_keeps_the_latest_stamp_in_any_order(
        stamps in proptest::collection::vec(proptest::prelude::any::<u64>(), 1..40),
    ) {
        let mut core = core_of(&Mesh::fixed());
        for at in &stamps {
            core.in_step(*at);
        }
        proptest::prop_assert_eq!(core.last_in_step(), stamps.iter().copied().max());
    }
}
