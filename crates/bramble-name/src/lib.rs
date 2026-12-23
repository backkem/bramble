//! The name a box gives itself for people to read ("Pixel 10a", "attic"), and the one rule for
//! its text, wherever it is typed, sent, kept or shown.
//!
//! **It is text nobody trusts.** The box says it of itself and nobody checks it: two boxes may
//! have one name, and a box may take another's. So a name is shown, beside the box's node id, and
//! is never what a box is found, addressed or let in by.
//!
//! **The rule** ([`Name::new`]). A name is 1 to [`MAX_CHARS`] characters, where a character is a
//! Unicode scalar value (Rust's `char`), so an accent or an emoji written with several of them
//! counts as several. A scalar value is at most 4 bytes of UTF-8, so a name is at most
//! [`MAX_BYTES`] bytes. It is not all white space, and holds none of:
//!
//! - a control character (C0, DEL, C1), a line or paragraph separator (U+2028, U+2029);
//! - a bidirectional control (U+061C, U+200E, U+200F, U+202A to U+202E, U+2066 to U+2069), which
//!   would reorder the words around it;
//! - an invisible character (U+00AD, U+200B to U+200D, U+2060, U+FEFF, the tags U+E0000 to
//!   U+E007F);
//! - `"` and `\`, so that no form it is written in needs an escape.
//!
//! What it may still hold can look like another name (letters of two scripts) or like words of the
//! program that shows it: a program shows it as text, quoted or apart from its own words.
//!
//! No name is not an empty name: there is no empty one, and whoever has none writes nothing.
//!
//! ```
//! use bramble_name::Name;
//!
//! assert_eq!(Name::new("Pixel 10a").unwrap().as_str(), "Pixel 10a");
//! assert!(Name::new("").is_none() && Name::new("  ").is_none());
//! assert!(Name::new("shed\u{202e}a01 lexiP").is_none(), "it would read backwards");
//! ```
#![no_std]
#![deny(missing_docs)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects
    )
)]

extern crate alloc;

use alloc::string::String;
use core::fmt;

/// The most characters (Unicode scalar values) in a name.
pub const MAX_CHARS: usize = 32;

/// The most bytes a name's UTF-8 has: [`MAX_CHARS`] scalar values of 4 bytes each.
pub const MAX_BYTES: usize = 128;

/// What [`Name::new`] takes, in words for the person who typed something else.
pub const RULE: &str = "plain text of 1 to 32 characters, without \" and \\";

/// A name that keeps the rule.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Name(String);

impl Name {
    /// The name `text`, if it keeps the rule. The text is taken as it is, or not at all.
    pub fn new(text: &str) -> Option<Self> {
        let ok = text.len() <= MAX_BYTES
            && (1..=MAX_CHARS).contains(&text.chars().count())
            && !text.chars().all(char::is_whitespace)
            && text.chars().all(may_be_shown);
        ok.then(|| Name(String::from(text)))
    }

    /// The name whose UTF-8 is `bytes`, if it is one.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        Self::new(core::str::from_utf8(bytes).ok()?)
    }

    /// The name's text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The name's UTF-8, at most [`MAX_BYTES`].
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

fn may_be_shown(c: char) -> bool {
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
}

impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Name({:?})", self.0)
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn what_a_name_is() {
        for good in [
            "a",
            "Pixel 10a",
            "de zolder",
            "Zoë’s 電話",
            "📱",
            "Chrome on Windows · shed",
        ] {
            let name = Name::new(good).unwrap();
            assert_eq!(name.as_str(), good);
            assert_eq!(Name::from_bytes(name.as_bytes()), Some(name));
        }
        for bad in [
            "",
            " ",
            " \u{3000} ",
            "a\nb",
            "a\u{7f}",
            "a\u{85}",
            "a\u{202e}b",
            "a\u{2066}b",
            "a\u{200b}b",
            "a\u{200d}b",
            "\u{feff}a",
            "a\u{e0041}",
            "a\u{2028}b",
            "say \"hi\"",
            "a\\b",
        ] {
            assert_eq!(Name::new(bad), None, "{bad:?}");
        }
        assert_eq!(Name::from_bytes(&[b'a', 0xff]), None);
    }

    #[test]
    fn the_bounds() {
        // The longest in characters is the longest in bytes when each takes four.
        let longest = "📱".repeat(MAX_CHARS);
        assert_eq!(longest.len(), MAX_BYTES);
        assert!(Name::new(&longest).is_some());
        assert!(Name::new(&"a".repeat(MAX_CHARS)).is_some());
        assert!(Name::new(&"a".repeat(MAX_CHARS + 1)).is_none());
    }

    proptest! {
        #[test]
        fn any_text_is_taken_whole_or_not_at_all(text in "\\PC{0,40}|.{0,40}") {
            match Name::new(&text) {
                Some(name) => {
                    prop_assert_eq!(name.as_str(), &text);
                    prop_assert!(name.as_bytes().len() <= MAX_BYTES);
                    prop_assert!(!text.chars().any(char::is_control));
                }
                None => prop_assert!(Name::from_bytes(text.as_bytes()).is_none()),
            }
        }

        #[test]
        fn any_bytes_are_answered(bytes in proptest::collection::vec(any::<u8>(), 0..200)) {
            let _ = Name::from_bytes(&bytes);
        }
    }
}
