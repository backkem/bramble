//! The join lines (decision 0090): golden vectors (`vectors/join.txt`, one line per row after a
//! name; `vectors/join-refused.txt`, one text per row after the reason `decode_join` gives) and
//! laws. To change the vectors on purpose, regenerate and review the diff:
//!
//! ```sh
//! BRAMBLE_REGENERATE_VECTORS=1 cargo test -p bramble-door --test join
//! ```

use bramble_door::{JoinLine, JoinLineError, MAX_ADMITTED, decode_join, encode_join};
use bramble_name::{MAX_CHARS, Name};
use proptest::prelude::*;

const NODE: [u8; 32] = [0x09; 32];
const ENTER: &str = "BRAMBLE-ADMISSION:AABABQ4ELATKEAJSARMC";
const MEET: &str = "meet BRAMBLE-SIGNALLER-ROOT:AHMR4CGGPLXJJBCD relay=https://siggy.example";

fn lines() -> Vec<(&'static str, JoinLine)> {
    vec![
        (
            "join-pixel",
            JoinLine::Join {
                node: NODE,
                name: "Pixel 10a".into(),
            },
        ),
        (
            "join-unicode",
            JoinLine::Join {
                node: [0xab; 32],
                name: "Téléphone de Zoë 📱".into(),
            },
        ),
        (
            "admitted",
            JoinLine::Admitted {
                enter: ENTER.into(),
                meet: MEET.into(),
            },
        ),
        ("declined", JoinLine::Declined),
    ]
}

fn refused() -> Vec<(JoinLineError, String)> {
    let node = "09".repeat(32);
    let join =
        |node: &str, name: &str| format!(r#"{{"join":{{"node":"{node}","name":"{name}"}}}}"#);
    vec![
        (JoinLineError::Shape, String::new()),
        (JoinLineError::Shape, r#"{"declined":false}"#.into()),
        (
            JoinLineError::Shape,
            r#"{"tab":{"id":"0a1b2c3d","keeper":true}}"#.into(),
        ),
        (
            JoinLineError::Shape,
            format!(r#"{{"join":{{"name":"a","node":"{node}"}}}}"#),
        ),
        (
            JoinLineError::Shape,
            format!(r#"{{"join":{{"node":"{node}", "name":"a"}}}}"#),
        ),
        (JoinLineError::Shape, format!("{} ", join(&node, "a"))),
        (JoinLineError::Shape, join(&node, r#"a"b"#)),
        (JoinLineError::Node, join(&"0A".repeat(32), "a")),
        (JoinLineError::Node, join(&"09".repeat(31), "a")),
        (JoinLineError::Name, join(&node, "")),
        (JoinLineError::Name, join(&node, &"x".repeat(MAX_CHARS + 1))),
        (JoinLineError::Name, join(&node, "a\u{7}")),
        (JoinLineError::Name, join(&node, "a\u{1b}[2J")),
        (JoinLineError::Name, join(&node, "a\u{85}")),
        (JoinLineError::Name, join(&node, "evil\u{202e}gnp.exe")),
        (JoinLineError::Name, join(&node, "a\u{2028}b")),
        (JoinLineError::Name, join(&node, r"a\u0041")),
        (JoinLineError::Name, join(&node, "   ")),
        (JoinLineError::Name, join(&node, "a\u{200b}b")),
        (JoinLineError::Name, join(&node, "a\u{feff}")),
        (JoinLineError::Name, join(&node, "a\u{e0041}")),
        (JoinLineError::Name, join(&node, "a\u{ad}b")),
        (JoinLineError::Name, join(&node, "7K2M 0QXR\u{2060}")),
        (
            JoinLineError::Text,
            format!(r#"{{"admitted":{{"enter":"","meet":"{MEET}"}}}}"#),
        ),
        (
            JoinLineError::Text,
            format!(r#"{{"admitted":{{"enter":"{ENTER}","meet":"a\tb"}}}}"#),
        ),
        (
            JoinLineError::Text,
            format!(
                r#"{{"admitted":{{"enter":"{}","meet":"{MEET}"}}}}"#,
                "A".repeat(MAX_ADMITTED + 1)
            ),
        ),
    ]
}

fn regenerate() -> bool {
    std::env::var_os("BRAMBLE_REGENERATE_VECTORS").is_some()
}

#[test]
fn the_vectors_hold() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
    let made: String = lines()
        .iter()
        .map(|(name, line)| format!("{name} {}\n", encode_join(line).unwrap()))
        .collect();
    let refused_made: String = refused()
        .iter()
        .map(|(why, text)| format!("{why:?} {}\n", text.escape_debug()))
        .collect();
    if regenerate() {
        std::fs::write(dir.join("join.txt"), &made).unwrap();
        std::fs::write(dir.join("join-refused.txt"), &refused_made).unwrap();
        return;
    }
    // Built into the test, so that it reads them under wasmtime too, where no directory is open.
    assert_eq!(
        include_str!("vectors/join.txt").replace("\r\n", "\n"),
        made,
        "vectors/join.txt"
    );
    assert_eq!(
        include_str!("vectors/join-refused.txt").replace("\r\n", "\n"),
        refused_made,
        "vectors/join-refused.txt"
    );
    for (name, line) in lines() {
        let text = encode_join(&line).unwrap();
        assert_eq!(decode_join(&text), Ok(line), "{name}");
    }
    for (why, text) in refused() {
        assert_eq!(decode_join(&text), Err(why), "{}", text.escape_debug());
        assert!(!why.to_string().contains("Pixel"));
    }
}

proptest! {
    /// Every join line a phone may say has one text, and it decodes back to it.
    #[test]
    fn a_join_line_round_trips(node in any::<[u8; 32]>(), name in "\\PC{1,32}") {
        let line = JoinLine::Join { node, name: name.clone() };
        match encode_join(&line) {
            Ok(text) => prop_assert_eq!(decode_join(&text), Ok(line)),
            Err(e) => {
                prop_assert_eq!(e, JoinLineError::Name);
                prop_assert!(Name::new(&name).is_none());
            }
        }
    }

    /// No string decodes but a canonical text: whatever decodes encodes back to itself; nothing
    /// panics; a name that decodes is plain text.
    #[test]
    fn only_the_canonical_text_decodes(text in "\\PC{0,200}", node in any::<[u8; 32]>(), name in "\\PC{0,40}") {
        for t in [text, format!(r#"{{"join":{{"node":"{}","name":"{name}"}}}}"#, hex(&node))] {
            if let Ok(line) = decode_join(&t) {
                prop_assert_eq!(encode_join(&line).unwrap(), t);
                if let JoinLine::Join { name, .. } = line {
                    prop_assert!(Name::new(&name).is_some());
                    prop_assert!(!name.chars().any(char::is_control));
                }
            }
        }
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
