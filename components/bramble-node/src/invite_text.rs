//! An invite as text, for an owner to carry: pasted, typed into `join`, or shown as a QR code.
//!
//! ```text
//!  BRAMBLE-INVITE:<the invite's bytes in base32>
//! ```
//!
//! Base32 is RFC 4648's alphabet (`A`–`Z`, `2`–`7`), upper case, without padding. Every
//! character of the text is in a QR code's alphanumeric mode (upper case letters, digits, `-`
//! and `:`), which packs 5.5 bits per character, so a code stays small: an invite is 145 bytes,
//! 232 characters of base32, 247 with the prefix. The bytes are the invite's own encoding,
//! which is versioned and signed; the text adds no version of its own.
//!
//! The text is canonical: each invite has exactly one, and [`decode`] accepts nothing else (no
//! lower case, no padding, no spaces inside, no stray bits in the last character). A typo
//! almost always fails to decode or to verify, since the invite carries its issuer's signature.

use std::fmt;

use bramble_membership::Invite;

/// What every invite's text starts with.
pub const PREFIX: &str = "BRAMBLE-INVITE:";

/// The longest text [`decode`] reads; anything longer is refused before decoding.
pub const MAX_TEXT: usize = 512;

const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// The text of `invite`.
pub fn encode(invite: &Invite) -> String {
    let mut text = String::from(PREFIX);
    text.push_str(&base32(invite.as_bytes()));
    text
}

/// The invite a text names. Fails unless the text is exactly what [`encode`] writes for a
/// valid invite.
pub fn decode(text: &str) -> Result<Invite, InviteTextError> {
    if text.len() > MAX_TEXT {
        return Err(InviteTextError::TooLong);
    }
    let body = text
        .strip_prefix(PREFIX)
        .ok_or(InviteTextError::NotAnInvite)?;
    let bytes = unbase32(body).ok_or(InviteTextError::BadCharacters)?;
    Invite::decode(&bytes).map_err(|e| InviteTextError::BadInvite(e.to_string()))
}

/// Why a text is not an invite.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum InviteTextError {
    /// Longer than [`MAX_TEXT`].
    TooLong,
    /// It does not start with [`PREFIX`].
    NotAnInvite,
    /// The part after the prefix is not canonical base32.
    BadCharacters,
    /// The bytes are not a valid, correctly signed invite.
    BadInvite(String),
}

impl fmt::Display for InviteTextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "longer than {MAX_TEXT} characters"),
            Self::NotAnInvite => write!(f, "does not start with {PREFIX}"),
            Self::BadCharacters => f.write_str("not canonical base32 after the prefix"),
            Self::BadInvite(why) => write!(f, "not a valid invite: {why}"),
        }
    }
}

impl std::error::Error for InviteTextError {}

/// RFC 4648 base32, upper case, no padding.
pub(crate) fn base32(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let (mut acc, mut bits) = (0u16, 0u32);
    for &b in bytes {
        acc = (acc << 8) | u16::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(ALPHABET[usize::from((acc >> bits) & 31)]));
        }
        acc &= (1 << bits) - 1;
    }
    if bits > 0 {
        out.push(char::from(ALPHABET[usize::from((acc << (5 - bits)) & 31)]));
    }
    out
}

/// The inverse of [`base32`]; `None` for anything it would not write.
pub(crate) fn unbase32(text: &str) -> Option<Vec<u8>> {
    // A final group of 1, 3 or 6 characters cannot come from whole bytes.
    if matches!(text.len() % 8, 1 | 3 | 6) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() * 5 / 8);
    let (mut acc, mut bits) = (0u16, 0u32);
    for c in text.bytes() {
        let value = ALPHABET.iter().position(|&a| a == c)?;
        acc = (acc << 5) | u16::try_from(value).ok()?;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((acc >> bits) & 0xff).ok()?);
            acc &= (1 << bits) - 1;
        }
    }
    // The bits left over are padding, and must be zero.
    (acc == 0).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bramble_membership::{GrantSet, SecretKey};
    use proptest::prelude::*;

    fn an_invite() -> Invite {
        let key = SecretKey::from_bytes(&[1; 32]);
        GrantSet::claim(&key, [7; 32])
            .invite(&key, [9; 16])
            .unwrap()
    }

    #[test]
    fn an_invite_as_text() {
        let invite = an_invite();
        let text = encode(&invite);
        assert_eq!(text.len(), PREFIX.len() + 232);
        // The version byte, 1, opens with five zero bits.
        assert!(text.starts_with("BRAMBLE-INVITE:A"), "{text}");
        assert!(
            text.bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-' || b == b':')
        );
        assert_eq!(decode(&text), Ok(invite));
    }

    #[test]
    fn rfc_4648_vectors() {
        for (bytes, text) in [
            (&b""[..], ""),
            (b"f", "MY"),
            (b"fo", "MZXQ"),
            (b"foo", "MZXW6"),
            (b"foob", "MZXW6YQ"),
            (b"fooba", "MZXW6YTB"),
            (b"foobar", "MZXW6YTBOI"),
        ] {
            assert_eq!(base32(bytes), text);
            assert_eq!(unbase32(text).as_deref(), Some(bytes));
        }
    }

    #[test]
    fn only_the_canonical_text_decodes() {
        let text = encode(&an_invite());
        let lower = format!("{PREFIX}{}", text[PREFIX.len()..].to_ascii_lowercase());
        let mut flipped = text.clone().into_bytes();
        let last = flipped.len() - 10;
        flipped[last] = if flipped[last] == b'A' { b'B' } else { b'A' };
        let flipped = String::from_utf8(flipped).unwrap();
        for (bad, why) in [
            (lower, InviteTextError::BadCharacters),
            (format!("{text}="), InviteTextError::BadCharacters),
            (format!(" {text}"), InviteTextError::NotAnInvite),
            (
                text[PREFIX.len()..].to_owned(),
                InviteTextError::NotAnInvite,
            ),
            ("x".repeat(MAX_TEXT + 1), InviteTextError::TooLong),
        ] {
            assert_eq!(decode(&bad), Err(why), "{bad}");
        }
        assert!(matches!(
            decode(&flipped),
            Err(InviteTextError::BadInvite(_))
        ));
        // Stray bits in the last character: "MZ" would carry a set padding bit.
        assert_eq!(unbase32("MZ"), None);
        assert_eq!(unbase32("MZX"), None);
    }

    proptest! {
        #[test]
        fn base32_round_trips(bytes in proptest::collection::vec(any::<u8>(), 0..200)) {
            prop_assert_eq!(unbase32(&base32(&bytes)), Some(bytes));
        }

        #[test]
        fn decoding_is_canonical_and_never_panics(text in "[A-Z2-7=a-z ]{0,40}") {
            if let Some(bytes) = unbase32(&text) {
                prop_assert_eq!(base32(&bytes), text);
            }
        }
    }
}
