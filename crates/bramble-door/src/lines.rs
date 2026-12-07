//! The owner lines: one JSON object per message on the owner channel, in one canonical text.
//!
//! The text of a line is exactly what the page's `JSON.stringify` writes for it: keys in the
//! order below, no white space, no escapes. A text is a line only if it is that text for some
//! value, so [`decode`] refuses anything else (other key orders, spaces, escapes, a number written
//! another way), saying why. Strings hold printable ASCII only, without `"` and `\`, so none needs
//! escaping.
//!
//! | Line | Text | Bounds |
//! |---|---|---|
//! | [`Line::Tab`] | `{"tab":{"id":"<name>","keeper":<true\|false>}}` | a name is 8 lower-case hex digits |
//! | [`Line::Roster`] | `{"roster":["<name>",…]}` | 1 to [`MAX_ROSTER`] names, none twice |
//! | [`Line::Want`] | `{"want":"invites","boxes":<n>}` | `n` from 0 to [`MAX_INVITES`], in decimal without leading zeros |
//! | [`Line::Mesh`] | `{"mesh":{"contact":"<text>","invites":["<text>",…]}}` | a contact of 1 to [`MAX_CONTACT`] characters; 0 to [`MAX_INVITES`] invites of 1 to [`MAX_INVITE`], none twice |
//! | [`Line::Held`] | `{"held":["<hash>",…]}` | 0 to [`MAX_HELD`] hashes of 64 lower-case hex digits, strictly ascending |
//!
//! The channel is the version: these lines are version 1 of [`OWNER_CHANNEL`], id 1. A later
//! version takes another channel, and a place ignores a line it cannot decode.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write as _};

/// A data channel of a link between two places: negotiated by both ends with this id and label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Channel {
    /// The negotiated stream id.
    pub id: u16,
    /// The label both ends give it.
    pub label: &'static str,
    /// Ordered and reliable (`true`), or unordered and never retransmitted (`false`).
    pub reliable: bool,
}

/// The signaller's own channel (its spec, §14): its session continues there after the handover.
pub const SIGNALING_CHANNEL: Channel = Channel {
    id: 0,
    label: "siggy-signaling",
    reliable: true,
};

/// The owner channel: the lines of this module, one a message, version 1.
pub const OWNER_CHANNEL: Channel = Channel {
    id: 1,
    label: "owner",
    reliable: true,
};

/// The fabric's frames, one a message, as a cable carries them: unordered, never retransmitted.
pub const FRAMES_CHANNEL: Channel = Channel {
    id: 2,
    label: "frames",
    reliable: false,
};

/// The most names in a roster.
pub const MAX_ROSTER: usize = 16;
/// The most invites asked for or given in one line.
pub const MAX_INVITES: usize = 8;
/// The most hashes in a `held` line.
pub const MAX_HELD: usize = 1_000;
/// The longest contact, in characters.
pub const MAX_CONTACT: usize = 256;
/// The longest invite, in characters.
pub const MAX_INVITE: usize = 4_096;
/// The longest line: a `held` line of [`MAX_HELD`] hashes, 67,010 characters.
pub const MAX_LINE: usize = HELD_OPEN.len() + MAX_HELD * 66 + (MAX_HELD - 1) + 2;

const TAB_OPEN: &str = r#"{"tab":{"id":"#;
const TAB_KEEPER: &str = r#","keeper":"#;
const ROSTER_OPEN: &str = r#"{"roster":["#;
const WANT_OPEN: &str = r#"{"want":"invites","boxes":"#;
const MESH_OPEN: &str = r#"{"mesh":{"contact":"#;
const MESH_INVITES: &str = r#","invites":["#;
const HELD_OPEN: &str = r#"{"held":["#;

/// A place's name at the door: 4 bytes, written as 8 lower-case hex digits, drawn at random when
/// the place starts (a tab at each load, a box at each start).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Name(pub [u8; 4]);

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

/// One owner line.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Line {
    /// The first line over a link: the sender's name, and whether it keeps the door.
    Tab {
        /// The sender's name.
        id: Name,
        /// It keeps the door.
        keeper: bool,
    },
    /// The keeper's roster: itself first, then each place in the order it came in.
    Roster(Vec<Name>),
    /// A place that joined asks the keeper for its contact, and for `boxes` invites (0 since
    /// decision 0064: its boxes are entered by the key).
    Want {
        /// How many invites it asks for.
        boxes: u8,
    },
    /// The keeper's answer: the contact of its reachable box, and the invites asked for.
    Mesh {
        /// The contact text (`<node id>@[<system address>]:<port> via <outer address>`), as
        /// the node takes it; this crate checks its characters only.
        contact: String,
        /// The invites, as their texts.
        invites: Vec<String>,
    },
    /// The objects the sender's boxes hold, by hash, ascending (decision 0062).
    Held(Vec<[u8; 32]>),
}

/// Why a text is not an owner line. The reasons name what is wrong and never repeat the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LineError {
    /// Longer than [`MAX_LINE`].
    TooLong,
    /// Not one of the five lines' texts: another key, order, spacing or value type.
    Shape,
    /// A name that is not 8 lower-case hex digits.
    Name,
    /// A hash that is not 64 lower-case hex digits.
    Hash,
    /// A number written otherwise than in decimal without leading zeros, or above its bound.
    Number,
    /// A contact or invite that is empty, too long, or holds a character other than printable
    /// ASCII without `"` and `\`.
    Text,
    /// More items than the line's bound, or an empty roster.
    Count,
    /// An item given twice.
    Repeated,
    /// `held`'s hashes not in ascending order.
    Order,
}

impl fmt::Display for LineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLong => "longer than any owner line",
            Self::Shape => "not the text of an owner line",
            Self::Name => "a name is not 8 lower-case hex digits",
            Self::Hash => "a hash is not 64 lower-case hex digits",
            Self::Number => "a number is not in its one form or is out of bounds",
            Self::Text => "a contact or invite is empty, too long or holds a character it may not",
            Self::Count => "too many items, or none where one is needed",
            Self::Repeated => "an item is given twice",
            Self::Order => "the hashes are not in ascending order",
        })
    }
}

impl core::error::Error for LineError {}

/// The text of `line`, or why it has none: a value out of its bounds (the same reasons
/// [`decode`] gives).
pub fn encode(line: &Line) -> Result<String, LineError> {
    check(line)?;
    let mut s = String::new();
    // Writing to a `String` cannot fail.
    let _ = match line {
        Line::Tab { id, keeper } => write!(s, "{TAB_OPEN}\"{id}\"{TAB_KEEPER}{keeper}}}}}"),
        Line::Roster(names) => {
            s.push_str(ROSTER_OPEN);
            list(&mut s, names.iter().map(|n| alloc::format!("{n}")));
            s.push_str("]}");
            Ok(())
        }
        Line::Want { boxes } => write!(s, "{WANT_OPEN}{boxes}}}"),
        Line::Mesh { contact, invites } => {
            let _ = write!(s, "{MESH_OPEN}\"{contact}\"{MESH_INVITES}");
            list(&mut s, invites.iter().cloned());
            s.push_str("]}}");
            Ok(())
        }
        Line::Held(hashes) => {
            s.push_str(HELD_OPEN);
            list(&mut s, hashes.iter().map(hex32));
            s.push_str("]}");
            Ok(())
        }
    };
    Ok(s)
}

/// The line a text is, or why it is none. Takes exactly what [`encode`] writes.
pub fn decode(text: &str) -> Result<Line, LineError> {
    if text.len() > MAX_LINE {
        return Err(LineError::TooLong);
    }
    let mut c = Cursor(text);
    let line = if c.lit(TAB_OPEN) {
        let id = name(c.quoted()?)?;
        c.need(TAB_KEEPER)?;
        let keeper = if c.lit("true") {
            true
        } else if c.lit("false") {
            false
        } else {
            return Err(LineError::Shape);
        };
        c.need("}}")?;
        Line::Tab { id, keeper }
    } else if c.lit(ROSTER_OPEN) {
        let names = c.list(MAX_ROSTER, name)?;
        c.need("}")?;
        Line::Roster(names)
    } else if c.lit(WANT_OPEN) {
        let boxes = c.number()?;
        c.need("}")?;
        Line::Want { boxes }
    } else if c.lit(MESH_OPEN) {
        let contact = text_of(c.quoted()?, MAX_CONTACT)?;
        c.need(MESH_INVITES)?;
        let invites = c.list(MAX_INVITES, |t| text_of(t, MAX_INVITE))?;
        c.need("}}")?;
        Line::Mesh { contact, invites }
    } else if c.lit(HELD_OPEN) {
        let hashes = c.list(MAX_HELD, hash)?;
        c.need("}")?;
        Line::Held(hashes)
    } else {
        return Err(LineError::Shape);
    };
    if !c.0.is_empty() {
        return Err(LineError::Shape);
    }
    check(&line)?;
    Ok(line)
}

/// The bounds and rules a value must keep to have a text.
fn check(line: &Line) -> Result<(), LineError> {
    match line {
        Line::Tab { .. } => Ok(()),
        Line::Roster(names) => {
            if names.is_empty() || names.len() > MAX_ROSTER {
                return Err(LineError::Count);
            }
            distinct(names)
        }
        Line::Want { boxes } => {
            if usize::from(*boxes) > MAX_INVITES {
                Err(LineError::Number)
            } else {
                Ok(())
            }
        }
        Line::Mesh { contact, invites } => {
            text_of(contact, MAX_CONTACT)?;
            if invites.len() > MAX_INVITES {
                return Err(LineError::Count);
            }
            for i in invites {
                text_of(i, MAX_INVITE)?;
            }
            distinct(invites)
        }
        Line::Held(hashes) => {
            if hashes.len() > MAX_HELD {
                return Err(LineError::Count);
            }
            for pair in hashes.windows(2) {
                if let [a, b] = pair {
                    if a == b {
                        return Err(LineError::Repeated);
                    }
                    if a > b {
                        return Err(LineError::Order);
                    }
                }
            }
            Ok(())
        }
    }
}

fn distinct<T: Ord>(items: &[T]) -> Result<(), LineError> {
    let mut seen: Vec<&T> = items.iter().collect();
    seen.sort();
    if seen.windows(2).any(|w| matches!(w, [a, b] if a == b)) {
        Err(LineError::Repeated)
    } else {
        Ok(())
    }
}

/// `"a","b",…`: items, each quoted, comma-separated.
fn list(s: &mut String, items: impl Iterator<Item = String>) {
    for (k, item) in items.enumerate() {
        if k > 0 {
            s.push(',');
        }
        s.push('"');
        s.push_str(&item);
        s.push('"');
    }
}

fn hex32(h: &[u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for b in h {
        let _ = write!(s, "{b:02x}");
    }
    s
}

fn nibble(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    }
}

/// Lower-case hex of exactly `N` bytes.
fn hex_bytes<const N: usize>(t: &str) -> Option<[u8; N]> {
    let b = t.as_bytes();
    if b.len() != 2 * N {
        return None;
    }
    let mut out = [0u8; N];
    let (pairs, _) = b.as_chunks::<2>();
    for (o, [hi, lo]) in out.iter_mut().zip(pairs) {
        *o = (nibble(*hi)? << 4) | nibble(*lo)?;
    }
    Some(out)
}

fn name(t: &str) -> Result<Name, LineError> {
    hex_bytes::<4>(t).map(Name).ok_or(LineError::Name)
}

fn hash(t: &str) -> Result<[u8; 32], LineError> {
    hex_bytes::<32>(t).ok_or(LineError::Hash)
}

/// A contact's or invite's text: 1 to `max` characters of printable ASCII without `"` and `\`.
fn text_of(t: &str, max: usize) -> Result<String, LineError> {
    let ok = !t.is_empty()
        && t.len() <= max
        && t.bytes()
            .all(|b| (0x20..=0x7e).contains(&b) && b != b'"' && b != b'\\');
    if ok {
        Ok(String::from(t))
    } else {
        Err(LineError::Text)
    }
}

/// What is left of the text being decoded.
struct Cursor<'a>(&'a str);

impl<'a> Cursor<'a> {
    /// Takes `l` if the rest starts with it.
    fn lit(&mut self, l: &str) -> bool {
        match self.0.strip_prefix(l) {
            Some(rest) => {
                self.0 = rest;
                true
            }
            None => false,
        }
    }

    fn need(&mut self, l: &str) -> Result<(), LineError> {
        if self.lit(l) {
            Ok(())
        } else {
            Err(LineError::Shape)
        }
    }

    /// A string: `"`, everything up to the next `"`, and that `"`. What is inside is checked by
    /// the caller; a `\` inside is no escape here, so a text holding one is refused there.
    fn quoted(&mut self) -> Result<&'a str, LineError> {
        self.need("\"")?;
        let end = self.0.find('"').ok_or(LineError::Shape)?;
        let (inside, rest) = self.0.split_at(end);
        self.0 = rest.get(1..).unwrap_or_default();
        Ok(inside)
    }

    /// `"a","b",…]`: at most `max` items, each read by `item`.
    fn list<T>(
        &mut self,
        max: usize,
        item: impl Fn(&str) -> Result<T, LineError>,
    ) -> Result<Vec<T>, LineError> {
        let mut out = Vec::new();
        if self.lit("]") {
            return Ok(out);
        }
        loop {
            if out.len() == max {
                return Err(LineError::Count);
            }
            out.push(item(self.quoted()?)?);
            if self.lit("]") {
                return Ok(out);
            }
            self.need(",")?;
        }
    }

    /// A number from 0 to [`MAX_INVITES`], in decimal without leading zeros.
    fn number(&mut self) -> Result<u8, LineError> {
        let digits = self
            .0
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(self.0.len());
        let (d, rest) = self.0.split_at(digits);
        if d.is_empty() || (d.len() > 1 && d.starts_with('0')) || d.len() > 3 {
            return Err(LineError::Number);
        }
        let n = d.bytes().fold(0u16, |n, b| n * 10 + u16::from(b - b'0'));
        if usize::from(n) > MAX_INVITES {
            return Err(LineError::Number);
        }
        self.0 = rest;
        u8::try_from(n).map_err(|_| LineError::Number)
    }
}
