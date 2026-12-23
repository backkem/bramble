//! The join code (decision 0090): the text a QR code carries for a phone to join. It holds a room
//! for one meeting, the owner it is of, and the relay the room is at; nothing that lasts.
//!
//! ```text
//!  BRAMBLE-JOIN:<76 characters of base32> HTTPS://SIGGY.EXAMPLE
//!  body  = version (01) ‖ secret (32 bytes) ‖ tag (10 bytes) ‖ check (4 bytes)
//!  tag   = the access core's join tag of the secret and the owner key (spec/credentials.md, 7)
//!  check = SHA-256("bramble-owner join code text" ‖ 00 ‖ version ‖ secret ‖ tag)[0..4]
//! ```
//!
//! **Characters.** Every character is one of a QR code's alphanumeric mode (`0`-`9`, `A`-`Z`,
//! space, `$%*+-./:`). With the published relay a code is 114 characters, a QR code of version 5
//! at level M.
//!
//! **The relay.** Its URL is written in capitals and read back in small letters. So a relay a code
//! may name is an `https://` URL of small letters, digits and `-./:` alone, or an `http://` URL of
//! a loopback host (siggy's spec, section 4.1).
//!
//! **One text per value.** [`decode_join_code`] refuses every other string, saying why and never
//! repeating it.
//!
//! **The secret** is drawn at random for one meeting. Both ends derive the room's keys from it by
//! siggy's convention, under a label of their own ([`JOIN_LABEL`]), so that a join room is never a
//! room of the door's.
//!
//! **The tag** binds the code to its owner without naming the key: a phone takes an admission only
//! of the owner the tag names, by asking the access core (`Admission::of_tagged_owner`).

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use bramble_access::hook::{JOIN_TAG, join_tag};

use crate::base32;
use crate::text::{VERSION, check};

/// What every join code starts with.
pub const JOIN_PREFIX: &str = "BRAMBLE-JOIN:";

/// The label a join room's keys are derived under from its secret (siggy's passkey-keys
/// convention, as the door's rooms are from the signaller root).
pub const JOIN_LABEL: &str = "bramble-join/room";

/// The check's domain.
const CHECK: &[u8] = b"bramble-owner join code text\0";

/// The body's length: the version, the secret, the tag and the check.
const BODY: usize = 1 + 32 + JOIN_TAG + 4;

/// The longest relay URL a code names, in characters: a QR code of version 5 at level M holds
/// 122 alphanumeric characters, the code's own part 90.
pub const MAX_JOIN_RELAY: usize = 32;

/// What a join code names.
#[derive(Clone, PartialEq, Eq)]
pub struct JoinCode {
    /// The room's one-time secret.
    pub secret: [u8; 32],
    /// The owner's tag ([`bramble_access::hook::join_tag`] of the secret and the owner key).
    pub tag: [u8; JOIN_TAG],
    /// The relay's URL, in small letters.
    pub relay: String,
}

impl fmt::Debug for JoinCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The secret is the room's: never in a line.
        f.debug_struct("JoinCode")
            .field("relay", &self.relay)
            .finish_non_exhaustive()
    }
}

/// The join code of a room's `secret`, for the owner of `owner` (its public key), at `relay`.
/// Fails if `relay` is no URL a code may name.
pub fn encode_join_code(
    secret: &[u8; 32],
    owner: &[u8; 32],
    relay: &str,
) -> Result<String, JoinCodeError> {
    check_relay(relay)?;
    let tag = join_tag(secret, owner);
    let mut body = Vec::with_capacity(BODY);
    body.push(VERSION);
    body.extend_from_slice(secret);
    body.extend_from_slice(&tag);
    let sum = check(CHECK, VERSION, &body[1..]);
    body.extend_from_slice(&sum);
    let mut text = String::from(JOIN_PREFIX);
    text.push_str(&base32::encode(&body));
    body.fill(0);
    text.push(' ');
    text.push_str(&relay.to_ascii_uppercase());
    Ok(text)
}

/// What a join code names. Fails, saying why, unless `text` is exactly what [`encode_join_code`]
/// writes. Whitespace around it is the caller's to take off.
///
/// The prefix and the version byte are judged first, before any length, check or relay: a code
/// of a later version is known as one whatever the rest of it looks like
/// ([`JoinCodeError::UnknownVersion`]), so that a version given out now tells its holder to
/// update, and a later version may change everything after its version byte (decision 0090,
/// section 1).
pub fn decode_join_code(text: &str) -> Result<JoinCode, JoinCodeError> {
    let encoded = text
        .strip_prefix(JOIN_PREFIX)
        .ok_or(JoinCodeError::NotACode)?;
    if version_of(encoded).is_some_and(|v| v != VERSION) {
        return Err(JoinCodeError::UnknownVersion);
    }
    if text.len() > crate::MAX_TEXT {
        return Err(JoinCodeError::TooLong);
    }
    let (encoded, relay) = encoded.split_once(' ').ok_or(JoinCodeError::NoRelay)?;
    if relay.bytes().any(|b| b.is_ascii_lowercase()) {
        return Err(JoinCodeError::BadRelay);
    }
    let relay = relay.to_ascii_lowercase();
    check_relay(&relay)?;
    let mut body = base32::decode(encoded).ok_or(JoinCodeError::BadCharacters)?;
    let result = match body.as_slice() {
        [] => Err(JoinCodeError::Length),
        [version, ..] if *version != VERSION => Err(JoinCodeError::UnknownVersion),
        b if b.len() != BODY => Err(JoinCodeError::Length),
        b => {
            let (head, sum) = b.split_at(BODY - 4);
            if check(CHECK, VERSION, &head[1..]) == sum {
                let mut secret = [0u8; 32];
                secret.copy_from_slice(&head[1..33]);
                let mut tag = [0u8; JOIN_TAG];
                tag.copy_from_slice(&head[33..]);
                Ok(JoinCode { secret, tag, relay })
            } else {
                Err(JoinCodeError::BadCheck)
            }
        }
    };
    body.fill(0);
    result
}

/// The version byte the first two characters of a code's part give (their first 5 and 3 bits),
/// or `None` if they are not two characters of the alphabet.
fn version_of(encoded: &str) -> Option<u8> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'2'..=b'7' => Some(c - b'2' + 26),
        _ => None,
    };
    match encoded.as_bytes() {
        [a, b, ..] => Some((value(*a)? << 3) | (value(*b)? >> 2)),
        _ => None,
    }
}

/// Whether `relay` is a URL a code may name: `https://` with small letters, digits and `-./:`,
/// or `http://` to a loopback host.
fn check_relay(relay: &str) -> Result<(), JoinCodeError> {
    let allowed = |r: &str| {
        !r.is_empty()
            && r.bytes().all(|b| {
                b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || matches!(b, b'-' | b'.' | b'/' | b':')
            })
    };
    let ok = relay.len() <= MAX_JOIN_RELAY
        && match (
            relay.strip_prefix("https://"),
            relay.strip_prefix("http://"),
        ) {
            (Some(rest), _) => allowed(rest),
            (None, Some(rest)) => allowed(rest) && loopback(rest),
            (None, None) => false,
        };
    if ok {
        Ok(())
    } else {
        Err(JoinCodeError::BadRelay)
    }
}

/// Whether the authority of `rest` (what follows `http://`) is a loopback host: `localhost`, an
/// address of `127.0.0.0/8`, with a port or none. (`[::1]` holds characters a code cannot carry.)
pub(crate) fn loopback(rest: &str) -> bool {
    let authority = rest.split('/').next().unwrap_or("");
    let host = authority.split(':').next().unwrap_or("");
    if host == "localhost" {
        return true;
    }
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4
        && parts.first() == Some(&"127")
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.len() <= 3
                && p.bytes().all(|b| b.is_ascii_digit())
                && p.parse::<u8>().is_ok()
        })
}

/// Why a string is not a join code. The reasons never repeat it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum JoinCodeError {
    /// Longer than [`MAX_TEXT`](crate::MAX_TEXT).
    TooLong,
    /// It does not start with [`JOIN_PREFIX`].
    NotACode,
    /// The code's part is not canonical base32.
    BadCharacters,
    /// A version other than [`VERSION`](crate::VERSION): a code of a newer Bramble, whatever the
    /// rest of it is.
    UnknownVersion,
    /// The code's part is not as long as this version's.
    Length,
    /// The check does not match: the text is damaged.
    BadCheck,
    /// No relay after the code's part, and one space before it.
    NoRelay,
    /// The relay is not an `HTTPS://` URL of capitals, digits and `-./:` of at most
    /// [`MAX_JOIN_RELAY`] characters, or an `HTTP://` URL of a loopback host.
    BadRelay,
}

impl fmt::Display for JoinCodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLong => "it is far longer than a join code",
            Self::NotACode => "it does not start with BRAMBLE-JOIN:",
            Self::BadCharacters => {
                "it holds characters a join code does not (only A to Z and 2 to 7 after the prefix)"
            }
            Self::UnknownVersion => {
                "it is from a newer Bramble: update this app (or brambled), then use the code again"
            }
            Self::Length => "it is not as long as a join code",
            Self::BadCheck => "it is damaged: its check does not match",
            Self::NoRelay => "it names no relay (one space, then the relay's URL)",
            Self::BadRelay => {
                "its relay is not an HTTPS URL of capitals, digits and -./: of at most 32 \
                 characters, or an HTTP URL of this machine"
            }
        })
    }
}

impl core::error::Error for JoinCodeError {}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;
    use alloc::string::ToString as _;

    /// A QR code's alphanumeric mode, the 45 characters.
    const QR_ALPHANUMERIC: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

    #[test]
    fn a_code_is_alphanumeric_and_reads_back() {
        let relay = "https://siggy.backkem.me";
        let text = encode_join_code(&[7; 32], &[8; 32], relay).unwrap();
        assert!(text.chars().all(|c| QR_ALPHANUMERIC.contains(c)), "{text}");
        assert_eq!(text.len(), 114, "{text}");
        let code = decode_join_code(&text).unwrap();
        assert_eq!(code.secret, [7; 32]);
        assert_eq!(code.tag, join_tag(&[7; 32], &[8; 32]));
        assert_eq!(code.relay, relay);
        assert!(!format!("{code:?}").contains("7, 7"));
        for loopback in ["http://127.0.0.1:47843", "http://localhost:8080"] {
            let text = encode_join_code(&[7; 32], &[8; 32], loopback).unwrap();
            assert_eq!(decode_join_code(&text).unwrap().relay, loopback);
        }
    }

    #[test]
    fn what_is_not_a_code_is_refused_in_words() {
        let text = encode_join_code(&[7; 32], &[8; 32], "https://relay.example").unwrap();
        let (body, relay) = text.split_once(' ').unwrap();
        let mut damaged = String::from(body);
        damaged.replace_range(20..21, if &body[20..21] == "A" { "B" } else { "A" });
        let cases = [
            (format!("{damaged} {relay}"), JoinCodeError::BadCheck),
            (body.into(), JoinCodeError::NoRelay),
            (
                format!("{body} {}", relay.to_ascii_lowercase()),
                JoinCodeError::BadRelay,
            ),
            (
                format!("{body} FTP://RELAY.EXAMPLE"),
                JoinCodeError::BadRelay,
            ),
            (
                format!("{body} HTTP://RELAY.EXAMPLE"),
                JoinCodeError::BadRelay,
            ),
            (
                format!("{body} HTTP://127.0.0.1.EVIL"),
                JoinCodeError::BadRelay,
            ),
            (format!("{body} HTTP://128.0.0.1"), JoinCodeError::BadRelay),
            (format!("{body} HTTPS://"), JoinCodeError::BadRelay),
            (
                format!("{body} HTTPS://RELAY.EXAMPLE?A"),
                JoinCodeError::BadRelay,
            ),
            (format!("{body}  {relay}"), JoinCodeError::BadRelay),
            (
                format!("{} {relay}", crate::encode_root(&[7; 32])),
                JoinCodeError::NotACode,
            ),
            (format!("{body}x {relay}"), JoinCodeError::BadCharacters),
            (format!("{body}AAAAAAAA {relay}"), JoinCodeError::Length),
            // Of this version and far too long; a long text that is no code is that first.
            (
                format!("{JOIN_PREFIX}AE{}", "A".repeat(2000)),
                JoinCodeError::TooLong,
            ),
            ("x".repeat(2000), JoinCodeError::NotACode),
        ];
        for (text, why) in cases {
            assert_eq!(decode_join_code(&text).err(), Some(why), "{text}");
            assert!(!why.to_string().contains(&body[13..21]));
        }
        for bad in [
            "https://Relay.example",
            "http://relay.example",
            "https://a.example/?x",
        ] {
            assert_eq!(
                encode_join_code(&[0; 32], &[0; 32], bad).err(),
                Some(JoinCodeError::BadRelay),
                "{bad}"
            );
        }
        let long = format!("https://{}", "a".repeat(MAX_JOIN_RELAY));
        assert_eq!(
            encode_join_code(&[0; 32], &[0; 32], &long).err(),
            Some(JoinCodeError::BadRelay)
        );
    }
}
