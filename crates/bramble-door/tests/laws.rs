//! The laws of the owner lines (decision 0067), as property tests: every line has one text and
//! decodes back from it; no other text decodes; nothing panics.

use bramble_door::{
    Line, LineError, MAX_CONTACT, MAX_HELD, MAX_INVITE, MAX_INVITES, MAX_ROSTER, Name, decode,
    encode,
};
use proptest::collection::{btree_set, vec};
use proptest::prelude::*;

/// Printable ASCII without `"` and `\`, 1 to `max` characters.
fn text(max: usize) -> impl Strategy<Value = String> {
    vec(
        prop_oneof![0x20u8..=0x21, 0x23u8..=0x5b, 0x5du8..=0x7e],
        1..=max,
    )
    .prop_map(|b| String::from_utf8(b).unwrap())
}

fn name() -> impl Strategy<Value = Name> {
    any::<[u8; 4]>().prop_map(Name)
}

/// Any value that has a text: within every bound, nothing twice, `held` ascending.
fn line() -> impl Strategy<Value = Line> {
    prop_oneof![
        (name(), any::<bool>()).prop_map(|(id, keeper)| Line::Tab { id, keeper }),
        vec(name(), 1..=MAX_ROSTER).prop_map(|mut names| {
            let mut seen = std::collections::BTreeSet::new();
            names.retain(|n| seen.insert(*n));
            Line::Roster(names)
        }),
        (0u8..=8).prop_map(|boxes| Line::Want { boxes }),
        (
            text(MAX_CONTACT),
            btree_set(text(64), 0..=MAX_INVITES),
            vec(any::<usize>(), MAX_INVITES)
        )
            .prop_map(|(contact, invites, order)| {
                // Invites in any order (the order is the sender's), none twice.
                let mut invites: Vec<String> = invites.into_iter().collect();
                for (k, j) in order.iter().enumerate().take(invites.len()) {
                    let len = invites.len();
                    invites.swap(k, j % len);
                }
                Line::Mesh { contact, invites }
            }),
        btree_set(any::<[u8; 32]>(), 0..40).prop_map(|h| Line::Held(h.into_iter().collect())),
    ]
}

/// Strings made of the lines' own pieces, so that near misses are tried, not only noise.
fn near() -> impl Strategy<Value = String> {
    vec(
        prop_oneof![
            Just(r#"{"tab":{"id":"#),
            Just(r#","keeper":"#),
            Just(r#"{"roster":["#),
            Just(r#"{"want":"invites","boxes":"#),
            Just(r#"{"mesh":{"contact":"#),
            Just(r#","invites":["#),
            Just(r#"{"held":["#),
            Just("\""),
            Just(","),
            Just("]"),
            Just("}"),
            Just("}}"),
            Just("true"),
            Just("false"),
            Just("0a1b2c3d"),
            Just("0"),
            Just("8"),
            Just("09"),
            Just("00000000000000000000000000000000000000000000000000000000000000ab"),
            Just("x"),
            Just(" "),
            Just("\\"),
        ],
        0..24,
    )
    .prop_map(|pieces| pieces.concat())
}

proptest! {
    /// Every value within its bounds has a text, and the text decodes back to it.
    #[test]
    fn a_line_round_trips(line in line()) {
        let text = encode(&line).unwrap();
        prop_assert!(text.len() <= bramble_door::MAX_LINE);
        prop_assert_eq!(decode(&text), Ok(line));
    }

    /// Whatever decodes encodes back to itself: one text per line. Nothing panics.
    #[test]
    fn only_canonical_texts_decode(text in ".{0,200}") {
        if let Ok(line) = decode(&text) {
            prop_assert_eq!(encode(&line).unwrap(), text);
        }
    }

    /// The same for strings built of the lines' pieces.
    #[test]
    fn near_texts_decode_only_when_canonical(text in near()) {
        if let Ok(line) = decode(&text) {
            prop_assert_eq!(encode(&line).unwrap(), text);
        }
    }

    /// A line with one byte changed, added or taken away is refused, or is another line's own
    /// text: never read as something it does not say.
    #[test]
    fn a_damaged_line_is_never_misread(line in line(), at in any::<usize>(), byte in 0x20u8..0x7f, how in 0u8..3) {
        let text = encode(&line).unwrap();
        let mut b = text.clone().into_bytes();
        let at = at % b.len();
        match how {
            0 => b[at] = byte,
            1 => b.insert(at, byte),
            _ => { b.remove(at); }
        }
        let damaged = String::from_utf8(b).unwrap();
        if let Ok(other) = decode(&damaged) {
            prop_assert_eq!(encode(&other).unwrap(), damaged);
        }
    }

    /// A value out of its bounds has no text: `encode` refuses it with `decode`'s reason.
    #[test]
    fn out_of_bounds_values_have_no_text(extra in 1usize..4) {
        let roster = Line::Roster((0..MAX_ROSTER + extra).map(|k| Name([0, 0, 0, u8::try_from(k).unwrap()])).collect());
        prop_assert_eq!(encode(&roster), Err(LineError::Count));
        let want = Line::Want { boxes: u8::try_from(MAX_INVITES + extra).unwrap() };
        prop_assert_eq!(encode(&want), Err(LineError::Number));
        let mesh = Line::Mesh { contact: "c".repeat(MAX_CONTACT + extra), invites: vec![] };
        prop_assert_eq!(encode(&mesh), Err(LineError::Text));
        let invite = Line::Mesh { contact: "c".into(), invites: vec!["i".repeat(MAX_INVITE + extra)] };
        prop_assert_eq!(encode(&invite), Err(LineError::Text));
        let held = Line::Held((0..MAX_HELD + extra).map(|k| {
            let mut h = [0u8; 32];
            h[..8].copy_from_slice(&(k as u64).to_be_bytes());
            h
        }).collect());
        prop_assert_eq!(encode(&held), Err(LineError::Count));
    }
}

/// A few lines as the page writes them, as documentation.
#[test]
fn the_page_s_lines() {
    assert_eq!(
        decode(r#"{"tab":{"id":"0a1b2c3d","keeper":true}}"#),
        Ok(Line::Tab {
            id: Name([0x0a, 0x1b, 0x2c, 0x3d]),
            keeper: true
        })
    );
    assert_eq!(
        decode(r#"{"want":"invites","boxes":0}"#),
        Ok(Line::Want { boxes: 0 })
    );
    assert_eq!(decode(r#"{"held":[]}"#), Ok(Line::Held(vec![])));
    // The same as the page would parse it, but not its one text.
    assert_eq!(
        decode(r#"{"want": "invites", "boxes": 0}"#),
        Err(LineError::Shape)
    );
}
