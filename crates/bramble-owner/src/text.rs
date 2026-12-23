//! The owner secret as text: `BRAMBLE-OWNER-SECRET:` and base32 over a version, the 32 bytes and
//! a 4-byte check.
//!
//! ```text
//!  BRAMBLE-OWNER-SECRET:<60 characters of base32>          81 characters, one line
//!  body  = version (01) ‖ secret (32 bytes) ‖ check (4 bytes)   37 bytes
//!  check = SHA-256("bramble-owner secret text" ‖ 00 ‖ version ‖ secret)[0..4]
//! ```
//!
//! Base32 is RFC 4648's alphabet, upper case, without padding; 37 bytes are 60 characters whose
//! last four spare bits are zero. The text is canonical: [`decode`] takes exactly what [`encode`]
//! writes and refuses everything else, saying why. Whitespace around a text is the caller's to
//! take off (a paste, a file's last line break); none is accepted inside it.
//!
//! Any 32 bytes are an owner secret, so a damaged text without a check would decode to another
//! key, another mesh, silently; the check makes a damaged text pass about once in four billion.

use alloc::string::String;
use core::fmt;

use sha2::{Digest as _, Sha256};

use crate::OwnerSecret;
use crate::base32;

/// What every owner secret text starts with.
pub const PREFIX: &str = "BRAMBLE-OWNER-SECRET:";

/// What a text locked by a passphrase starts with (decision 0064: specified, not built here).
pub const LOCKED_PREFIX: &str = "BRAMBLE-OWNER-SECRET-LOCKED:";

/// The version [`encode`] writes, the only one [`decode`] reads.
pub const VERSION: u8 = 1;

/// The length of every text of this version, in characters (all ASCII): the prefix and 60.
pub const TEXT_LEN: usize = 81;

/// The longest text [`decode`] reads at all; anything longer is refused before decoding.
pub const MAX_TEXT: usize = 1024;

/// The body's length: version, secret, check.
const BODY: usize = 1 + 32 + 4;

/// The check's domain.
const CHECK: &[u8] = b"bramble-owner secret text\0";

/// The text of `secret`.
pub fn encode(secret: &OwnerSecret) -> String {
    let mut raw = secret.to_bytes();
    let text = encode_body(PREFIX, CHECK, &raw);
    raw.fill(0);
    text
}

/// The owner secret a text names. Fails, saying why, unless the text is exactly what [`encode`]
/// writes for some secret.
pub fn decode(text: &str) -> Result<OwnerSecret, TextError> {
    if text.len() > MAX_TEXT {
        return Err(TextError::TooLong);
    }
    if text.starts_with(LOCKED_PREFIX) {
        return Err(TextError::Locked);
    }
    let mut raw = decode_body(text, PREFIX, CHECK).map_err(|e| match e {
        BodyError::NotPrefixed => TextError::NotASecret,
        BodyError::BadCharacters => TextError::BadCharacters,
        BodyError::UnknownVersion => TextError::UnknownVersion,
        BodyError::Length => TextError::Length,
        BodyError::BadCheck => TextError::BadCheck,
    })?;
    let secret = OwnerSecret::from_bytes(&raw);
    raw.fill(0);
    Ok(secret)
}

/// Why a text is not of its kind: the reasons every text of this shape shares, in the order they
/// are found.
pub(crate) enum BodyError {
    NotPrefixed,
    BadCharacters,
    UnknownVersion,
    Length,
    BadCheck,
}

/// `prefix`, then base32 over the version, `bytes` and their check under `domain`.
pub(crate) fn encode_body(prefix: &str, domain: &[u8], bytes: &[u8; 32]) -> String {
    let mut body = [0u8; BODY];
    body[0] = VERSION;
    body[1..33].copy_from_slice(bytes);
    let check = check(domain, VERSION, bytes);
    body[33..].copy_from_slice(&check);
    let mut text = String::with_capacity(prefix.len() + 60);
    text.push_str(prefix);
    text.push_str(&base32::encode(&body));
    body.fill(0);
    text
}

/// The 32 bytes of a text that [`encode_body`] wrote with `prefix` and `domain`, or why not.
pub(crate) fn decode_body(text: &str, prefix: &str, domain: &[u8]) -> Result<[u8; 32], BodyError> {
    let encoded = text.strip_prefix(prefix).ok_or(BodyError::NotPrefixed)?;
    let mut bytes = base32::decode(encoded).ok_or(BodyError::BadCharacters)?;
    let result = match bytes.as_slice() {
        [] => Err(BodyError::Length),
        [version, ..] if *version != VERSION => Err(BodyError::UnknownVersion),
        body => match <&[u8; BODY]>::try_from(body) {
            Err(_) => Err(BodyError::Length),
            Ok(body) => {
                let (head, given) = body.split_at(33);
                let mut raw = [0u8; 32];
                raw.copy_from_slice(&head[1..]);
                if check(domain, VERSION, &raw) == given {
                    Ok(raw)
                } else {
                    raw.fill(0);
                    Err(BodyError::BadCheck)
                }
            }
        },
    };
    bytes.fill(0);
    result
}

pub(crate) fn check(domain: &[u8], version: u8, bytes: &[u8]) -> [u8; 4] {
    let digest = Sha256::new()
        .chain_update(domain)
        .chain_update([version])
        .chain_update(bytes)
        .finalize();
    let mut out = [0u8; 4];
    out.copy_from_slice(&digest[..4]);
    out
}

/// Why a text is not an owner secret. The reasons name what is wrong and never repeat the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextError {
    /// Longer than [`MAX_TEXT`].
    TooLong,
    /// A text locked by a passphrase ([`LOCKED_PREFIX`]), which this version does not open.
    Locked,
    /// It does not start with [`PREFIX`].
    NotASecret,
    /// The part after the prefix is not canonical base32.
    BadCharacters,
    /// A version other than [`VERSION`]: a later key format, or damage to its first character.
    UnknownVersion,
    /// Not the length of a key of this version.
    Length,
    /// The check does not match: the text is damaged.
    BadCheck,
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLong => "it is far longer than a key",
            Self::Locked => "it is locked with a passphrase, which this version cannot open",
            Self::NotASecret => "it does not start with BRAMBLE-OWNER-SECRET:",
            Self::BadCharacters => {
                "it holds characters a key does not (only A to Z and 2 to 7 after the prefix)"
            }
            Self::UnknownVersion => "it is of a key format this version does not know",
            Self::Length => "it is not as long as a key",
            Self::BadCheck => "it is damaged: its check does not match",
        })
    }
}

impl core::error::Error for TextError {}
