//! An invite and an admission as text (decision 0081; `spec/records.md`, section 8): each
//! round trips, refuses everything else, and is what a box joins and enters with.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use proptest::prelude::*;

use super::NOW;
use super::fixture::{Key, Mesh, every_kind};
use crate::hook::{
    Addresses, Admission, BadText, Core, Inserted, Invite, Issuer, Joined, MeshId, Reason, Records,
    Sign as _,
};

/// The owner's tool's admission of the node of `key` to the test mesh: the seed and one
/// membership grant by the owner, on the seed.
fn admission_of(m: &Mesh, key: [u8; 32]) -> Vec<Vec<u8>> {
    let grant = m.owner().membership(key, None, &m.heads());
    alloc::vec![m.seed.bytes.clone(), grant]
}

fn core_of(mesh: MeshId, tag: &str) -> Core {
    Core::new(
        mesh,
        Box::new(Key::of(tag)),
        Addresses::default(),
        NOW - 3_600_000,
    )
}

#[test]
fn a_box_enters_by_its_admission_and_joins_by_an_invite() {
    // The owner's tool makes the admission off the box; the box reads its text, holds a core of
    // the seed's mesh, and is a member once it holds the records.
    let m = Mesh::fixed();
    let a = Key::of("box a").public();
    let text = Admission::new(admission_of(&m, a)).unwrap().text();
    assert!(text.starts_with("BRAMBLE-ADMISSION:"));
    assert!(text.len() <= 4_096, "{}", text.len());
    let admission = Admission::from_text(&text).unwrap();
    assert_eq!(admission.mesh(), m.id());
    assert_eq!(admission.text(), text);
    let mut box_a = core_of(admission.mesh(), "box a");
    for record in admission.records() {
        assert!(matches!(box_a.insert(record), Ok(Inserted::New(_))));
    }
    assert!(box_a.is_member(&a));

    // It invites; the invite's text names the mesh, so a box with nothing knows what to hold.
    let invite = box_a.invite([0x77; 16]).unwrap();
    let text = invite.text();
    assert!(text.starts_with("BRAMBLE-INVITE:"));
    let read = Invite::from_text(&text).unwrap();
    assert_eq!(read, invite);
    let b = Key::of("box b").public();
    let mut box_b = core_of(read.mesh(), "box b");
    assert!(!box_b.is_member(&b));
    // Box a, the member, answers box b's join with the invite as presented.
    let Ok(Joined::Admitted { record, .. }) = box_a.join(&b, read.record()) else {
        panic!("not admitted");
    };
    // Box b, given the closure and the grant, finds itself a member.
    for bytes in box_a.records_for(&b, &[]) {
        box_b.insert(bytes).unwrap();
    }
    assert!(box_b.is_member(&b));
    assert!(
        box_b
            .ids()
            .any(|id| crate::hook::record_id(read.mesh(), &record) == Some(id))
    );

    // A box that is no member makes no invite.
    let outsider = core_of(m.id(), "box c");
    assert_eq!(outsider.invite([0x78; 16]), None);
}

/// The owner's tool takes a box back off the box (decision 0081, section 6): it signs the taking
/// back on what the box says, and types it as records; the box inserts them, and its core says
/// what they come to. The text round trips and refuses what is no records of the mesh.
#[test]
fn records_carry_a_taking_back_to_a_box() {
    let m = Mesh::fixed();
    let a = Key::of("box a").public();
    let mut box_a = core_of(m.id(), "box a");
    for record in admission_of(&m, a) {
        box_a.insert(&record).unwrap();
    }
    assert!(box_a.is_member(&a));
    assert_eq!(box_a.owner_key(), Some(m.owner_key.public()));
    let back = m.owner().taking_back(&box_a.membership(&a), &box_a.heads());
    let records = Records::new(m.id(), alloc::vec![back.clone()]).unwrap();
    let text = records.text();
    assert!(text.starts_with("BRAMBLE-RECORDS:"));
    let read = Records::from_text(&text).unwrap();
    assert_eq!(read, records);
    assert_eq!(read.mesh(), m.id());
    for record in read.records() {
        assert!(matches!(box_a.insert(record), Ok(Inserted::New(_))));
    }
    assert!(!box_a.is_member(&a));
    // Refused: none; another mesh's records (they do not open under this mesh); an invite,
    // which is no record of the set; a text of another prefix.
    assert_eq!(Records::new(m.id(), Vec::new()), Err(BadText::Shape));
    let other = MeshId::from_bytes([9; 32]);
    assert!(matches!(
        Records::new(other, alloc::vec![back.clone()]),
        Err(BadText::Record(_))
    ));
    let invite = Issuer::node(m.id(), &Key::of("box a")).invite([1; 16], &m.heads());
    assert_eq!(
        Records::new(m.id(), alloc::vec![invite]),
        Err(BadText::Kind)
    );
    assert_eq!(
        Records::from_text(&text.replace("RECORDS", "RECORD")),
        Err(BadText::Prefix)
    );
    assert_eq!(
        Records::new(m.id(), alloc::vec![back; 200]),
        Err(BadText::TooLong)
    );
}

#[test]
fn a_text_is_refused_in_words() {
    let m = Mesh::fixed();
    let records = admission_of(&m, Key::of("box a").public());
    let good = Admission::new(records.clone()).unwrap().text();
    let body = good.strip_prefix("BRAMBLE-ADMISSION:").unwrap();
    let refused = |text: &str| Admission::from_text(text).unwrap_err();
    assert_eq!(refused(&body.to_lowercase()), BadText::Prefix);
    assert_eq!(
        refused(&alloc::format!("BRAMBLE-ADMISSION:{}", body.to_lowercase())),
        BadText::Base32
    );
    assert_eq!(refused(&alloc::format!("{good}=")), BadText::Base32);
    assert_eq!(refused(&alloc::format!("{good} ")), BadText::Base32);
    assert_eq!(refused(&alloc::format!("{good}AAAAAAAA")), BadText::Shape);
    assert_eq!(
        refused(&alloc::format!("BRAMBLE-ADMISSION:{}", "A".repeat(4_096))),
        BadText::TooLong
    );
    assert_eq!(refused("BRAMBLE-ADMISSION:"), BadText::Shape);
    // Records in the wrong order, twice, of no seed, not admissible.
    let swapped = alloc::vec![records[1].clone(), records[0].clone()];
    assert_eq!(Admission::new(swapped), Err(BadText::Kind));
    let twice = alloc::vec![records[0].clone(), records[1].clone(), records[1].clone()];
    assert_eq!(Admission::new(twice), Err(BadText::Order));
    let two_seeds = alloc::vec![records[0].clone(), records[0].clone()];
    assert_eq!(Admission::new(two_seeds), Err(BadText::Order));
    let stranger = Issuer::node(m.id(), &Key::of("a stranger")).membership(
        Key::of("box a").public(),
        None,
        &m.heads(),
    );
    assert_eq!(
        Admission::new(alloc::vec![records[0].clone(), stranger]),
        Err(BadText::Record(Reason::NotIssuers))
    );
    assert_eq!(
        Admission::new(alloc::vec![b"no record".to_vec()]),
        Err(BadText::Record(Reason::Encoding))
    );
    assert_eq!(Admission::new(Vec::new()), Err(BadText::Shape));

    // An invite: of another kind, of another mesh than its text says, cut, too long.
    let e = every_kind();
    let (_, invite) = e.outside.first().unwrap();
    let good = Invite::new(e.mesh.id(), invite.clone()).unwrap().text();
    let refused = |text: &str| Invite::from_text(text).unwrap_err();
    assert_eq!(
        Invite::new(e.mesh.id(), e.records[1].1.clone()),
        Err(BadText::Kind)
    );
    assert_eq!(
        Invite::new(MeshId::from_bytes([9; 32]), invite.clone()),
        Err(BadText::Record(Reason::Signature))
    );
    assert_eq!(refused("BRAMBLE-INVITE:AAA"), BadText::Base32);
    assert_eq!(refused("BRAMBLE-INVITE:AAAAAAAA"), BadText::Shape);
    assert_eq!(
        Invite::new(e.mesh.id(), invite[..invite.len() - 1].to_vec()),
        Err(BadText::Record(Reason::Encoding))
    );
    assert_eq!(
        refused(&alloc::format!("BRAMBLE-INVITE:{}", "A".repeat(27_000))),
        BadText::TooLong
    );
    assert_eq!(
        refused(&good.replace("INVITE", "ADMISSION")),
        BadText::Prefix
    );
    // Each word.
    let words: Vec<&str> = [
        BadText::TooLong,
        BadText::Prefix,
        BadText::Base32,
        BadText::Shape,
        BadText::Kind,
        BadText::Order,
        BadText::Record(Reason::Signature),
    ]
    .iter()
    .map(|b| b.word())
    .collect();
    assert_eq!(
        words,
        [
            "too-long", "prefix", "base32", "shape", "kind", "order", "record"
        ]
    );
}

/// A text with one character changed, dropped or added at `at`.
fn mutated(text: &str, at: usize, how: u8, c: char) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    let at = at % (chars.len() + 1);
    match how % 3 {
        0 if at < chars.len() => chars[at] = c,
        1 if at < chars.len() => {
            chars.remove(at);
        }
        _ => chars.insert(at, c),
    }
    chars.into_iter().collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Law: an admission of any node's key round trips through its text, and its mesh is its
    /// seed's.
    #[test]
    fn an_admission_round_trips(seed in any::<[u8; 32]>()) {
        let m = Mesh::fixed();
        let admission = Admission::new(admission_of(&m, Key::from_seed(seed).public())).unwrap();
        let read = Admission::from_text(&admission.text()).unwrap();
        prop_assert_eq!(read.mesh(), m.id());
        prop_assert_eq!(&read, &admission);
    }

    /// Law: a text read is the one text of what it says, whatever was changed in it; a change
    /// that leaves it readable is refused or reads back as itself, never a panic.
    #[test]
    fn a_changed_text_is_refused_or_canonical(
        at in 0usize..700,
        how in any::<u8>(),
        c in proptest::sample::select(alloc::vec!['A', 'Z', '2', '7', 'a', '=', ' ', '1', 'Q']),
    ) {
        let m = Mesh::fixed();
        let admission = Admission::new(admission_of(&m, Key::of("box a").public())).unwrap();
        let text = mutated(&admission.text(), at, how, c);
        if let Ok(read) = Admission::from_text(&text) {
            prop_assert_eq!(read.text(), text);
        }
        let e = every_kind();
        let (_, invite) = e.outside.first().unwrap();
        let invite = Invite::new(e.mesh.id(), invite.clone()).unwrap();
        let text = mutated(&invite.text(), at, how, c);
        if let Ok(read) = Invite::from_text(&text) {
            prop_assert_eq!(read.text(), text);
        }
        let back = m.owner().taking_back(&[m.seed.standing[0]], &m.heads());
        let records = Records::new(m.id(), alloc::vec![back]).unwrap();
        let text = mutated(&records.text(), at, how, c);
        if let Ok(read) = Records::from_text(&text) {
            prop_assert_eq!(read.text(), text);
        }
    }

    /// Law: any string is refused or read as its own text, never a panic.
    #[test]
    fn any_text_is_refused_or_canonical(
        body in "[A-Z2-7]{0,64}",
        invite in any::<bool>(),
    ) {
        if invite {
            let text = alloc::format!("BRAMBLE-INVITE:{body}");
            if let Ok(read) = Invite::from_text(&text) {
                prop_assert_eq!(read.text(), text);
            }
        } else {
            let text = alloc::format!("BRAMBLE-ADMISSION:{body}");
            if let Ok(read) = Admission::from_text(&text) {
                prop_assert_eq!(read.text(), text);
            }
            let text = alloc::format!("BRAMBLE-RECORDS:{body}");
            if let Ok(read) = Records::from_text(&text) {
                prop_assert_eq!(read.text(), text);
            }
        }
    }
}
