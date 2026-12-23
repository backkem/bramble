//! The golden vectors of `spec/records.md`, section 9: made here, checked against
//! `tests/vectors/records.txt`, and that text checked to be in the spec itself.
//!
//! `BRAMBLE_ACCESS_VECTORS=write cargo test -p bramble-access --lib vectors` writes the file
//! again; copy it into section 9 in the same commit.

extern crate std;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::fixture::{EveryKind, Key, every_kind, heads, unhex, unhex_vec};
use super::records::{FROST_KEY, FROST_MESSAGE, FROST_SIGNATURE, payload};
use super::resolution::{
    Case, bound_twice, different_rank, ended_key, equal_rank, left_for_good, named_twice,
    saw_and_did_not, sealed_twice,
};
use crate::cbor::{Bad, encoded};
use crate::hook::{Admission, Invite, JoinCode, Sign};
use crate::make::Issuer;
use crate::model::{Action, Conditions, GrantTerms, Kind, MeshId, SystemKind, Target, hex};
use crate::record::{RecordKind, SubjectText, Unsealed, open, to_be_signed, verify};
use crate::set::Refused;
use crate::view::node_id;

const FILE: &str = include_str!("../../tests/vectors/records.txt");
const SPEC: &str = include_str!("../../../../spec/records.md");

/// The vectors' text, a line that says what each is before it.
struct Text(String);

impl Text {
    fn heading(&mut self, line: &str) {
        self.0.push_str(&format!("\n# {line}\n"));
    }

    fn put(&mut self, what: &str, name: &str, bytes: &[u8]) {
        if !what.is_empty() {
            self.0.push_str(&format!("# {what}\n"));
        }
        self.0.push_str(&format!("{name} {}\n", hex(bytes)));
    }

    fn word(&mut self, name: &str, word: &str) {
        self.0.push_str(&format!("{name} {word}\n"));
    }
}

/// `COSE_Sign1` bytes of any header, signed: what a refusal of the header needs.
fn envelope(
    protected: &[u8],
    unprotected: &[u8],
    payload: &[u8],
    mesh: MeshId,
    key: &Key,
) -> Vec<u8> {
    let mut aad = b"bramble-access record v1\0".to_vec();
    aad.extend_from_slice(&mesh.0);
    let tbs = encoded(|e| {
        e.array(4);
        e.text("Signature1");
        e.bytes(protected);
        e.bytes(&aad);
        e.bytes(payload);
    });
    let signature = key.sign(&tbs);
    encoded(|e| {
        e.array(4);
        e.bytes(protected);
        e.raw(unprotected);
        e.bytes(payload);
        e.bytes(&signature);
    })
}

/// Profile 1's protected header for `kid`.
fn protected(kid: &[u8; 32]) -> Vec<u8> {
    let mut p = alloc::vec![0xa2, 0x01, 0x32, 0x04, 0x58, 0x20];
    p.extend_from_slice(kid);
    p
}

/// Section 9, item 6: one refusal per rule, each with what the core says of it.
fn refusals(e: &EveryKind, t: &mut Text) {
    let mesh = e.mesh.id();
    let owner = &e.mesh.owner_key;
    let heads = e.mesh.heads();
    let mut set = e.mesh.set.clone();
    let base = e
        .mesh
        .owner()
        .statement(SystemKind::User, None, "carol", false, &heads);
    let p = payload(&base);
    // The statement's payload: a map of four (iss, kind, parents, stated); iss's entry is 67
    // bytes from 1, kind's 6 from 68, its value the byte at 73.
    assert_eq!(
        (p[0], p[1], &p[68..74]),
        (0xa4, 0x01, &[0x3a, 0, 1, 0, 0, 3][..])
    );
    let iss = &p[1..68];
    let kind = &p[68..74];
    let rest = &p[74..];
    let splice = |head: &[u8], parts: &[&[u8]]| {
        let mut v = head.to_vec();
        for part in parts {
            v.extend_from_slice(part);
        }
        v
    };
    let sign =
        |payload: Vec<u8>| envelope(&protected(&owner.public()), &[0xa0], &payload, mesh, owner);
    let claims = |b: Bad| Refused::Unsealed(Unsealed::Claims(b));
    let mut cases: Vec<(&str, &str, Vec<u8>, Refused)> = alloc::vec![
        (
            "a tag (1) on the kind",
            "refused-tag",
            sign(splice(&p[..73], &[&[0xc1], &p[73..]])),
            claims(Bad::Tag)
        ),
        (
            "a float (3.0, half precision) for the kind",
            "refused-float",
            sign(splice(&p[..73], &[&[0xf9, 0x42, 0x00], &p[74..]])),
            claims(Bad::Float)
        ),
        (
            "the kind 3 in two bytes",
            "refused-not-shortest",
            sign(splice(&p[..73], &[&[0x18, 0x03], &p[74..]])),
            claims(Bad::NotShortest)
        ),
        (
            "the claims an indefinite-length map",
            "refused-indefinite",
            sign(splice(&[0xbf], &[&p[1..], &[0xff]])),
            claims(Bad::Indefinite)
        ),
        (
            "the kind's key before iss's",
            "refused-unsorted",
            sign(splice(&[0xa4], &[kind, iss, rest])),
            claims(Bad::Order)
        ),
        (
            "iss twice",
            "refused-duplicate",
            sign(splice(&[0xa5], &[iss, iss, kind, rest])),
            claims(Bad::Order)
        ),
        (
            "an unknown claim, key 9",
            "refused-unknown-claim",
            sign(splice(&[0xa5], &[iss, &[0x09, 0x00], kind, rest])),
            claims(Bad::Unknown)
        ),
        (
            "a byte after the record",
            "refused-trailing",
            splice(&base, &[&[0x00]]),
            Refused::Unsealed(Unsealed::Encoding(Bad::Trailing))
        ),
    ];
    let mut eddsa = alloc::vec![0xa2, 0x01, 0x27, 0x04, 0x58, 0x20];
    eddsa.extend_from_slice(&owner.public());
    cases.push((
        "another profile's protected header (alg -8): incomplete once the profile is stated",
        "refused-profile",
        envelope(&eddsa, &[0xa0], &p, mesh, owner),
        Refused::Unsealed(Unsealed::Profile),
    ));
    let mut kid_map = alloc::vec![0xa1, 0x04, 0x58, 0x20];
    kid_map.extend_from_slice(&owner.public());
    cases.push((
        "an unprotected header that is not empty ({4: kid})",
        "refused-unprotected",
        envelope(&protected(&owner.public()), &kid_map, &p, mesh, owner),
        Refused::Unsealed(Unsealed::Header),
    ));
    let as_owner_with_alice_key = Issuer {
        mesh,
        id: e.mesh.seed.owner,
        key: &e.alice_key,
    };
    cases.push((
        "a statement of the owner signed with alice's key",
        "refused-not-issuers",
        as_owner_with_alice_key.statement(SystemKind::User, None, "carol", false, &heads),
        Refused::NotIssuers,
    ));
    let as_alice = Issuer {
        mesh,
        id: e.alice,
        key: &e.alice_key,
    };
    let in_photos = Target::KindIn(e.photos, Kind::System(SystemKind::Bucket));
    cases.push((
        "a grant by alice of delete on the buckets of photos: wider than hers",
        "refused-wider",
        as_alice.grant(
            SubjectText::Group(e.family),
            &[Action::Delete],
            in_photos,
            Conditions::default(),
            GrantTerms::default(),
            &heads,
        ),
        Refused::Authority,
    ));
    let as_bob = Issuer {
        mesh,
        id: e.bob,
        key: &e.bob_key,
    };
    let alices = e
        .mesh
        .set
        .canonical()
        .find(|h| {
            h.record.kind == RecordKind::Grant
                && h.record.claims.iss.is_some_and(|w| w.id == e.alice)
        })
        .unwrap()
        .record
        .id;
    // The membership closure's head: a membership grant names parents in it only.
    let last_member = e
        .mesh
        .set
        .canonical()
        .filter(|h| h.record.kind == RecordKind::Membership)
        .last()
        .unwrap()
        .record
        .id;
    cases.push((
        "a membership grant by the owner of node a, a member already",
        "refused-member-again",
        e.mesh
            .owner()
            .membership(e.node_a.public(), None, &[last_member]),
        Refused::Authority,
    ));
    let (_, invite) = e.outside.first().expect("the fixture's invite");
    cases.push((
        "a membership grant by node a of node c, under the invite that admitted node b",
        "refused-spent-token",
        Issuer::node(mesh, &e.node_a).membership(
            Key::of("node c").public(),
            Some(invite.clone()),
            &[last_member],
        ),
        Refused::SpentToken,
    ));
    cases.push((
        "a taking back by bob of alice's grant to family: bob is not above it",
        "refused-not-above",
        as_bob.taking_back(&[alices], &heads),
        Refused::Authority,
    ));
    for (what, name, bytes, why) in cases {
        assert_eq!(set.insert(&bytes), Err(why.clone()), "{what}");
        t.put(&format!("{what}: refused, {why:?}"), name, &bytes);
    }
}

/// Section 9, item 7: a case's set and which of its records are effective.
fn case(t: &mut Text, n: &str, c: &Case) {
    let res = c.resolution();
    t.put(c.what, &format!("case-{n}-set"), &c.mesh.set.encode());
    for (what, id) in &c.named {
        let state = if res.applied.contains(id) {
            "applied"
        } else if res.effective.contains(id) {
            "effective"
        } else if c
            .mesh
            .set
            .get(id)
            .is_some_and(|h| h.record.kind == RecordKind::TakingBack)
        {
            "not-applied"
        } else {
            "not-effective"
        };
        t.0.push_str(&format!("# {what}\ncase-{n} {} {state}\n", hex(&id.0)));
    }
    for conflict in &res.conflicts {
        t.0.push_str(&format!("case-{n}-line {}", conflict.line()));
    }
}

fn make() -> String {
    let e = every_kind();
    let mesh = e.mesh.id();
    let mut t = Text(String::from(
        "# The access core's golden vectors (spec/records.md, section 9). Each vector is a line\n\
         # `name hex` (or `name words`) after a line that says what it is. Every signature is\n\
         # Ed25519's, deterministic; every key's seed is the SHA-256 of a word, but the owner's.\n",
    ));
    t.heading(
        "1. The seed of bramble-owner's fixed owner secret (32 bytes of 0e), and what it gives.",
    );
    t.put("", "seed", &e.mesh.seed.bytes);
    t.put("the mesh id: the seed's record id", "mesh", &mesh.0);
    t.put("the owner's principal id", "owner", &e.mesh.seed.owner.0);
    t.put("the scope system", "system", &e.mesh.seed.system.0);
    t.put("the scope default", "default", &e.mesh.seed.default.0);
    for (n, s) in e.mesh.seed.standing.iter().enumerate() {
        t.put("", &format!("g{}", n + 1), &s.0);
    }
    t.heading("2. The nodes' principal ids (node a, of the owner's grant; node b, of node a's).");
    t.put("", "node-a", &node_id(mesh, &e.node_a.public()).0);
    t.put("", "node-b", &node_id(mesh, &e.node_b.public()).0);
    t.heading(
        "2 to 4. One record of every kind, in the order made, each with its ToBeSigned and id.",
    );
    for (n, (what, bytes)) in e.records.iter().chain(&e.outside).enumerate() {
        let r = open(bytes, Some(mesh)).unwrap();
        let seed = r.kind == RecordKind::Seed;
        t.put(what, &format!("record-{n}"), bytes);
        t.put(
            "",
            &format!("tbs-{n}"),
            &to_be_signed(&r.kid, (!seed).then_some(mesh), &payload(bytes)),
        );
        t.put("", &format!("id-{n}"), &r.id.0);
    }
    t.heading(
        "5. The record set of them (the file's encoding), its digest, its membership closure.",
    );
    t.put("", "set", &e.mesh.set.encode());
    t.put("", "digest", &e.mesh.set.digest());
    let closure: Vec<String> = e.mesh.set.closure().map(|h| hex(&h.record.id.0)).collect();
    t.word("closure", &closure.join(","));
    t.heading("6. Refusals, one per rule of sections 1, 2 and 6, each on the set of 5.");
    refusals(&e, &mut t);
    t.heading("7. Resolution: each case's set, and what each of its records is.");
    case(&mut t, "a", &saw_and_did_not());
    case(&mut t, "b", &different_rank());
    case(&mut t, "c", &equal_rank(""));
    case(&mut t, "d", &bound_twice());
    case(&mut t, "e", &named_twice());
    case(&mut t, "f", &sealed_twice());
    let g = ended_key();
    case(&mut t, "g", &g);
    let mut set = g.mesh.set.clone();
    let again = g
        .mesh
        .owner()
        .membership(Key::of("box x").public(), None, &heads(&set));
    assert_eq!(set.insert(&again), Err(Refused::EndedKey));
    t.put(
        "the owner admits box x's key again, the taking back in its past: refused, EndedKey",
        "case-g-refused",
        &again,
    );
    let h = left_for_good();
    case(&mut t, "h", &h);
    let mut set = h.mesh.set.clone();
    let owners = h
        .named
        .first()
        .map(|(_, id)| *id)
        .expect("case h names node a's membership first");
    let for_a = Issuer::node(h.mesh.id(), &Key::of("node b")).taking_back(&[owners], &heads(&set));
    assert_eq!(set.insert(&for_a), Err(Refused::Authority));
    t.put(
        "node b takes back node a's membership, which the owner issued: refused, Authority \
         (nobody leaves for another)",
        "case-h-refused",
        &for_a,
    );
    t.heading(
        "8. RFC 9591, Appendix E.1: FROST(Ed25519, SHA-512)'s group key, message, signature.",
    );
    let key: [u8; 32] = unhex(FROST_KEY);
    let signature: [u8; 64] = unhex(FROST_SIGNATURE);
    let accepted = verify(&key, &unhex_vec(FROST_MESSAGE), &signature);
    t.put("", "frost-key", &key);
    t.put("", "frost-message", &unhex_vec(FROST_MESSAGE));
    t.put("", "frost-signature", &signature);
    t.word("frost-verified", if accepted { "yes" } else { "no" });
    t.heading(
        "9. The texts (decision 0081): node a's invite, and the owner's admission of node a, the \
         seed and its membership grant.",
    );
    let (_, invite) = e.outside.first().expect("the fixture's invite");
    let invite = Invite::new(mesh, invite.clone()).expect("an invite");
    assert_eq!(Invite::from_text(&invite.text()), Ok(invite.clone()));
    t.word("invite-text", &invite.text());
    let admission = Admission::new(e.records.iter().take(2).map(|(_, r)| r.clone()).collect())
        .expect("an admission");
    assert_eq!(
        Admission::from_text(&admission.text()),
        Ok(admission.clone())
    );
    t.word("admission-text", &admission.text());
    t.heading(
        "10. A join's refusal (decision 0081): each byte gossip's `refused` carries, its word.",
    );
    for byte in 1..=6 {
        let code = JoinCode::from_byte(byte).expect("a code");
        t.word(&format!("join-{byte}"), code.word());
    }
    t.0
}

#[test]
fn golden_vectors() {
    let text = make();
    if std::env::var_os("BRAMBLE_ACCESS_VECTORS").is_some_and(|v| v == "write") {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors/records.txt");
        std::fs::write(path, &text).unwrap();
        return;
    }
    assert_eq!(
        FILE.replace('\r', ""),
        text,
        "tests/vectors/records.txt: write it again"
    );
    assert!(
        SPEC.replace('\r', "").contains(&text),
        "spec/records.md, section 9, does not hold the vectors' text"
    );
}
