//! Sealed values (`spec/delivery.md`, section 4): sealed by a writer the evaluator lets `write`,
//! to recipients it lets `read`, opened only for a yes, and never printed.

use alloc::borrow::ToOwned as _;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use proptest::prelude::*;
extern crate std;

use std::{env, fs};

use super::fixture::{Key, Mesh};
use super::{NOW, named};
use crate::hook::{Addresses, Agree, Code, Core, Inserted, Millis, Named, Reason, Sign as _, Why};
use crate::make::Issuer;
use crate::model::{
    Action, Conditions, GrantTerms, Kind, PrincipalId, RecordId, Resource, ResourceId, SystemKind,
    Target,
};
use crate::record::{SubjectText, Who, open_sealed};
use crate::sealed::{DerivedSealingKey, Outcome, Sealed, SecretValue, ToSeal};

/// The secret every test seals.
fn anthropic() -> Named<'static> {
    named(Some("default"), "secret", "anthropic", None)
}

/// A user of the mesh: its principal, its credential and the sealing key derived from it.
struct User {
    id: PrincipalId,
    key: Key,
    sealing: DerivedSealingKey,
    /// Its sealing key's record.
    stated: RecordId,
    /// Its credential's binding.
    bound: RecordId,
}

/// A mesh with the secret `anthropic` stated in `default`, and `n` users, each with a bound
/// credential and a sealing key derived from it.
struct World {
    mesh: Mesh,
    secret: [u8; 32],
    users: Vec<User>,
}

fn seed_of(tag: &str) -> [u8; 32] {
    super::id(tag)
}

fn world(n: usize) -> World {
    let mut mesh = Mesh::fixed();
    let default = mesh.seed.default;
    let heads = mesh.heads();
    let secret = mesh
        .add(mesh.owner().statement(
            SystemKind::Secret,
            Some(default),
            "anthropic",
            false,
            &heads,
        ))
        .0;
    let mut users = Vec::new();
    for i in 0..n {
        let name = alloc::format!("user{i}");
        let heads = mesh.heads();
        let id = PrincipalId(
            mesh.add(
                mesh.owner()
                    .statement(SystemKind::User, None, &name, false, &heads),
            )
            .0,
        );
        let seed = seed_of(&name);
        let key = Key::from_seed(seed);
        let heads = mesh.heads();
        let bound = mesh.add(mesh.owner().binding(id, key.public(), None, &heads));
        let sealing = DerivedSealingKey::from_secret(&seed);
        let heads = mesh.heads();
        let as_user = Issuer {
            mesh: mesh.id(),
            id,
            key: &key,
        };
        let stated = mesh.add(as_user.sealing_key(sealing.public(), &heads));
        users.push(User {
            id,
            key,
            sealing,
            stated,
            bound,
        });
    }
    World {
        mesh,
        secret,
        users,
    }
}

impl World {
    /// The owner's grant to `who` of `read` on the secret.
    fn grant_read(&mut self, who: SubjectText) -> RecordId {
        self.grant(who, Action::Read)
    }

    /// The owner's grant to `who` of `action` on the secret.
    fn grant(&mut self, who: SubjectText, action: Action) -> RecordId {
        let default = self.mesh.seed.default;
        let heads = self.mesh.heads();
        let bytes = self.mesh.owner().grant(
            who,
            &[action],
            Target::Resource(Resource {
                scope: Some(default),
                kind: Kind::System(SystemKind::Secret),
                id: ResourceId::Bytes(self.secret),
                sub: None,
            }),
            Conditions::default(),
            GrantTerms::default(),
            &heads,
        );
        self.mesh.add(bytes)
    }

    /// The owner's taking back of `ends`.
    fn take_back(&mut self, ends: &[RecordId]) -> Vec<u8> {
        let heads = self.mesh.heads();
        let bytes = self.mesh.owner().taking_back(ends, &heads);
        self.mesh.add(bytes.clone());
        bytes
    }

    /// A box's core holding every record made so far.
    fn core(&self) -> Core {
        let mut core = Core::new(
            self.mesh.id(),
            Box::new(Key::of("this box")),
            Addresses::default(),
            NOW - 3_600_000,
        );
        for bytes in &self.mesh.made {
            core.insert(bytes).unwrap();
        }
        core
    }
}

fn value(text: &str) -> SecretValue {
    SecretValue::new(text.as_bytes().to_vec()).unwrap()
}

/// What an outcome says, for a test's message: its lines and its refusal's words, never a value.
fn said<T>(o: &Outcome<T>) -> String {
    let refusal = match &o.result {
        Ok(_) => String::from("yes"),
        Err(r) => alloc::format!("{}: {}", r.code().word(), r.words()),
    };
    alloc::format!("{refusal}\n{}", o.lines.join(""))
}

fn seal_to(core: &mut Core, writer: &Key, to: &[[u8; 32]], v: &SecretValue) -> Outcome<Sealed> {
    core.seal(
        NOW,
        writer,
        &ToSeal {
            secret: anthropic(),
            value: v,
            to,
        },
        [0x5e; 32],
    )
}

/// The sealed value's bytes of a seal that must be made.
fn value_of(o: Outcome<Sealed>) -> Vec<u8> {
    o.result().map_err(|r| r.words().to_owned()).unwrap().value
}

/// A value of the secret sealed to `to` by `issuer`, of version `number`, on `parents`, outside
/// any core: the sealed value's bytes and its version's (kind 11).
fn by_hand(
    w: &World,
    issuer: &Issuer<'_>,
    number: u64,
    parents: &[RecordId],
    to: &[[u8; 32]],
    tag: u8,
) -> (Vec<u8>, Vec<u8>) {
    let v = value("made-up");
    let seal = crate::sealed::seal(w.mesh.id(), &w.secret, number, &v, to, &[tag; 32]).unwrap();
    let value = issuer.sealed(w.secret, seal, NOW / 1_000, parents);
    let id = open_sealed(&value, w.mesh.id()).unwrap().id;
    let default = w.mesh.seed.default;
    let version = issuer.secret_version(default, w.secret, number, id, NOW / 1_000, parents);
    (value, version)
}

#[test]
fn a_value_sealed_to_two_users_opens_for_each() {
    let mut w = world(3);
    let (u0, u1) = (w.users[0].id, w.users[1].id);
    w.grant_read(SubjectText::Who(Who::local(u0)));
    w.grant_read(SubjectText::Who(Who::local(u1)));
    let mut core = w.core();
    let to = [w.users[0].sealing.public(), w.users[1].sealing.public()];
    let v = value("sk-made-up-0123456789");
    let sealed = seal_to(&mut core, &w.mesh.owner_key, &to, &v);
    // One line for the writer's `write`, one for each recipient's `read`.
    assert_eq!(sealed.lines().len(), 3, "{}", said(&sealed));
    let made = sealed.result().map_err(|r| r.words().to_owned()).unwrap();
    // Both in one call: the version, inserted already, names the sealed value.
    assert_eq!(made.number, 1);
    assert!(matches!(core.insert(&made.record), Ok(Inserted::Held(id)) if id == made.id));
    let current = core.version(anthropic()).unwrap();
    assert_eq!(
        (current.number, current.id, current.value_id),
        (1, made.id, made.value_id)
    );
    let bytes = made.value;
    let record = open_sealed(&bytes, w.mesh.id()).unwrap();
    assert_eq!(record.id, made.value_id);
    let seal = record.claims.seal.as_ref().unwrap();
    assert_eq!(seal.recipients.len(), 2);
    assert!(seal.recipients[0].key < seal.recipients[1].key);
    for u in &w.users[..2] {
        let opened = core.open(NOW, anthropic(), &bytes, &u.sealing);
        // One line, for the recipient's `read`: the writer's is its version's standing.
        assert_eq!(opened.lines().len(), 1, "{}", said(&opened));
        let got = opened.result().map_err(|r| r.words().to_owned()).unwrap();
        assert_eq!(got.expose(), v.expose());
    }
    // The third user is no recipient, and may not read it.
    let third = core.open(NOW, anthropic(), &bytes, &w.users[2].sealing);
    let r = third.result.as_ref().err().unwrap();
    assert_eq!(r.code(), Code::NotGranted);
}

#[test]
fn sealing_refuses_a_key_unknown_or_taken_back_and_a_recipient_without_read() {
    let mut w = world(2);
    let u0 = w.users[0].id;
    w.grant_read(SubjectText::Who(Who::local(u0)));
    let stated = w.users[0].stated;
    let mut core = w.core();
    let v = value("made-up");
    let unknown = DerivedSealingKey::from_secret(&[7; 32]).public();
    let o = seal_to(&mut core, &w.mesh.owner_key, &[unknown], &v);
    let r = o.result.as_ref().err().unwrap();
    assert_eq!(r.code(), Code::BadCredential(Why::UnknownKey));
    assert!(r.words().contains("not one in use"), "{}", r.words());
    // The second user has no `read`: the seal is refused, in the evaluator's words.
    let to = [w.users[0].sealing.public(), w.users[1].sealing.public()];
    let o = seal_to(&mut core, &w.mesh.owner_key, &to, &v);
    assert_eq!(o.result.as_ref().err().unwrap().code(), Code::NotGranted);
    // A user's sealing key taken back is unknown to the next seal.
    let back = w.take_back(&[stated]);
    core.insert(&back).unwrap();
    let o = seal_to(&mut core, &w.mesh.owner_key, &to[..1], &v);
    let r = o.result.as_ref().err().unwrap();
    assert_eq!(r.code(), Code::BadCredential(Why::UnknownKey));
    // A writer the evaluator does not let `write` seals nothing.
    let o = seal_to(&mut core, &w.users[1].key, &to[1..], &v);
    assert_eq!(o.result.as_ref().err().unwrap().code(), Code::NotGranted);
}

#[test]
fn a_taking_back_seen_stops_the_next_opening() {
    let mut w = world(2);
    let (u0, u1) = (w.users[0].id, w.users[1].id);
    let g0 = w.grant_read(SubjectText::Who(Who::local(u0)));
    w.grant_read(SubjectText::Who(Who::local(u1)));
    let stated = w.users[1].stated;
    let mut core = w.core();
    let to = [w.users[0].sealing.public(), w.users[1].sealing.public()];
    let v = value("made-up");
    let bytes = value_of(seal_to(&mut core, &w.mesh.owner_key, &to, &v));
    // The grant to the first user taken back: its next opening is refused.
    let back = w.take_back(&[g0]);
    core.insert(&back).unwrap();
    let o = core.open(NOW, anthropic(), &bytes, &w.users[0].sealing);
    assert_eq!(o.result.as_ref().err().unwrap().code(), Code::NotGranted);
    // The second user's sealing key taken back: its next opening is refused.
    assert!(
        core.open(NOW, anthropic(), &bytes, &w.users[1].sealing)
            .result
            .is_ok()
    );
    let back = w.take_back(&[stated]);
    core.insert(&back).unwrap();
    let o = core.open(NOW, anthropic(), &bytes, &w.users[1].sealing);
    let r = o.result.as_ref().err().unwrap();
    assert_eq!(r.code(), Code::BadCredential(Why::UnknownKey));
}

#[test]
fn a_sealing_key_falls_with_the_credential_that_stated_it() {
    let mut w = world(1);
    let u0 = w.users[0].id;
    w.grant_read(SubjectText::Who(Who::local(u0)));
    let bound = w.users[0].bound;
    let mut core = w.core();
    let to = [w.users[0].sealing.public()];
    let v = value("made-up");
    let bytes = value_of(seal_to(&mut core, &w.mesh.owner_key, &to, &v));
    let back = w.take_back(&[bound]);
    core.insert(&back).unwrap();
    let o = core.open(NOW, anthropic(), &bytes, &w.users[0].sealing);
    let r = o.result.as_ref().err().unwrap();
    assert_eq!(r.code(), Code::BadCredential(Why::UnknownKey));
    let o = seal_to(&mut core, &w.mesh.owner_key, &to, &v);
    let r = o.result.as_ref().err().unwrap();
    assert_eq!(r.code(), Code::BadCredential(Why::UnknownKey));
}

/// A credential past its end seals nothing, and its sealing key neither takes a value nor opens
/// one: it is in use while the credential is. What it sealed before stands (`spec/records.md`,
/// section 6: what was made while a chain held stays as made).
#[test]
fn a_sealing_key_ends_with_the_credential_that_stated_it() {
    let mut w = world(1);
    let u0 = w.users[0].id;
    w.grant_read(SubjectText::Who(Who::local(u0)));
    w.grant(SubjectText::Who(Who::local(u0)), Action::Write);
    // The user's second device, bound for a minute.
    let end = NOW + 60_000;
    let seed = seed_of("the second device");
    let device = Key::from_seed(seed);
    let sealing = DerivedSealingKey::from_secret(&seed);
    let heads = w.mesh.heads();
    let bound = w
        .mesh
        .owner()
        .binding(u0, device.public(), Some(end / 1_000), &heads);
    w.mesh.add(bound);
    let heads = w.mesh.heads();
    let stated = Issuer {
        mesh: w.mesh.id(),
        id: u0,
        key: &device,
    }
    .sealing_key(sealing.public(), &heads);
    w.mesh.add(stated);
    let mut core = w.core();
    let v = value("made-up");
    let first = w.users[0].sealing.public();
    let seal = |core: &mut Core, now: Millis, to: &[[u8; 32]]| {
        let what = ToSeal {
            secret: anthropic(),
            value: &v,
            to,
        };
        core.seal(now, &device, &what, [0x5e; 32])
    };
    let bytes = value_of(seal(&mut core, end - 1, &[first, sealing.public()]));
    let o = core.open(end - 1, anthropic(), &bytes, &sealing);
    assert!(o.result.is_ok(), "{}", said(&o));
    let clock = |code: Code| assert_eq!(code, Code::BadCredential(Why::Clock));
    let o = core.open(end, anthropic(), &bytes, &sealing);
    clock(o.result.as_ref().err().unwrap().code());
    let o = seal(&mut core, end, &[first]);
    clock(o.result.as_ref().err().unwrap().code());
    let what = ToSeal {
        secret: anthropic(),
        value: &v,
        to: &[sealing.public()],
    };
    let o = core.seal(end, &w.mesh.owner_key, &what, [0x5e; 32]);
    clock(o.result.as_ref().err().unwrap().code());
    let o = core.open(end, anthropic(), &bytes, &w.users[0].sealing);
    assert!(o.result.is_ok(), "{}", said(&o));
}

#[test]
fn a_sealed_value_changed_or_of_another_secret_does_not_open() {
    let mut w = world(1);
    let u0 = w.users[0].id;
    w.grant_read(SubjectText::Who(Who::local(u0)));
    let default = w.mesh.seed.default;
    let heads = w.mesh.heads();
    w.mesh.add(
        w.mesh
            .owner()
            .statement(SystemKind::Secret, Some(default), "other", false, &heads),
    );
    let mut core = w.core();
    let to = [w.users[0].sealing.public()];
    let v = value("made-up");
    let bytes = value_of(seal_to(&mut core, &w.mesh.owner_key, &to, &v));
    let holder = &w.users[0].sealing;
    for i in [bytes.len() / 2, bytes.len() - 1] {
        let mut changed = bytes.clone();
        changed[i] ^= 1;
        let o = core.open(NOW, anthropic(), &changed, holder);
        assert!(matches!(
            o.result.as_ref().err().map(|r| r.code()),
            Some(Code::BadCredential(Why::Signature | Why::Malformed))
        ));
    }
    let other = named(Some("default"), "secret", "other", None);
    let o = core.open(NOW, other, &bytes, holder);
    let r = o.result.as_ref().err().map(|r| r.code());
    // Nobody granted `read` on the other secret: refused before it is read.
    assert_eq!(r, Some(Code::NotGranted));
    // A secret the mesh does not state seals nothing.
    let none = named(Some("default"), "secret", "nothing", None);
    let o = core.seal(
        NOW,
        &w.mesh.owner_key,
        &ToSeal {
            secret: none,
            value: &v,
            to: &to,
        },
        [1; 32],
    );
    let r = o.result.as_ref().err().unwrap();
    assert_eq!(r.code(), Code::BadCredential(Why::Malformed));
}

#[test]
fn a_writer_without_write_is_not_believed() {
    let mut w = world(2);
    let (u0, u1) = (w.users[0].id, w.users[1].id);
    w.grant_read(SubjectText::Who(Who::local(u0)));
    let mut core = w.core();
    // The second user, who holds no `write`, signs a sealed value and its version.
    let to = [w.users[0].sealing.public()];
    let as_u1 = Issuer {
        mesh: w.mesh.id(),
        id: u1,
        key: &w.users[1].key,
    };
    let (bytes, version) = by_hand(&w, &as_u1, 1, &w.mesh.heads(), &to, 3);
    // Its version is refused by the record set: who may issue it is whom the evaluator lets
    // `write` the secret.
    let no = core.insert(&version).unwrap_err();
    assert_eq!(no.reason(), Reason::Authority);
    // So the value rests on nothing the box holds.
    let o = core.open(NOW, anthropic(), &bytes, &w.users[0].sealing);
    assert_eq!(o.lines().len(), 2, "{}", said(&o));
    let r = o.result.as_ref().err().unwrap();
    assert_eq!(r.code(), Code::Incomplete);
}

#[test]
fn a_value_waits_for_its_version_and_a_version_names_one_value() {
    let mut w = world(2);
    let u0 = w.users[0].id;
    w.grant_read(SubjectText::Who(Who::local(u0)));
    let to = [w.users[0].sealing.public()];
    let holder = &w.users[0].sealing;
    // The writer's box seals; another box holds the records before it.
    let mut other = w.core();
    let mut writers = w.core();
    let made = seal_to(&mut writers, &w.mesh.owner_key, &to, &value("made-up"))
        .result()
        .map_err(|r| r.words().to_owned())
        .unwrap();
    // A value without its version: refused, in words that say to ask again.
    let o = other.open(NOW, anthropic(), &made.value, holder);
    let r = o.result.as_ref().err().unwrap();
    assert_eq!(r.code(), Code::Incomplete);
    assert!(r.words().contains("ask again"), "{}", r.words());
    assert_eq!(other.version(anthropic()), None);
    // A version without its value: the current version, with nothing yet to open.
    other.insert(&made.record).unwrap();
    let current = other.version(anthropic()).unwrap();
    assert_eq!(current.value_id, made.value_id);
    assert!(
        other
            .open(NOW, anthropic(), &made.value, holder)
            .result
            .is_ok()
    );
    // Another value of the same writer and number that the version does not name: not held.
    let (stray, _) = by_hand(&w, &w.mesh.owner(), 1, &w.mesh.heads(), &to, 7);
    let o = other.open(NOW, anthropic(), &stray, holder);
    assert_eq!(o.result.as_ref().err().unwrap().code(), Code::Incomplete);
    // The next seal on that box is version 2, on the first.
    let next = seal_to(&mut other, &w.mesh.owner_key, &to, &value("again"))
        .result()
        .map_err(|r| r.words().to_owned())
        .unwrap();
    assert_eq!(next.number, 2);
    assert_eq!(other.version(anthropic()).unwrap().id, next.id);
    // The first still opens: it stands, though it is not the current one.
    assert!(
        other
            .open(NOW, anthropic(), &made.value, holder)
            .result
            .is_ok()
    );
}

#[test]
fn a_version_is_one_more_than_the_last_in_its_past_of_a_stated_secret() {
    let mut w = world(1);
    let u0 = w.users[0].id;
    w.grant_read(SubjectText::Who(Who::local(u0)));
    let to = [w.users[0].sealing.public()];
    let mut core = w.core();
    let heads = w.mesh.heads();
    let owner = w.mesh.owner();
    // Version 2 where 1 is due.
    let (_, two) = by_hand(&w, &owner, 2, &heads, &to, 1);
    assert_eq!(core.insert(&two).unwrap_err().reason(), Reason::Version);
    let (_, one) = by_hand(&w, &owner, 1, &heads, &to, 1);
    core.insert(&one).unwrap();
    // Version 1 again, on it: one more is due.
    let (_, again) = by_hand(&w, &owner, 1, &core.heads(), &to, 2);
    assert_eq!(core.insert(&again).unwrap_err().reason(), Reason::Version);
    // A version of a secret the mesh does not state.
    let default = w.mesh.seed.default;
    let stray = owner.secret_version(default, [9; 32], 1, RecordId([1; 32]), 1, &core.heads());
    assert_eq!(core.insert(&stray).unwrap_err().reason(), Reason::Authority);
}

#[test]
fn a_value_is_at_most_1_mib_and_its_record_is_not_held_to_16_kib() {
    assert!(SecretValue::new(alloc::vec![0; SecretValue::MAX + 1]).is_none());
    let mut w = world(1);
    let u0 = w.users[0].id;
    w.grant_read(SubjectText::Who(Who::local(u0)));
    let mut core = w.core();
    let v = SecretValue::new(alloc::vec![0x42; SecretValue::MAX]).unwrap();
    let to = [w.users[0].sealing.public()];
    let bytes = value_of(seal_to(&mut core, &w.mesh.owner_key, &to, &v));
    assert!(bytes.len() > SecretValue::MAX);
    // The set refuses it: a sealed value is kept outside.
    assert!(core.insert(&bytes).is_err());
    let got = core.open(NOW, anthropic(), &bytes, &w.users[0].sealing);
    assert!(got.result().is_ok_and(|g| g.expose() == v.expose()));
    // A ciphertext one byte past the bound is refused by the decoder before anything opens.
    let mut seal = open_sealed(&bytes, w.mesh.id())
        .unwrap()
        .claims
        .seal
        .unwrap();
    seal.ciphertext.push(0);
    let as_owner = w.mesh.owner();
    let long = as_owner.sealed(w.secret, seal, NOW / 1_000, &w.mesh.heads());
    assert!(open_sealed(&long, w.mesh.id()).is_err());
}

/// Compiles only while `T` is neither `Debug` nor `Display`: a second impl for either makes the
/// call ambiguous.
trait NotPrinted<A> {
    fn checked() {}
}
impl<T: ?Sized> NotPrinted<()> for T {}
impl<T: ?Sized + core::fmt::Debug> NotPrinted<u8> for T {}
trait NotShown<A> {
    fn checked() {}
}
impl<T: ?Sized> NotShown<()> for T {}
impl<T: ?Sized + core::fmt::Display> NotShown<u8> for T {}

#[test]
fn a_value_cannot_be_printed_and_is_in_no_line_or_refusal() {
    <SecretValue as NotPrinted<_>>::checked();
    <SecretValue as NotShown<_>>::checked();
    <Outcome<SecretValue> as NotPrinted<_>>::checked();
    <DerivedSealingKey as NotPrinted<_>>::checked();

    let mut w = world(2);
    let u0 = w.users[0].id;
    w.grant_read(SubjectText::Who(Who::local(u0)));
    let mut core = w.core();
    let text = "sk-made-up-VALUE-in-no-line";
    let v = value(text);
    let to = [w.users[0].sealing.public()];
    let sealed = seal_to(&mut core, &w.mesh.owner_key, &to, &v);
    let mut every = said(&sealed);
    let made = sealed.result().map_err(|r| r.words().to_owned()).unwrap();
    every.push_str(&alloc::format!("{made:?}"));
    let bytes = made.value;
    for holder in [&w.users[0].sealing, &w.users[1].sealing] {
        every.push_str(&said(&core.open(NOW, anthropic(), &bytes, holder)));
    }
    every.push_str(&alloc::format!("{:?}", open_sealed(&bytes, w.mesh.id())));
    every.push_str(&core.conflicts().join(""));
    let hex = crate::model::hex(text.as_bytes());
    assert!(!every.contains(text) && !every.contains(&hex[..16]));
    assert!(!every.contains("VALUE"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// For drawn views, a value is opened only for a recipient with a yes for `read`, and a
    /// taking back the box has seen (of the grant or of the sealing key) stops the next opening.
    #[test]
    fn opened_only_for_a_yes(
        granted in prop::collection::vec(any::<bool>(), 4),
        sealed_to in prop::collection::vec(any::<bool>(), 4),
        grant_back in prop::collection::vec(any::<bool>(), 4),
        key_back in prop::collection::vec(any::<bool>(), 4),
        random in any::<[u8; 32]>(),
    ) {
        let mut w = world(4);
        let mut grants = Vec::new();
        for (i, g) in granted.iter().enumerate() {
            let u = w.users[i].id;
            grants.push(g.then(|| w.grant_read(SubjectText::Who(Who::local(u)))));
        }
        let mut core = w.core();
        let to: Vec<[u8; 32]> = (0..4)
            .filter(|i| sealed_to[*i])
            .map(|i| w.users[i].sealing.public())
            .collect();
        let v = value("made-up");
        let o = core.seal(NOW, &w.mesh.owner_key, &ToSeal {
            secret: anthropic(), value: &v, to: &to,
        }, random);
        let lets = (0..4).filter(|i| sealed_to[*i]).all(|i| granted[i]);
        prop_assert_eq!(o.result.is_ok(), lets && !to.is_empty());
        let bytes = match o.result() {
            Ok(b) => b.value,
            // Sealed to one without a yes: nothing is made, so nothing opens.
            Err(_) => return Ok(()),
        };
        for i in 0..4 {
            let opened = core.open(NOW, anthropic(), &bytes, &w.users[i].sealing);
            prop_assert_eq!(opened.result.is_ok(), sealed_to[i] && granted[i]);
        }
        // Takings back, seen by the box.
        let mut ends = Vec::new();
        for i in 0..4 {
            if grant_back[i] {
                ends.extend(grants[i]);
            }
            if key_back[i] {
                ends.push(w.users[i].stated);
            }
        }
        if !ends.is_empty() {
            let back = w.take_back(&ends);
            core.insert(&back).unwrap();
        }
        for i in 0..4 {
            let still = sealed_to[i] && granted[i] && !grant_back[i] && !key_back[i];
            let opened = core.open(NOW, anthropic(), &bytes, &w.users[i].sealing);
            prop_assert_eq!(opened.result.is_ok(), still);
        }
    }
}

/// What the writer's taking back ends in [`around`]: its `write`, or its key.
#[derive(Clone, Copy, Debug)]
enum Ends {
    Write,
    Key,
}

/// A writer's values around the taking back of its `write` or its key (`spec/delivery.md`,
/// section 4, "Opening"): user 1 granted `write`, user 0 `read`. The writer seals `before`, its
/// version 1 on the heads H; the owner states a record R and takes back what `ends` names, both
/// on the heads after `before` (H'), so the taking back saw `before` and not R. The writer's key
/// then seals `unseen`, version 2 on R; `backdated`, version 2 on H'; `older`, version 1 on H; and
/// `after`, version 2 on the taking back, whose version no record set admits.
struct Around {
    w: World,
    before: Vec<u8>,
    unseen: Vec<u8>,
    backdated: Vec<u8>,
    older: Vec<u8>,
    after: Vec<u8>,
    /// `after`'s version.
    after_version: Vec<u8>,
    /// The taking back's place in `made`.
    taking_back: usize,
}

fn around(ends: Ends) -> Around {
    let mut w = world(2);
    let (u0, u1) = (w.users[0].id, w.users[1].id);
    w.grant_read(SubjectText::Who(Who::local(u0)));
    let write = w.grant(SubjectText::Who(Who::local(u1)), Action::Write);
    let to = [w.users[0].sealing.public()];
    let writer = |w: &World, number: u64, parents: &[RecordId], tag: u8| {
        let issuer = Issuer {
            mesh: w.mesh.id(),
            id: u1,
            key: &w.users[1].key,
        };
        by_hand(w, &issuer, number, parents, &to, tag)
    };
    let h = w.mesh.heads();
    let (before, v) = writer(&w, 1, &h, 1);
    w.mesh.add(v);
    let seen = w.mesh.heads();
    let default = w.mesh.seed.default;
    let r = w.mesh.add(w.mesh.owner().statement(
        SystemKind::Secret,
        Some(default),
        "other",
        false,
        &seen,
    ));
    let end = match ends {
        Ends::Write => write,
        Ends::Key => w.users[1].bound,
    };
    let t = w.mesh.add(w.mesh.owner().taking_back(&[end], &seen));
    let taking_back = w.mesh.made.len() - 1;
    let (unseen, v) = writer(&w, 2, &[r], 2);
    w.mesh.add(v);
    let (backdated, v) = writer(&w, 2, &seen, 3);
    w.mesh.add(v);
    let (older, v) = writer(&w, 1, &h, 4);
    w.mesh.add(v);
    let (after, after_version) = writer(&w, 2, &[t], 5);
    Around {
        before,
        unseen,
        backdated,
        older,
        after,
        after_version,
        taking_back,
        w,
    }
}

impl Around {
    /// A box's core given the records made in `order` (indices of `made`), each as soon as its
    /// parents are held: a drawn order of arrival.
    fn core_in(&self, order: &[usize]) -> Core {
        let mut core = Core::new(
            self.w.mesh.id(),
            Box::new(Key::of("this box")),
            Addresses::default(),
            NOW - 3_600_000,
        );
        let mut waiting: Vec<usize> = order.to_vec();
        while !waiting.is_empty() {
            let before = waiting.len();
            waiting.retain(|i| core.insert(&self.w.mesh.made[*i]).is_err());
            assert!(waiting.len() < before, "a record that never enters");
        }
        core
    }

    fn opens(&self, core: &mut Core, sealed: &[u8]) -> bool {
        core.open(NOW, anthropic(), sealed, &self.w.users[0].sealing)
            .result
            .is_ok()
    }

    /// The record id of a sealed value.
    fn id(&self, sealed: &[u8]) -> RecordId {
        open_sealed(sealed, self.w.mesh.id()).unwrap().id
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// The law of a writer taken back (the owner's answer of 2026-12-14, each version named in
    /// the record set): in every order of arrival, a version the taking back saw opens; one its
    /// writer's key seals beside the taking back or after it, on any parents, does not, wherever
    /// the taking back is held; and the version the taking back saw stays the current one.
    #[test]
    fn a_version_the_taking_back_saw_opens_and_no_other_by_that_key(
        by_key in any::<bool>(),
        order in Just((0..around(Ends::Write).w.mesh.made.len()).collect::<Vec<usize>>())
            .prop_shuffle(),
    ) {
        let a = around(if by_key { Ends::Key } else { Ends::Write });
        let mut core = a.core_in(&order);
        prop_assert!(a.opens(&mut core, &a.before));
        for v in [&a.unseen, &a.backdated, &a.older, &a.after] {
            prop_assert!(!a.opens(&mut core, v));
        }
        prop_assert!(core.insert(&a.after_version).is_err());
        let current = core.version(anthropic()).unwrap();
        prop_assert_eq!(current.value_id, a.id(&a.before));
        prop_assert_eq!(current.number, 1);
    }
}

#[test]
fn before_the_taking_back_arrives_every_version_held_opens() {
    for ends in [Ends::Write, Ends::Key] {
        let a = around(ends);
        // The box holds everything but the taking back: the window it does not close.
        let all_but: Vec<usize> = (0..a.w.mesh.made.len())
            .filter(|i| *i != a.taking_back)
            .collect();
        let mut core = a.core_in(&all_but);
        for sealed in [&a.before, &a.unseen, &a.backdated, &a.older] {
            assert!(a.opens(&mut core, sealed), "{ends:?}");
        }
        // `after`'s version rests on the taking back: not held, so not opened.
        let o = core.open(NOW, anthropic(), &a.after, &a.w.users[0].sealing);
        let r = o.result.as_ref().err().unwrap();
        assert_eq!(r.code(), Code::Incomplete);
    }
}

#[test]
fn a_version_that_does_not_stand_is_refused_in_its_words() {
    for ends in [Ends::Write, Ends::Key] {
        let a = around(ends);
        let mut core = a.core_in(&(0..a.w.mesh.made.len()).collect::<Vec<usize>>());
        for sealed in [&a.unseen, &a.backdated, &a.older] {
            let o = core.open(NOW, anthropic(), sealed, &a.w.users[0].sealing);
            // The recipient's `read`, then the refusal: its writer's `write`, in the core's words.
            assert_eq!(o.lines().len(), 2, "{}", said(&o));
            let r = o.result.as_ref().err().unwrap();
            assert_eq!(r.code(), Code::NotGranted);
            assert!(r.words().contains("does not stand"), "{}", r.words());
            assert!(r.words().contains("`write`"), "{}", r.words());
        }
        let o = core.open(NOW, anthropic(), &a.before, &a.w.users[0].sealing);
        assert_eq!(o.lines().len(), 1, "{}", said(&o));
    }
}

/// The owner's answer (2026-12-14): a writer's key taken back seals nothing that opens where the
/// taking back is held, on any parents, before the secret is written again or after; the owner's
/// rewrite is the current version. Before each version was named in the record set, this test
/// was its opposite (`a_backdated_value_opens_and_a_rewrite_alone_does_not_close_it`): a value
/// sealed on parents older than the taking back opened, over the rewrite.
#[test]
fn a_backdated_value_does_not_open_and_the_rewrite_is_current() {
    let mut w = world(2);
    let (u0, u1) = (w.users[0].id, w.users[1].id);
    w.grant_read(SubjectText::Who(Who::local(u0)));
    let write = w.grant(SubjectText::Who(Who::local(u1)), Action::Write);
    let to = [w.users[0].sealing.public()];
    let stolen = |w: &World, number: u64, parents: &[RecordId], tag: u8| {
        let issuer = Issuer {
            mesh: w.mesh.id(),
            id: u1,
            key: &w.users[1].key,
        };
        by_hand(w, &issuer, number, parents, &to, tag)
    };
    let old = w.mesh.heads();
    // Version 1, sealed by the writer while it held `write`.
    let (first, v) = stolen(&w, 1, &old, 1);
    let first_version = w.mesh.add(v);
    let seen = w.mesh.heads();
    // Its key is stolen; the owner takes back its `write`, having seen version 1.
    w.take_back(&[write]);
    // Before any rewrite: version 2 by the stolen key on the heads before the taking back.
    let (early, v) = stolen(&w, 2, &seen, 2);
    w.mesh.add(v);
    let mut core = w.core();
    let holder = &w.users[0].sealing;
    assert!(core.open(NOW, anthropic(), &first, holder).result.is_ok());
    assert!(core.open(NOW, anthropic(), &early, holder).result.is_err());
    assert_eq!(core.version(anthropic()).unwrap().id, first_version);
    // The owner writes it again: version 3, on everything the box holds.
    let rewrite = core
        .seal(
            NOW,
            &w.mesh.owner_key,
            &ToSeal {
                secret: anthropic(),
                value: &value("rewritten"),
                to: &to,
            },
            [4; 32],
        )
        .result()
        .map_err(|r| r.words().to_owned())
        .unwrap();
    assert_eq!(rewrite.number, 3);
    assert!(
        core.open(NOW, anthropic(), &rewrite.value, holder)
            .result
            .is_ok()
    );
    // After it: the stolen key's versions on the heads before the taking back and on older
    // ones enter the set and do not open; one on the rewrite's heads is refused by the set.
    for (number, parents, tag) in [(2, &seen, 5), (1, &old, 6)] {
        let (late, v) = stolen(&w, number, parents, tag);
        core.insert(&v).unwrap();
        assert!(core.open(NOW, anthropic(), &late, holder).result.is_err());
    }
    let (on_it, v) = stolen(&w, 4, &core.heads(), 7);
    assert_eq!(core.insert(&v).unwrap_err().reason(), Reason::Authority);
    let o = core.open(NOW, anthropic(), &on_it, holder);
    assert_eq!(o.result.as_ref().err().unwrap().code(), Code::Incomplete);
    // The rewrite is the current version throughout.
    assert_eq!(core.version(anthropic()).unwrap().id, rewrite.id);
}

/// Two writers that both hold `write` seal one version number without seeing each other: both
/// stand and both open, and the model orders them (`spec/records.md`, section 7, "Versions of a
/// secret"): the issuer of lower rank first, the owner's over a user's, then the lower record id.
/// A box that holds both says so in a conflict line naming the current one; the next seal, on
/// both, is one more and current, and the conflict is gone.
#[test]
fn two_writers_of_one_number_are_ordered_by_rank_then_record_id() {
    let mut w = world(3);
    let (u0, u1, u2) = (w.users[0].id, w.users[1].id, w.users[2].id);
    w.grant_read(SubjectText::Who(Who::local(u0)));
    w.grant(SubjectText::Who(Who::local(u1)), Action::Write);
    w.grant(SubjectText::Who(Who::local(u2)), Action::Write);
    let to = [w.users[0].sealing.public()];
    let h = w.mesh.heads();
    let user = |w: &World, i: usize, tag: u8| {
        let issuer = Issuer {
            mesh: w.mesh.id(),
            id: w.users[i].id,
            key: &w.users[i].key,
        };
        by_hand(w, &issuer, 1, &h, &to, tag)
    };
    let by_owner = by_hand(&w, &w.mesh.owner(), 1, &h, &to, 1);
    let by_u1 = user(&w, 1, 2);
    let by_u2 = user(&w, 2, 3);
    let id = |v: &[u8]| crate::record::open(v, Some(w.mesh.id())).unwrap().id;
    let holder = &w.users[0].sealing;
    for order in [[0, 1, 2], [2, 1, 0], [1, 0, 2]] {
        let mut core = w.core();
        let all = [&by_owner, &by_u1, &by_u2];
        for i in order {
            core.insert(&all[i].1).unwrap();
        }
        for (sealed, _) in all {
            assert!(core.open(NOW, anthropic(), sealed, holder).result.is_ok());
        }
        assert_eq!(core.version(anthropic()).unwrap().id, id(&by_owner.1));
        let lines = core.conflicts();
        let [line] = lines.as_slice() else {
            panic!("one conflict: {lines:?}")
        };
        assert!(line.starts_with("access conflict version="), "{line}");
        let current = crate::model::hex16(&id(&by_owner.1).0);
        assert!(
            line.ends_with(&alloc::format!(" current={current}\n")),
            "{line}"
        );
    }
    // Without the owner's: two users of one rank, by the lower record id.
    let mut core = w.core();
    core.insert(&by_u2.1).unwrap();
    core.insert(&by_u1.1).unwrap();
    let lower = id(&by_u1.1).min(id(&by_u2.1));
    assert_eq!(core.version(anthropic()).unwrap().id, lower);
    // The first user's box, holding both, seals again: version 2, on both, current.
    let next = seal_to(&mut core, &w.users[1].key, &to, &value("next"))
        .result()
        .map_err(|r| r.words().to_owned())
        .unwrap();
    assert_eq!(next.number, 2);
    assert_eq!(core.version(anthropic()).unwrap().id, next.id);
    assert!(core.conflicts().is_empty());
}

const FILE: &str = include_str!("../../tests/vectors/sealed.txt");
const SPEC: &str = include_str!("../../../../spec/delivery.md");

/// The sealed values' golden vectors: a small mesh, two nodes' derived sealing keys and their
/// records, a value sealed to both with every input of its HPKE, and its opening by each.
fn sealed_vectors() -> String {
    use crate::hpke::{derive_key_pair, expand, extract, x25519};
    use crate::model::hex;
    use crate::sealed::{drawn, info_0};

    let mut t = String::from(
        "# The sealed values' golden vectors (spec/delivery.md, section 4). Each vector is a\n\
         # line `name hex` after a line that says what it is. The mesh is bramble-owner's fixed\n\
         # owner secret's, as in records.txt; its records go in in the order given.\n",
    );
    let mut put = |what: &str, name: &str, bytes: &[u8]| {
        if !what.is_empty() {
            t.push_str(&alloc::format!("# {what}\n"));
        }
        t.push_str(&alloc::format!("{name} {}\n", hex(bytes)));
    };
    let mut m = Mesh::fixed();
    let mesh = m.id();
    put("the seed", "record", &m.seed.bytes);
    put("the mesh id: the seed's record id", "mesh", &mesh.0);
    let (a, b) = (Key::of("node a"), Key::of("node b"));
    let mut sealing = Vec::new();
    for (tag, node) in [("a", &a), ("b", &b)] {
        let secret = seed_of(&alloc::format!("node {tag}"));
        let prk = extract(b"bramble-access seal key v1", &[&secret]);
        let ikm: [u8; 32] = expand(&prk, &[]);
        let (sk, pk) = derive_key_pair(&ikm);
        assert_eq!(DerivedSealingKey::from_secret(&secret).public(), pk);
        put(
            &alloc::format!(
                "node {tag}'s secret key (the SHA-256 of \"node {tag}\"), its sealing key's IKM, private and public keys"
            ),
            &alloc::format!("node-{tag}-secret"),
            &secret,
        );
        put("", &alloc::format!("node-{tag}-seal-ikm"), &ikm);
        put("", &alloc::format!("node-{tag}-seal-sk"), &sk);
        put("", &alloc::format!("node-{tag}-seal-pk"), &pk);
        let heads = m.heads();
        let bytes = m.owner().membership(node.public(), None, &heads);
        m.add(bytes.clone());
        put(
            &alloc::format!("membership grant by the owner: node {tag}"),
            "record",
            &bytes,
        );
        sealing.push((sk, pk, node));
    }
    for (tag, (_, pk, node)) in ["a", "b"].iter().zip(sealing.iter()) {
        let heads = m.heads();
        let bytes = Issuer::node(mesh, *node).sealing_key(*pk, &heads);
        m.add(bytes.clone());
        put(
            &alloc::format!("sealing key: node {tag}'s, for its node key"),
            "record",
            &bytes,
        );
    }
    let default = m.seed.default;
    let heads = m.heads();
    let stated = m
        .owner()
        .statement(SystemKind::Secret, Some(default), "api-key", false, &heads);
    let secret = m.add(stated.clone()).0;
    put("statement: secret api-key in default", "record", &stated);
    let heads = m.heads();
    let grant = m.owner().grant(
        SubjectText::Members,
        &[Action::Read],
        Target::Resource(Resource {
            scope: Some(default),
            kind: Kind::System(SystemKind::Secret),
            id: ResourceId::Bytes(secret),
            sub: None,
        }),
        Conditions::default(),
        GrantTerms::default(),
        &heads,
    );
    m.add(grant.clone());
    put(
        "grant: members may read the secret api-key",
        "record",
        &grant,
    );

    let random = [0x5e; 32];
    let text = b"sk-made-up-0123456789abcdef";
    let v = SecretValue::new(text.to_vec()).unwrap();
    let mut keys: Vec<[u8; 32]> = sealing.iter().map(|s| s.1).collect();
    keys.sort();
    let (k, each) = drawn(&random, &keys);
    let base = info_0(mesh, &secret, 1);
    put(
        "the value sealed, version 1, by the owner at 2027-01-01, to both nodes: the value",
        "value",
        text,
    );
    put(
        "the 32 random bytes the writer drew, and the content key drawn from them",
        "random",
        &random,
    );
    put("", "content-key", &*k);
    put(
        "info_0: \"bramble-access seal v1\" 00, mesh id, secret id, version",
        "info-0",
        &base,
    );
    let mut core = Core::new(
        mesh,
        Box::new(Key::of("this box")),
        Addresses::default(),
        NOW - 3_600_000,
    );
    for bytes in &m.made {
        core.insert(bytes).unwrap();
    }
    let o = core.seal(
        NOW,
        &m.owner_key,
        &ToSeal {
            secret: named(Some("default"), "secret", "api-key", None),
            value: &v,
            to: &keys,
        },
        random,
    );
    let made = o.result().map_err(|r| r.words().to_owned()).unwrap();
    let bytes = made.value.clone();
    let record = open_sealed(&bytes, mesh).unwrap();
    let seal = record.claims.seal.as_ref().unwrap();
    for (i, (key, ikm_e)) in keys.iter().zip(each.iter()).enumerate() {
        let n = i + 1;
        let s = &seal.recipients[i];
        assert_eq!(s.key, *key);
        put(
            &alloc::format!(
                "recipient {n}, ascending by key: its key, ikmE drawn, info, HPKE's enc and the content key wrapped"
            ),
            &alloc::format!("recipient-{n}-key"),
            key,
        );
        put("", &alloc::format!("recipient-{n}-ikme"), &**ikm_e);
        put(
            "",
            &alloc::format!("recipient-{n}-info"),
            &[base.as_slice(), key].concat(),
        );
        put("", &alloc::format!("recipient-{n}-enc"), &s.enc);
        put("", &alloc::format!("recipient-{n}-wrapped"), &s.wrapped);
    }
    put(
        "the value's ciphertext and tag: ChaCha20Poly1305 under the content key, zero nonce, aad info_0",
        "ciphertext",
        &seal.ciphertext,
    );
    put(
        "the sealed value, kind 16, and its record id",
        "sealed",
        &bytes,
    );
    put("", "sealed-id", &record.id.0);
    put(
        "its version, kind 11, by the owner on the same heads: version 1 of api-key, naming the \
         sealed value; and its record id",
        "version",
        &made.record,
    );
    put("", "version-id", &made.id.0);
    // Its refusals, each on the set it was made on, before the version.
    let heads = m.heads();
    for (what, name, bytes, reason) in [
        (
            "version 2 of api-key where 1 is due: refused, Version",
            "refused-version-number",
            m.owner()
                .secret_version(default, secret, 2, record.id, NOW / 1_000, &heads),
            crate::set::Refused::Version,
        ),
        (
            "version 1 of api-key by node a, which may read it and not write it: refused, Authority",
            "refused-version-writer",
            Issuer::node(mesh, &a).secret_version(
                default,
                secret,
                1,
                record.id,
                NOW / 1_000,
                &heads,
            ),
            crate::set::Refused::Authority,
        ),
    ] {
        assert_eq!(m.set.clone().insert(&bytes), Err(reason));
        put(what, name, &bytes);
    }
    for (tag, (sk, pk, _)) in ["a", "b"].iter().zip(sealing.iter()) {
        let s = seal.recipients.iter().find(|s| s.key == *pk).unwrap();
        let holder = sealing_holder(*sk, *pk);
        let opened = core.open(
            NOW,
            named(Some("default"), "secret", "api-key", None),
            &bytes,
            &holder,
        );
        let got = opened.result().map_err(|r| r.words().to_owned()).unwrap();
        assert_eq!(got.expose(), text);
        put(
            &alloc::format!("opened by node {tag}: X25519(its private key, its enc), the value"),
            &alloc::format!("open-{tag}-dh"),
            &x25519(sk, &s.enc),
        );
        put("", &alloc::format!("open-{tag}-value"), got.expose());
    }
    t
}

/// A holder of a sealing key given by its two halves.
fn sealing_holder(sk: [u8; 32], pk: [u8; 32]) -> impl Agree {
    struct Held([u8; 32], [u8; 32]);
    impl Agree for Held {
        fn public(&self) -> [u8; 32] {
            self.1
        }
        fn agree(&self, enc: &[u8; 32]) -> Option<[u8; 32]> {
            Some(crate::hpke::x25519(&self.0, enc))
        }
    }
    Held(sk, pk)
}

#[test]
fn golden_vectors() {
    let text = sealed_vectors();
    if env::var_os("BRAMBLE_ACCESS_VECTORS").is_some_and(|v| v == "write") {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors/sealed.txt");
        fs::write(path, &text).unwrap();
        return;
    }
    assert_eq!(
        FILE.replace('\r', ""),
        text,
        "tests/vectors/sealed.txt: write it again"
    );
    assert!(
        SPEC.replace('\r', "").contains(&text),
        "spec/delivery.md, section 4, does not hold the vectors' text"
    );
}
