//! A note and its bytes: what is stored under a note's key, version 1.
//!
//! ```text
//!  note = version (u8, 1)
//!       · at (u64, big-endian): when the note was written, in ms since the Unix epoch, by the
//!                               clock of the replica that took it
//!       · site length (u8, 0 to 63) · site (a site label, or nothing: the box states none)
//!       · text length (u16, big-endian, 1 to 500) · text (UTF-8)
//! ```
//!
//! **Canonical.** Every [`Note`] has exactly one encoding, and [`Note::decode`] refuses every
//! other byte string: another version, a length that runs past the end, trailing bytes, a site
//! that is not a site label, a text that is empty, longer than [`MAX_TEXT`], not UTF-8, or that
//! holds a control character other than the line feed, or starts or ends with white space.
//! The golden vectors are in the tests below.
//!
//! **A site label** is what a box states in its node facts (decision 0026): a DNS label, 1 to 63
//! bytes of `a-z`, `0-9` and `-`, not starting or ending with `-`.
//!
//! **A note's id** is chosen by whoever adds it (the page: a random UUID), so that sending the
//! same note again names the same key ([`is_id`]). It is not part of the bytes: it is the key.

use std::fmt;

/// The only version this crate writes and reads.
pub const VERSION: u8 = 1;
/// The most bytes of a note's text.
pub const MAX_TEXT: usize = 500;
/// The most bytes of a site label.
pub const MAX_SITE: usize = 63;
/// The most bytes of an encoded note.
pub const MAX_NOTE: usize = 1 + 8 + 1 + MAX_SITE + 2 + MAX_TEXT;
/// The fewest bytes of a note's id.
pub const MIN_ID: usize = 8;
/// The most bytes of a note's id.
pub const MAX_ID: usize = 64;
/// The content type a note is stored with.
pub const CONTENT_TYPE: &str = "application/vnd.bramble.note";

/// One note: what was written, where and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    at: u64,
    site: Option<String>,
    text: String,
}

/// Why bytes are not a note, or a note cannot be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Invalid {
    /// Not version 1.
    Version,
    /// The bytes end before the note does.
    Short,
    /// Bytes after the note.
    Trailing,
    /// The site is not a site label.
    Site,
    /// The text breaks a rule (empty, too long, not UTF-8, a control character, white space at
    /// an end).
    Text(&'static str),
}

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Invalid::Version => f.write_str("not a note of version 1"),
            Invalid::Short => f.write_str("the bytes end before the note does"),
            Invalid::Trailing => f.write_str("bytes after the note"),
            Invalid::Site => f.write_str("the site is not a site label"),
            Invalid::Text(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Invalid {}

impl Note {
    /// A note, if `site` (when given) is a site label and `text` keeps the rules.
    pub fn new(at: u64, site: Option<&str>, text: &str) -> Result<Note, Invalid> {
        if let Some(s) = site
            && !is_site(s)
        {
            return Err(Invalid::Site);
        }
        check_text(text)?;
        Ok(Note {
            at,
            site: site.map(str::to_owned),
            text: text.to_owned(),
        })
    }

    /// When it was written, in ms since the Unix epoch.
    pub fn at(&self) -> u64 {
        self.at
    }

    /// The site label of the box that took it, if that box states one.
    pub fn site(&self) -> Option<&str> {
        self.site.as_deref()
    }

    /// What it says.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Its bytes.
    pub fn encode(&self) -> Vec<u8> {
        let site = self.site.as_deref().unwrap_or_default().as_bytes();
        let text = self.text.as_bytes();
        let mut out = Vec::with_capacity(1 + 8 + 1 + site.len() + 2 + text.len());
        out.push(VERSION);
        out.extend_from_slice(&self.at.to_be_bytes());
        // Both lengths are bounded by the rules `new` and `decode` keep.
        out.push(u8::try_from(site.len()).unwrap_or(u8::MAX));
        out.extend_from_slice(site);
        out.extend_from_slice(&u16::try_from(text.len()).unwrap_or(u16::MAX).to_be_bytes());
        out.extend_from_slice(text);
        out
    }

    /// The note these bytes are, or why they are not one. Never panics.
    pub fn decode(bytes: &[u8]) -> Result<Note, Invalid> {
        let (&version, rest) = bytes.split_first().ok_or(Invalid::Short)?;
        if version != VERSION {
            return Err(Invalid::Version);
        }
        let (at, rest) = rest.split_first_chunk::<8>().ok_or(Invalid::Short)?;
        let (&site_len, rest) = rest.split_first().ok_or(Invalid::Short)?;
        let (site, rest) = rest
            .split_at_checked(usize::from(site_len))
            .ok_or(Invalid::Short)?;
        let (text_len, rest) = rest.split_first_chunk::<2>().ok_or(Invalid::Short)?;
        let (text, rest) = rest
            .split_at_checked(usize::from(u16::from_be_bytes(*text_len)))
            .ok_or(Invalid::Short)?;
        if !rest.is_empty() {
            return Err(Invalid::Trailing);
        }
        let site = match site {
            [] => None,
            s => Some(
                std::str::from_utf8(s)
                    .ok()
                    .filter(|s| is_site(s))
                    .ok_or(Invalid::Site)?,
            ),
        };
        let text = std::str::from_utf8(text).map_err(|_| Invalid::Text("the text is not UTF-8"))?;
        Note::new(u64::from_be_bytes(*at), site, text)
    }
}

/// Whether `s` is a site label: 1 to 63 bytes of `a-z`, `0-9` and `-`, not starting or ending
/// with `-`.
pub fn is_site(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=MAX_SITE).contains(&b.len())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
}

/// Whether `s` is a note's id: 8 to 64 bytes of `a-z`, `0-9` and `-`, not starting or ending
/// with `-` (a UUID in lower case is one).
pub fn is_id(s: &str) -> bool {
    let b = s.as_bytes();
    (MIN_ID..=MAX_ID).contains(&b.len())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
}

/// Whether `text` keeps the rules of a note's text: 1 to [`MAX_TEXT`] bytes, no control
/// character but the line feed, no white space at either end.
pub fn check_text(text: &str) -> Result<(), Invalid> {
    if text.is_empty() {
        return Err(Invalid::Text("the text is empty"));
    }
    if text.len() > MAX_TEXT {
        return Err(Invalid::Text("the text is longer than 500 bytes"));
    }
    if text.chars().any(|c| c.is_control() && c != '\n') {
        return Err(Invalid::Text("the text holds a control character"));
    }
    if text.trim() != text {
        return Err(Invalid::Text("the text starts or ends with white space"));
    }
    Ok(())
}

/// What a visitor sent, as a note's text: UTF-8, with `\r\n` and `\r` taken as line feeds and the
/// white space at both ends dropped, then held to the rules ([`check_text`]).
pub fn text_from(bytes: &[u8]) -> Result<String, Invalid> {
    let text = std::str::from_utf8(bytes).map_err(|_| Invalid::Text("the text is not UTF-8"))?;
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.trim().to_owned();
    check_text(&text)?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The golden vectors: a note with a site, one without, and the longest one.
    #[test]
    fn golden_vectors() {
        let n = Note::new(1_767_225_600_123, Some("cabin"), "Milk\nbread").unwrap();
        let want: Vec<u8> = [
            &[1][..],
            &[0, 0, 0x01, 0x9b, 0x76, 0xda, 0xa8, 0x7b],
            &[5],
            b"cabin",
            &[0, 10],
            b"Milk\nbread",
        ]
        .concat();
        assert_eq!(n.encode(), want);
        assert_eq!(Note::decode(&want), Ok(n));
        let n = Note::new(0, None, "é").unwrap();
        assert_eq!(
            n.encode(),
            vec![1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0xc3, 0xa9]
        );
        let long = Note::new(u64::MAX, Some(&"a".repeat(63)), &"x".repeat(500)).unwrap();
        assert_eq!(long.encode().len(), MAX_NOTE);
    }

    #[test]
    fn every_other_byte_string_is_refused() {
        let good = Note::new(7, Some("home"), "hi").unwrap().encode();
        let mut v2 = good.clone();
        v2[0] = 2;
        assert_eq!(Note::decode(&v2), Err(Invalid::Version));
        assert_eq!(Note::decode(&[]), Err(Invalid::Short));
        assert_eq!(Note::decode(&good[..good.len() - 1]), Err(Invalid::Short));
        let mut more = good.clone();
        more.push(0);
        assert_eq!(Note::decode(&more), Err(Invalid::Trailing));
        let mut site = good.clone();
        site[10] = b'H';
        assert_eq!(Note::decode(&site), Err(Invalid::Site));
        for bad in ["", " hi", "hi\n", "a\tb", "a\u{7f}b", "a\u{85}b"] {
            assert!(Note::new(1, None, bad).is_err(), "{bad:?}");
        }
        assert!(Note::new(1, Some("-home"), "hi").is_err());
        assert!(Note::new(1, Some(""), "hi").is_err());
        assert!(Note::new(1, None, &"x".repeat(501)).is_err());
    }

    #[test]
    fn what_a_visitor_sends_becomes_a_text() {
        assert_eq!(
            text_from(b"  Milk\r\nbread \n").as_deref(),
            Ok("Milk\nbread")
        );
        assert_eq!(text_from(b"a\rb").as_deref(), Ok("a\nb"));
        assert!(text_from(b" \n ").is_err());
        assert!(text_from(&[0xff]).is_err());
        assert!(text_from(b"a\x00b").is_err());
        assert!(is_id("6f1c2e8a-3b1d-4c55-9e2a-1f0b9c3d7e21"));
        for bad in [
            "short",
            "UPPER-CASE-ID",
            "-starts-badly",
            "has space x",
            "a/b/c/d/e",
        ] {
            assert!(!is_id(bad), "{bad}");
        }
    }

    fn site() -> impl Strategy<Value = Option<String>> {
        prop::option::of("[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?")
    }

    fn text() -> impl Strategy<Value = String> {
        "[^\\p{Cc}]{0,200}"
            .prop_map(|s| s.replace(['\r'], ""))
            .prop_filter_map("a text", |s| {
                let t = s.trim().to_owned();
                (!t.is_empty() && t.len() <= MAX_TEXT).then_some(t)
            })
    }

    proptest! {
        /// Every note reads back from its bytes as itself.
        #[test]
        fn a_note_round_trips(at in any::<u64>(), site in site(), text in text()) {
            let n = Note::new(at, site.as_deref(), &text).unwrap();
            let bytes = n.encode();
            prop_assert!(bytes.len() <= MAX_NOTE);
            prop_assert_eq!(Note::decode(&bytes), Ok(n));
        }

        /// No bytes make decoding panic, and whatever decodes is canonical: it encodes to
        /// exactly the bytes it came from.
        #[test]
        fn any_bytes_decode_canonically_or_not_at_all(
            bytes in prop::collection::vec(any::<u8>(), 0..700),
        ) {
            if let Ok(n) = Note::decode(&bytes) {
                prop_assert_eq!(n.encode(), bytes);
            }
        }

        /// Any change to a note's bytes (a byte flipped, cut or added) reads as another note or
        /// as none: never as the same note.
        #[test]
        fn a_changed_byte_is_never_the_same_note(
            at in any::<u64>(), site in site(), text in text(), i in any::<prop::sample::Index>(),
            flip in 1u8..,
        ) {
            let n = Note::new(at, site.as_deref(), &text).unwrap();
            let mut bytes = n.encode();
            let k = i.index(bytes.len());
            bytes[k] ^= flip;
            prop_assert_ne!(Note::decode(&bytes), Ok(n.clone()));
            let mut cut = n.encode();
            cut.truncate(k);
            prop_assert!(Note::decode(&cut).is_err());
        }

        /// What a visitor sends either becomes a text that keeps the rules, or is refused.
        #[test]
        fn any_input_is_a_text_or_refused(bytes in prop::collection::vec(any::<u8>(), 0..600)) {
            if let Ok(t) = text_from(&bytes) {
                prop_assert!(check_text(&t).is_ok());
            }
        }
    }
}
