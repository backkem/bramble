//! An admission as text, for an owner to carry to a box: pasted, or typed into `enter`
//! (decision 0059).
//!
//! ```text
//!  BRAMBLE-ADMISSION:<the grant set's bytes in base32>
//! ```
//!
//! The bytes are a grant set's canonical encoding (`docs/protocol.md`, "Grant set encoding"):
//! for an admission made by the owner's tool, a rooted seed and one owner add naming the box,
//! 341 bytes, 546 characters of base32, 564 with the prefix. Base32 as an invite's text has it
//! ([`crate::invite_text`]): RFC 4648's alphabet, upper case, no padding, and canonical, so each
//! set has exactly one text. `enter` takes any grant set in which the box is a member, so the
//! text may be longer than an admission, up to [`MAX_TEXT`]. An admission names its node: it is
//! not a secret.

use std::fmt;

use bramble_membership::GrantSet;

use crate::invite_text::{base32, unbase32};

/// What every admission's text starts with.
pub const PREFIX: &str = "BRAMBLE-ADMISSION:";

/// The longest text [`decode`] reads (a grant set of about a dozen grants); anything longer is
/// refused before decoding.
pub const MAX_TEXT: usize = 4096;

/// The text of `grants`.
pub fn encode(grants: &GrantSet) -> String {
    let mut text = String::from(PREFIX);
    text.push_str(&base32(&grants.to_bytes()));
    text
}

/// The grant set a text names. Fails unless the text is exactly what [`encode`] writes for a
/// valid grant set; every grant is checked again as it is decoded.
pub fn decode(text: &str) -> Result<GrantSet, AdmissionTextError> {
    if text.len() > MAX_TEXT {
        return Err(AdmissionTextError::TooLong);
    }
    let body = text
        .strip_prefix(PREFIX)
        .ok_or(AdmissionTextError::NotAnAdmission)?;
    let bytes = unbase32(body).ok_or(AdmissionTextError::BadCharacters)?;
    GrantSet::decode(&bytes).map_err(|e| AdmissionTextError::BadGrants(e.to_string()))
}

/// Why a text is not an admission.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AdmissionTextError {
    /// Longer than [`MAX_TEXT`].
    TooLong,
    /// It does not start with [`PREFIX`].
    NotAnAdmission,
    /// The part after the prefix is not canonical base32.
    BadCharacters,
    /// The bytes are not a valid grant set.
    BadGrants(String),
}

impl fmt::Display for AdmissionTextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "longer than {MAX_TEXT} characters"),
            Self::NotAnAdmission => write!(f, "does not start with {PREFIX}"),
            Self::BadCharacters => f.write_str("not canonical base32 after the prefix"),
            Self::BadGrants(why) => write!(f, "not a valid grant set: {why}"),
        }
    }
}

impl std::error::Error for AdmissionTextError {}

#[cfg(test)]
mod tests {
    use super::*;
    use bramble_membership::{OwnerSecret, SecretKey};

    #[test]
    fn an_admission_round_trips_as_text_of_its_length() {
        let owner = OwnerSecret::from_bytes(&[0x0e; 32]);
        let node = SecretKey::from_bytes(&[2; 32]).node_id();
        let set = GrantSet::admission(&owner, [0x5e; 32], node).unwrap();
        let text = encode(&set);
        assert_eq!(text.len(), 564);
        assert_eq!(decode(&text), Ok(set));
        assert_eq!(
            decode(&text.to_lowercase()),
            Err(AdmissionTextError::NotAnAdmission)
        );
        let lower = format!("{PREFIX}{}", text[PREFIX.len()..].to_lowercase());
        assert_eq!(decode(&lower), Err(AdmissionTextError::BadCharacters));
        assert!(decode(&text[..text.len() - 8]).is_err());
        assert!(matches!(
            decode(&format!("{PREFIX}AAAAAAAA")),
            Err(AdmissionTextError::BadGrants(_))
        ));
        assert_eq!(
            decode(&format!("{text}{}", "A".repeat(MAX_TEXT))),
            Err(AdmissionTextError::TooLong)
        );
    }

    /// The text the owner's tool makes from the owner secret (`bramble-owner`, decision 0064) is
    /// this node's text, byte for byte, and names the secret's mesh.
    #[test]
    fn the_owners_tool_writes_this_text() {
        let owner = OwnerSecret::from_bytes(&[0x0e; 32]);
        let node = SecretKey::from_bytes(&[2; 32]).node_id();
        let text = bramble_owner::admission_text(&owner, node).unwrap();
        assert_eq!(bramble_owner::ADMISSION_PREFIX, PREFIX);
        let set = decode(&text).unwrap();
        assert_eq!(encode(&set), text);
        assert_eq!(set.mesh(), bramble_owner::mesh(&owner));
        assert!(set.resolve().contains(&node));
    }
}
