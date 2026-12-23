//! What a record's end does (`spec/records.md`, section 3, `exp`: "the record counts before this
//! second only"), read at an ask and never by resolution: a credential binding's, and what rests
//! on the credential.

use super::adapters::{
    HOST, START, Signer, addresses, asking, core, http_evidence, http_signed, sigv4_evidence,
    sigv4_signed,
};
use super::fixture::{EveryKind, Key, Mesh, T0, every_kind};
use super::{NOW, named};
use crate::access::Core;
use crate::hook::{
    Adapter, Answer, Code, Evidence, Fact, Millis, Point, Sign as _, Validity, Via, Why,
};
use crate::make::Issuer;
use crate::model::{Action, Conditions, GrantTerms, Kind, PrincipalId, SystemKind, Target};
use crate::record::{SubjectText, Who};
use crate::view::NoCredential;

/// The second alice's binding ends at: a year after [`T0`].
const END: Millis = (T0 + 31_536_000) * 1_000;

/// The holder of `key` reads a bucket of photos by `sigv4` at `now`.
fn by_sigv4(core: &mut Core, key: &Key, now: Millis) -> Answer {
    let f = sigv4_signed(&Signer::Key(key), "s3", "GET", "/album", &[], b"", now);
    let bytes = sigv4_evidence("GET", "/album", &f);
    read(core, Point::Store, Adapter::Sigv4, &bytes, now)
}

/// The same by `http-sig`.
fn by_http(core: &mut Core, key: &Key, now: Millis) -> Answer {
    let uri = alloc::format!("http://{HOST}/album");
    let (at, nonce) = (now / 1_000, alloc::format!("{now:032}"));
    let f = http_signed(key, "GET", &uri, b"", at, at + 60, &nonce, None);
    let bytes = http_evidence("GET", &uri, &f);
    read(core, Point::Ingress, Adapter::HttpSig, &bytes, now)
}

fn read(core: &mut Core, point: Point, adapter: Adapter, bytes: &[u8], now: Millis) -> Answer {
    let ev = [Evidence { adapter, bytes }];
    let album = named(Some("photos"), "bucket", "album", None);
    let facts = [Fact::Via(Via::Apps), Fact::Lasts];
    core.ask(now, &asking(point, &ev, None, "read", album, &facts))
}

fn ended(a: &Answer) {
    let refusal = a.refusal().expect("a credential past its end is refused");
    assert_eq!(refusal.code(), Code::BadCredential(Why::Clock));
    assert!(
        refusal.words().contains("the key's credential has ended"),
        "{}",
        refusal.words()
    );
    let line = a.line().unwrap();
    assert!(line.starts_with("access no "), "{line}");
    assert!(line.contains(" principal=anyone "), "{line}");
    assert!(
        line.contains(" code=bad-credential missing=credential"),
        "{line}"
    );
}

/// A binding counts in the second before its `exp` and not in that second, nor 400 days on:
/// by the ask's clock alone, the record set and every other key as they were.
#[test]
fn a_binding_counts_before_its_end_only() {
    let e = every_kind();
    let mut a = core(&e, "node a");
    let digest = a.digest();
    for signed in [by_sigv4, by_http] {
        let yes = signed(&mut a, &e.alice_key, END - 1);
        assert!(yes.allowed(), "{:?}", yes.refusal());
        for now in [END, END + 1_000, NOW + 400 * 86_400_000] {
            ended(&signed(&mut a, &e.alice_key, now));
        }
        // A clock set right again reads it as in force.
        assert!(signed(&mut a, &e.alice_key, END - 2_000).allowed());
    }
    assert_eq!(a.digest(), digest, "an end changes no record");
    // A binding that states no end has none.
    let owner = by_sigv4(&mut a, &e.mesh.owner_key, END);
    assert!(owner.allowed(), "{:?}", owner.line());
}

/// What lasts is asked about again by the end of the credential that said who asks, the first of
/// the ends a yes rests on where it is (decision 0084).
#[test]
fn what_lasts_ends_with_the_credential() {
    let e = every_kind();
    let mut a = core(&e, "node a");
    for signed in [by_sigv4, by_http] {
        for (before, until) in [(15_000, END - 5_000), (3_000, END), (1, END)] {
            let yes = signed(&mut a, &e.alice_key, END - before);
            assert_eq!(yes.valid(), Validity::Until(until), "{:?}", yes.refusal());
        }
    }
}

/// Admissibility reads no time (`spec/records.md`, section 6, its end): what a user stated while
/// its binding held stands after it, and so does what its key signs after it, which no record can
/// tell apart. An end stops a key asking; a taking back stops it stating.
#[test]
fn what_an_ended_key_signed_stands() {
    let EveryKind {
        mut mesh,
        alice,
        alice_key,
        bob,
        bob_key,
        photos,
        ..
    } = every_kind();
    let id = mesh.id();
    let as_alice = Issuer {
        mesh: id,
        id: alice,
        key: &alice_key,
    };
    let heads = mesh.heads();
    let to_bob = mesh.add(as_alice.grant(
        SubjectText::Who(Who::local(bob)),
        &[Action::Read],
        Target::KindIn(photos, Kind::System(SystemKind::Bucket)),
        Conditions::default(),
        GrantTerms::default(),
        &heads,
    ));
    let heads = mesh.heads();
    let back = as_alice.taking_back(&[to_bob], &heads);
    let mut a = Core::new(
        id,
        alloc::boxed::Box::new(Key::of("node a")),
        addresses(),
        START,
    );
    for bytes in &mesh.made {
        a.insert(bytes).unwrap();
    }
    // Alice's binding has ended, her grant to bob has not.
    ended(&by_sigv4(&mut a, &alice_key, END));
    let yes = by_sigv4(&mut a, &bob_key, END);
    assert!(yes.allowed(), "{:?}", yes.refusal());
    // Her taking back, though it comes after her binding's end, is hers to make.
    a.insert(&back).unwrap();
    assert!(!by_sigv4(&mut a, &bob_key, END).allowed());
}

/// Two bindings of one key to one principal that did not see each other: the key counts to the
/// later end, in whatever order a box hears them; one that states no end has none.
#[test]
fn two_bindings_count_to_the_later_end() {
    let (early, late) = (NOW / 1_000 + 60, NOW / 1_000 + 120);
    for (one, two, until) in [
        (Some(early), Some(late), Some(late)),
        (Some(late), Some(early), Some(late)),
        (Some(early), None, None),
        (None, Some(early), None),
    ] {
        let mut m = Mesh::fixed();
        let user = m
            .owner()
            .statement(SystemKind::User, None, "carol", false, &m.heads());
        let user = PrincipalId(m.add(user).0);
        let key = Key::of("carol");
        let heads = m.heads();
        for end in [one, two] {
            let bytes = m.owner().binding(user, key.public(), end, &heads);
            m.add(bytes);
        }
        let view = &m.set.resolution().view;
        let at = |s: u64| {
            let of = view.credential(&key.public(), s * 1_000);
            of.map(|c| c.principal)
        };
        assert_eq!(at(early), Ok(user), "{one:?} {two:?}");
        assert_eq!(at(late - 1), Ok(user));
        assert_eq!(
            at(late),
            until.map_or(Ok(user), |_| Err(NoCredential::Ended))
        );
    }
}
