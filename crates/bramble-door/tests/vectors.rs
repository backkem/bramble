//! Golden vectors of the owner lines (decision 0067). The page holds its own encoder and decoder
//! (`web/src/lines.ts`) to these files (`web/test/door.mjs`).
//!
//! - `lines.txt`: one line per row, after a name for it (`tab-keeper`, `roster-three`, …): each
//!   decodes, and its value encodes back to it byte for byte.
//! - `refused.txt`: one text per row that `decode` refuses, after the reason it gives.
//!
//! To change them on purpose, regenerate and review the diff:
//!
//! ```sh
//! BRAMBLE_REGENERATE_VECTORS=1 cargo test -p bramble-door --test vectors
//! ```

use std::fmt::Write as _;

use bramble_door::{Line, LineError, MAX_INVITES, MAX_ROSTER, Name, decode, encode};

const FILES: [(&str, &str); 2] = [
    ("lines.txt", include_str!("vectors/lines.txt")),
    ("refused.txt", include_str!("vectors/refused.txt")),
];

/// A contact as the node writes one (`docs/protocol.md`, "Tunnels"), for node `09`×32.
const CONTACT: &str = "0909090909090909090909090909090909090909090909090909090909090909@[fd62:7261:6d00::1]:7000 via 198.18.0.3:6081";

fn names(n: usize) -> Vec<Name> {
    (0..n)
        .map(|k| Name([0x0a, 0x1b, 0x2c, u8::try_from(k).unwrap()]))
        .collect()
}

/// The lines of `lines.txt`, by name.
pub fn lines() -> Vec<(&'static str, Line)> {
    vec![
        (
            "tab-keeper",
            Line::Tab {
                id: Name([0x0a, 0x1b, 0x2c, 0x3d]),
                keeper: true,
            },
        ),
        (
            "tab-caller",
            Line::Tab {
                id: Name([0xff; 4]),
                keeper: false,
            },
        ),
        ("roster-one", Line::Roster(names(1))),
        (
            "roster-three",
            Line::Roster(vec![
                Name([0xff; 4]),
                Name([0x00; 4]),
                Name([0x0a, 0x1b, 0x2c, 0x3d]),
            ]),
        ),
        ("roster-full", Line::Roster(names(MAX_ROSTER))),
        ("want-none", Line::Want { boxes: 0 }),
        ("want-three", Line::Want { boxes: 3 }),
        (
            "mesh-contact",
            Line::Mesh {
                contact: CONTACT.to_owned(),
                invites: vec![],
            },
        ),
        (
            "mesh-invites",
            Line::Mesh {
                contact: CONTACT.to_owned(),
                invites: vec![
                    "BRAMBLE-INVITE:AAAA".to_owned(),
                    "BRAMBLE-INVITE:AAAB".to_owned(),
                ],
            },
        ),
        ("held-none", Line::Held(vec![])),
        ("held-two", Line::Held(vec![[0x00; 32], [0xab; 32]])),
    ]
}

/// The refused texts, each with the reason `decode` must give.
pub fn refused() -> Vec<(LineError, String)> {
    let tab = r#"{"tab":{"id":"0a1b2c3d","keeper":true}}"#;
    let h0 = "00".repeat(32);
    let ha = "ab".repeat(32);
    let seventeen = (0..=MAX_ROSTER)
        .map(|k| format!("\"0a1b2c{k:02x}\""))
        .collect::<Vec<_>>()
        .join(",");
    let nine = (0..=MAX_INVITES)
        .map(|k| format!("\"I{k}\""))
        .collect::<Vec<_>>()
        .join(",");
    vec![
        (LineError::Shape, String::new()),
        (LineError::Shape, "{}".to_owned()),
        (LineError::Shape, r#"{"hello":1}"#.to_owned()),
        (
            LineError::Shape,
            r#"{"tab":{"keeper":true,"id":"0a1b2c3d"}}"#.to_owned(),
        ),
        (
            LineError::Shape,
            r#"{ "tab":{"id":"0a1b2c3d","keeper":true}}"#.to_owned(),
        ),
        (LineError::Shape, format!("{tab}}}")),
        (
            LineError::Shape,
            r#"{"tab":{"id":"0a1b2c3d","keeper":1}}"#.to_owned(),
        ),
        (
            LineError::Shape,
            r#"{"tab":{"id":"0a1b2c3d","keeper":true,"x":1}}"#.to_owned(),
        ),
        (
            LineError::Shape,
            r#"{"want":"objects","boxes":0}"#.to_owned(),
        ),
        (
            LineError::Shape,
            r#"{"want":"invites","boxes":1.0}"#.to_owned(),
        ),
        (LineError::Shape, r#"{"roster":"0a1b2c3d"}"#.to_owned()),
        (
            LineError::Name,
            r#"{"tab":{"id":"0A1B2C3D","keeper":true}}"#.to_owned(),
        ),
        (
            LineError::Name,
            r#"{"tab":{"id":"0a1b2c3","keeper":true}}"#.to_owned(),
        ),
        (
            LineError::Name,
            r#"{"roster":["0a1b2c3d","door"]}"#.to_owned(),
        ),
        (
            LineError::Hash,
            format!(r#"{{"held":["{}"]}}"#, h0.to_uppercase().replace('0', "A")),
        ),
        (LineError::Hash, r#"{"held":["00"]}"#.to_owned()),
        (
            LineError::Number,
            r#"{"want":"invites","boxes":01}"#.to_owned(),
        ),
        (
            LineError::Number,
            r#"{"want":"invites","boxes":-1}"#.to_owned(),
        ),
        (
            LineError::Number,
            r#"{"want":"invites","boxes":9}"#.to_owned(),
        ),
        (
            LineError::Text,
            r#"{"mesh":{"contact":"","invites":[]}}"#.to_owned(),
        ),
        (
            LineError::Text,
            r#"{"mesh":{"contact":"a\"b","invites":[]}}"#.to_owned(),
        ),
        (
            LineError::Text,
            r#"{"mesh":{"contact":"a\\b","invites":[]}}"#.to_owned(),
        ),
        (
            LineError::Text,
            "{\"mesh\":{\"contact\":\"caf\u{e9}\",\"invites\":[]}}".to_owned(),
        ),
        (LineError::Count, r#"{"roster":[]}"#.to_owned()),
        (LineError::Count, format!(r#"{{"roster":[{seventeen}]}}"#)),
        (
            LineError::Count,
            format!(r#"{{"mesh":{{"contact":"c","invites":[{nine}]}}}}"#),
        ),
        (
            LineError::Repeated,
            r#"{"roster":["0a1b2c3d","0a1b2c3d"]}"#.to_owned(),
        ),
        (
            LineError::Repeated,
            format!(r#"{{"held":["{h0}","{h0}"]}}"#),
        ),
        (
            LineError::Repeated,
            r#"{"mesh":{"contact":"c","invites":["I","I"]}}"#.to_owned(),
        ),
        (LineError::Order, format!(r#"{{"held":["{ha}","{h0}"]}}"#)),
    ]
}

fn reason(e: LineError) -> &'static str {
    match e {
        LineError::TooLong => "too-long",
        LineError::Shape => "shape",
        LineError::Name => "name",
        LineError::Hash => "hash",
        LineError::Number => "number",
        LineError::Text => "text",
        LineError::Count => "count",
        LineError::Repeated => "repeated",
        LineError::Order => "order",
        _ => "other",
    }
}

fn build() -> [String; 2] {
    let lines = lines().iter().fold(String::new(), |mut s, (name, line)| {
        let _ = writeln!(s, "{name} {}", encode(line).unwrap());
        s
    });
    let refused = refused().iter().fold(String::new(), |mut s, (e, text)| {
        // A refused text holds no line break, so each is one row.
        assert!(!text.contains('\n'));
        let _ = writeln!(s, "{} {text}", reason(*e));
        s
    });
    [lines, refused]
}

#[test]
fn golden_vectors_do_not_drift() {
    let built = build();
    if std::env::var_os("BRAMBLE_REGENERATE_VECTORS").is_some() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
        std::fs::create_dir_all(&dir).unwrap();
        for ((name, _), content) in FILES.iter().zip(&built) {
            std::fs::write(dir.join(name), content).unwrap();
        }
        return;
    }
    for ((name, checked_in), content) in FILES.iter().zip(&built) {
        assert_eq!(
            checked_in.replace("\r\n", "\n"),
            *content,
            "tests/vectors/{name} has drifted; see this file's docs to regenerate on purpose"
        );
    }
}

/// Every line decodes to its value and encodes back; every refused text is refused for its reason.
#[test]
fn the_lines_decode_as_recorded() {
    for (name, line) in lines() {
        let text = encode(&line).unwrap();
        assert_eq!(decode(&text), Ok(line), "{name}");
    }
    for (why, text) in refused() {
        assert_eq!(decode(&text).err(), Some(why), "{text:?}");
    }
}

/// The longest line there can be is a full `held` line, and one byte more is refused unread.
#[test]
fn the_longest_line_is_a_full_held() {
    let full = Line::Held(
        (0..1000u32)
            .map(|k| {
                let mut h = [0u8; 32];
                h[..4].copy_from_slice(&k.to_be_bytes());
                h
            })
            .collect(),
    );
    let text = encode(&full).unwrap();
    assert_eq!(text.len(), bramble_door::MAX_LINE);
    assert_eq!(text.len(), 67_010);
    assert_eq!(decode(&text), Ok(full));
    assert_eq!(decode(&format!("{text} ")), Err(LineError::TooLong));
}
