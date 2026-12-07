//! The signaller root as text (decision 0067): what the owner's tool writes into a box's
//! directory so that the box's carrier meets the places of its key, and never the owner secret.
//!
//! ```text
//!  BRAMBLE-SIGNALLER-ROOT:<60 characters of base32>        83 characters, one line
//!  body  = version (01) ‖ root (32 bytes) ‖ check (4 bytes)
//!  check = SHA-256("bramble-owner signaller root text" ‖ 00 ‖ version ‖ root)[0..4]
//! ```
//!
//! The same shape as the owner secret text, under a prefix and a check of its own, so that the
//! two can never be taken for each other: canonical, one text per root, [`decode_root`] refuses
//! every other string, saying why. Holding a root lets a place derive every room of the tabs of
//! its key and meet them; it gives no way to the owner secret (HKDF is one-way).

use alloc::string::String;
use core::fmt;

use crate::text::{BodyError, decode_body, encode_body};

/// What every signaller root text starts with.
pub const ROOT_PREFIX: &str = "BRAMBLE-SIGNALLER-ROOT:";

/// The length of every signaller root text of this version, in characters (all ASCII).
pub const ROOT_TEXT_LEN: usize = 83;

/// The check's domain.
const CHECK: &[u8] = b"bramble-owner signaller root text\0";

/// The text of a signaller root.
pub fn encode_root(root: &[u8; 32]) -> String {
    encode_body(ROOT_PREFIX, CHECK, root)
}

/// The signaller root a text names. Fails, saying why, unless the text is exactly what
/// [`encode_root`] writes for some root. Whitespace around it is the caller's to take off.
pub fn decode_root(text: &str) -> Result<[u8; 32], RootTextError> {
    if text.len() > crate::MAX_TEXT {
        return Err(RootTextError::TooLong);
    }
    decode_body(text, ROOT_PREFIX, CHECK).map_err(|e| match e {
        BodyError::NotPrefixed => RootTextError::NotARoot,
        BodyError::BadCharacters => RootTextError::BadCharacters,
        BodyError::UnknownVersion => RootTextError::UnknownVersion,
        BodyError::Length => RootTextError::Length,
        BodyError::BadCheck => RootTextError::BadCheck,
    })
}

/// Why a text is not a signaller root. The reasons never repeat the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RootTextError {
    /// Longer than [`MAX_TEXT`](crate::MAX_TEXT).
    TooLong,
    /// It does not start with [`ROOT_PREFIX`].
    NotARoot,
    /// The part after the prefix is not canonical base32.
    BadCharacters,
    /// A version other than [`VERSION`](crate::VERSION).
    UnknownVersion,
    /// Not the length of a root of this version.
    Length,
    /// The check does not match: the text is damaged.
    BadCheck,
}

impl fmt::Display for RootTextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLong => "it is far longer than a signaller root",
            Self::NotARoot => "it does not start with BRAMBLE-SIGNALLER-ROOT:",
            Self::BadCharacters => {
                "it holds characters a signaller root does not (only A to Z and 2 to 7 after the prefix)"
            }
            Self::UnknownVersion => "it is of a format this version does not know",
            Self::Length => "it is not as long as a signaller root",
            Self::BadCheck => "it is damaged: its check does not match",
        })
    }
}

impl core::error::Error for RootTextError {}
