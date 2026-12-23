//! Requests to a Bramble box signed in S3's shape: Signature Version 4's canonical request and
//! string to sign, and the two signers that use them, an app key's and the owner's.
//!
//! ```text
//!  method, target, host, body ──▶ canonical request ──▶ string to sign ──▶ Authorization
//!                                                     (AWS4-HMAC-SHA256: an app's key, a shared secret)
//!                                                     (BRAMBLE1-ED25519: the owner key)
//! ```
//!
//! An app's key signs as every S3 client does ([`sign_with_key`]), so an S3 library reaches a
//! box's store unchanged. The owner signs the same canonical request and string to sign with the
//! owner key, Ed25519, instead of a shared secret ([`sign_as_owner`], decision 0052). Either way a
//! request carries three fields, [`Signature::fields`].
//!
//! This crate signs and says what a signature covers; it decides nothing. Whether a signature
//! holds, who made it and what it may do are the access core's (`bramble-access`), which rebuilds
//! the canonical request with [`canonical_request`] and [`string_to_sign`] and words every
//! refusal. A client signs with this crate alone.
//!
//! Sans-IO and `no_std`: the caller supplies the time (ms since the Unix epoch) and the keys.
//!
//! ```
//! use bramble_sigv4::sign_with_key;
//!
//! let s = sign_with_key("BRAMBLEKEY1", "secret", "GET", "/board/n1", "[fd00::1]:8080", b"", 0)
//!     .unwrap();
//! assert_eq!(s.date, "19700101T000000Z");
//! assert!(s.authorization.starts_with("AWS4-HMAC-SHA256 Credential=BRAMBLEKEY1/19700101/"));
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

mod canon;
pub mod date;
mod sign;

use core::fmt;

pub use canon::{Request, canonical_request, hex, hmac, string_to_sign, unhex};
pub use sign::{
    APP_ALGORITHM, OWNER_ALGORITHM, REGION, SERVICE, SIGNED, Signature, UNSIGNED_PAYLOAD, hmac_v4,
    sign_as_owner, sign_hash_as_owner, sign_hash_with_key, sign_with_key,
};

/// Why a request's canonical form cannot be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Error {
    /// A field the signature covers is sent twice where it must be once.
    FieldTwice,
    /// A field the signature covers is not sent.
    FieldMissing,
    /// The path has a `%` not followed by two hex digits.
    PathEscape,
    /// The query has a `%` not followed by two hex digits.
    QueryEscape,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::FieldTwice => "a signed field is sent twice",
            Self::FieldMissing => "a signed field is missing",
            Self::PathEscape => "the path has a bad percent escape",
            Self::QueryEscape => "the query has a bad percent escape",
        })
    }
}

impl core::error::Error for Error {}
