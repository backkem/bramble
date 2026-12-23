//! The join lines (decision 0090): what a phone and the place that keeps its join room say over
//! the owner channel of their one link, apart from the door's lines, which no join link carries.
//!
//! | Line | Text | Said by |
//! |---|---|---|
//! | [`JoinLine::Join`] | `{"join":{"node":"<64 hex>","name":"<name>"}}` | the phone, once its short code has appeared |
//! | [`JoinLine::Admitted`] | `{"admitted":{"enter":"<admission>","meet":"<meeting line>"}}` | the keeper, on the owner's yes |
//! | [`JoinLine::Declined`] | `{"declined":true}` | the keeper, on the owner's no |
//!
//! As the door's lines, each text is exactly what the page's `JSON.stringify` writes for it, and
//! [`decode_join`] takes nothing else. No string needs an escape: a node is 64 lower-case hex
//! digits; the admission and the meeting line are printable ASCII without `"` and `\`; a name is
//! the phone's words for itself, untrusted text a person reads on the owner's screen
//! ([`name_ok`]).

use alloc::string::{String, ToString as _};
use core::fmt::{self, Write as _};

/// The most characters (Unicode scalar values) in a phone's name.
pub const MAX_NAME: usize = 32;
/// The longest admission or meeting line a line carries, in characters.
pub const MAX_ADMITTED: usize = 4_096;

const JOIN_OPEN: &str = r#"{"join":{"node":""#;
const JOIN_NAME: &str = r#""name":""#;
const ADMITTED_OPEN: &str = r#"{"admitted":{"enter":""#;
const ADMITTED_MEET: &str = r#""meet":""#;
const CLOSE_TWO: &str = r#""}}"#;
const DECLINED: &str = r#"{"declined":true}"#;

/// One join line.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum JoinLine {
    /// The phone's node and its name, untrusted.
    Join {
        /// The node's id.
        node: [u8; 32],
        /// The name the phone gives itself ([`name_ok`]).
        name: String,
    },
    /// The owner said yes: the node's admission and the meeting line, as `brambled admit
    /// --meet` prints them.
    Admitted {
        /// The admission's text.
        enter: String,
        /// The meeting line.
        meet: String,
    },
    /// The owner said no.
    Declined,
}

/// Why a text is not a join line. The reasons never repeat the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum JoinLineError {
    /// Not one of the three lines' texts.
    Shape,
    /// A node that is not 64 lower-case hex digits.
    Node,
    /// A name that is empty, longer than [`MAX_NAME`], or not plain text ([`name_ok`]).
    Name,
    /// An admission or meeting line that is empty, too long, or holds a character other than
    /// printable ASCII without `"` and `\`.
    Text,
}

impl fmt::Display for JoinLineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Shape => "it is not a join line",
            Self::Node => "its node is not 64 lower-case hex digits",
            Self::Name => "the phone's name is not plain text of 1 to 32 characters",
            Self::Text => "its admission or meeting line is not printable text",
        })
    }
}

impl core::error::Error for JoinLineError {}

/// Whether `name` may be shown as a phone's name, after the owner's yes (decision 0090): 1 to
/// [`MAX_NAME`] characters, not all white space, none a control character (C0, DEL, C1), a
/// bidirectional control (U+061C, U+200E, U+200F, U+202A to U+202E, U+2066 to U+2069), a line or
/// paragraph separator (U+2028, U+2029), an invisible character (U+00AD, U+200B to U+200D,
/// U+2060, U+FEFF, the tags U+E0000 to U+E007F), `"` or `\`.
pub fn name_ok(name: &str) -> bool {
    let n = name.chars().count();
    (1..=MAX_NAME).contains(&n)
        && !name.chars().all(char::is_whitespace)
        && name.chars().all(|c| {
            !c.is_control()
                && !matches!(
                    c,
                    '"' | '\\'
                        | '\u{061c}'
                        | '\u{200e}'
                        | '\u{200f}'
                        | '\u{202a}'..='\u{202e}'
                        | '\u{2066}'..='\u{2069}'
                        | '\u{2028}'
                        | '\u{2029}'
                        | '\u{00ad}'
                        | '\u{200b}'..='\u{200d}'
                        | '\u{2060}'
                        | '\u{feff}'
                        | '\u{e0000}'..='\u{e007f}'
                )
        })
}

fn text_ok(t: &str) -> bool {
    !t.is_empty()
        && t.len() <= MAX_ADMITTED
        && t.bytes()
            .all(|b| (0x20..0x7f).contains(&b) && b != b'"' && b != b'\\')
}

/// The text of `line`, or why it has none (the reasons [`decode_join`] gives).
pub fn encode_join(line: &JoinLine) -> Result<String, JoinLineError> {
    let mut s = String::new();
    match line {
        JoinLine::Join { node, name } => {
            if !name_ok(name) {
                return Err(JoinLineError::Name);
            }
            s.push_str(JOIN_OPEN);
            for b in node {
                // Writing to a `String` cannot fail.
                let _ = write!(s, "{b:02x}");
            }
            s.push_str("\",");
            s.push_str(JOIN_NAME);
            s.push_str(name);
            s.push_str(CLOSE_TWO);
        }
        JoinLine::Admitted { enter, meet } => {
            if !text_ok(enter) || !text_ok(meet) {
                return Err(JoinLineError::Text);
            }
            s.push_str(ADMITTED_OPEN);
            s.push_str(enter);
            s.push_str("\",");
            s.push_str(ADMITTED_MEET);
            s.push_str(meet);
            s.push_str(CLOSE_TWO);
        }
        JoinLine::Declined => s.push_str(DECLINED),
    }
    Ok(s)
}

/// The join line a text is, or why it is none. Takes exactly what [`encode_join`] writes.
pub fn decode_join(text: &str) -> Result<JoinLine, JoinLineError> {
    if text.len() > 2 * MAX_ADMITTED + 64 {
        return Err(JoinLineError::Shape);
    }
    if text == DECLINED {
        return Ok(JoinLine::Declined);
    }
    // Each string ends at the first `"`: none holds one, so none needs an escape.
    let two = |rest: &str, second: &str| -> Result<(String, String), JoinLineError> {
        let (a, rest) = rest.split_once('"').ok_or(JoinLineError::Shape)?;
        let rest = rest
            .strip_prefix(',')
            .and_then(|r| r.strip_prefix(second))
            .ok_or(JoinLineError::Shape)?;
        let b = rest.strip_suffix(CLOSE_TWO).ok_or(JoinLineError::Shape)?;
        if b.contains('"') {
            return Err(JoinLineError::Shape);
        }
        Ok((a.to_string(), b.to_string()))
    };
    if let Some(rest) = text.strip_prefix(JOIN_OPEN) {
        let (node, name) = two(rest, JOIN_NAME)?;
        let node = hex32(&node).ok_or(JoinLineError::Node)?;
        if !name_ok(&name) {
            return Err(JoinLineError::Name);
        }
        return Ok(JoinLine::Join { node, name });
    }
    if let Some(rest) = text.strip_prefix(ADMITTED_OPEN) {
        let (enter, meet) = two(rest, ADMITTED_MEET)?;
        if !text_ok(&enter) || !text_ok(&meet) {
            return Err(JoinLineError::Text);
        }
        return Ok(JoinLine::Admitted { enter, meet });
    }
    Err(JoinLineError::Shape)
}

fn hex32(t: &str) -> Option<[u8; 32]> {
    let b = t.as_bytes();
    if b.len() != 64 {
        return None;
    }
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = (digit(*b.get(2 * i)?)? << 4) | digit(*b.get(2 * i + 1)?)?;
    }
    Some(out)
}
