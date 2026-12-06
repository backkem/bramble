//! Who may do what through a Bramble box's store interface: requests signed in the shape of
//! S3's Signature Version 4, by the mesh's owner key or by an app's key, and the rule that
//! decides what each may do (decision 0052).
//!
//! ```text
//!  the owner's device ─ OwnerSecret ─┐                         ┌─ the seed's OwnerKey
//!  an app's replica ── key id, secret ┼─▶ signed request ─▶ box ┼─ the keys it issued
//!                                     │   (HTTP, as S3)         └─ its clock
//!                                     └──────────────▶ signer() ─▶ Who ─▶ allows(who, reach, act)
//! ```
//!
//! **One canonical request, two signatures.** A request is reduced to Signature Version 4's
//! canonical request (method, path, query, the signed fields, the body's SHA-256) and string to
//! sign (algorithm, `x-amz-date`, scope, the canonical request's hash). An **app's key** signs
//! it as Signature Version 4 does, `AWS4-HMAC-SHA256` with a secret the box that issued the key
//! also holds, so an S3 client in an app signs as it always does. The **owner** signs the same
//! string with the owner key, Ed25519, under the algorithm name [`OWNER_ALGORITHM`]: the
//! secret never leaves the owner's devices, and every box checks it against the key the mesh's
//! seed names, with no one to ask and while cut off from every other box.
//!
//! **What a signature binds.** `host`, `x-amz-date` and `x-amz-content-sha256` are always
//! signed, so a signature holds for one request to one address, within [`SKEW`] of the box's
//! clock, with one body (a `PUT` must sign its body's hash; the caller checks the body against
//! it). Anyone who sees a request may send it again to the same address within that window;
//! nothing else. A box takes a signature of a write once ([`Seen`]); but a device that stands
//! between the signer and the box (a router, a device that answers for the box's address) can
//! hold a signed request back and deliver it later, within the window, and the box, which has
//! not seen it, carries it out while the signer saw a failure.
//!
//! **What it asks of clocks.** The owner's writes need the box's clock within [`SKEW`] (15
//! minutes) of the owner's device; and since a box forgets what it took when it restarts, it
//! refuses every signature dated at or before the second it started ([`Seen::new`]), so a
//! request signed just before a box restarted, or by a device whose clock is behind the box's
//! start, is refused and must be signed again.
//!
//! **The rule** ([`allows`]): the owner may do anything; an app's key reads and writes its
//! own bucket, the bucket named as the app, and in the bucket [`PLACES`] (`apps`) every key that
//! starts with `<app>.` or `<app>-`, and nothing else; since an app's name may hold `-`, the key
//! of an app `a` therefore also reaches the places and pointer of an app named `a-b`. A request
//! without a signature may read from the LAN, and do nothing else.
//!
//! **What it guards.** The store's HTTP interface, and apply over it: nothing else. A member box
//! writes the shared map and the store directly, a box's console and its `ctl` take any command,
//! and the links between boxes have no integrity yet; none of those asks for a signature.
//!
//! Sans-IO and `no_std`: the caller supplies the time, the owner key and the keys it issued.
//! Nothing here panics on bytes from outside.
//!
//! # Example
//!
//! ```
//! use bramble_access::{Act, Reach, Request, Signer, Who, allows, sign_as_owner, signer};
//! use bramble_membership::OwnerSecret;
//!
//! let owner = OwnerSecret::from_bytes(&[7; 32]);
//! let now = 1_767_225_600_000; // the owner's device's clock, ms since the epoch
//!
//! // The owner's device signs a delete.
//! let signed = sign_as_owner(&owner, "DELETE", "/board/n1", "[fd00:1a::1]:8080", b"", now)?;
//! let mut fields = vec![("host", &b"[fd00:1a::1]:8080"[..])];
//! fields.extend(signed.fields().map(|(n, v)| (n, v.as_bytes())));
//! let request = Request { method: "DELETE", target: "/board/n1", fields: &fields };
//!
//! // A box, a second later by its own clock, finds the owner, and lets the owner delete.
//! let who = signer(&request, now + 1_000, Some(&owner.owner_key()), |_| None)?;
//! assert_eq!(who, Some(Signer::Owner));
//! assert!(allows(Who::Owner, Reach::Lan, Act::Write { bucket: "board", key: "n1" }));
//!
//! // The same request, unsigned, may not.
//! assert!(!allows(Who::Anyone, Reach::Lan, Act::Write { bucket: "board", key: "n1" }));
//! # Ok::<(), bramble_access::Refusal>(())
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
mod rule;
mod seen;
mod sign;
mod time;

use core::fmt;

pub use canon::Request;
pub use rule::{Act, PLACES, Reach, Who, allows};
pub use seen::Seen;
pub use sign::{
    APP_ALGORITHM, OWNER_ALGORITHM, REGION, SERVICE, SIGNED, SKEW, Signature, Signer,
    UNSIGNED_PAYLOAD, sign_as_owner, sign_with_key, signer,
};

/// Why a signature was not taken. Each has S3's status and error code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refusal {
    /// The `Authorization` field, or what it covers, cannot be read: what is wrong.
    Malformed(&'static str),
    /// No `x-amz-date`, or one that is not `YYYYMMDDTHHMMSSZ`.
    NoDate,
    /// `x-amz-date` is further than [`SKEW`] from the box's clock.
    Skewed,
    /// The key is not the mesh's owner key, nor one this box issued.
    UnknownKey,
    /// The signature does not hold for this request.
    BadSignature,
    /// A `PUT` that does not sign its body's hash.
    UnsignedBody,
    /// A presigned URL (the signature in the query), which a box does not take.
    Presigned,
    /// The signature was taken before by this box ([`Seen`]).
    Replayed,
    /// The signature is dated at or before the second this box started ([`Seen`]).
    BeforeStart,
    /// The box remembers as many signatures as it can ([`Seen`]).
    Busy,
}

impl Refusal {
    /// The HTTP status S3 answers with.
    pub fn status(&self) -> u16 {
        match self {
            Refusal::Malformed(_) => 400,
            Refusal::Presigned => 501,
            Refusal::Busy => 503,
            _ => 403,
        }
    }

    /// S3's error code.
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::Malformed(_) => "AuthorizationHeaderMalformed",
            Refusal::NoDate | Refusal::UnsignedBody => "AccessDenied",
            Refusal::Skewed => "RequestTimeTooSkewed",
            Refusal::UnknownKey => "InvalidAccessKeyId",
            Refusal::BadSignature => "SignatureDoesNotMatch",
            Refusal::Presigned => "NotImplemented",
            Refusal::Replayed | Refusal::BeforeStart => "AccessDenied",
            Refusal::Busy => "SlowDown",
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Malformed(why) => write!(f, "the signature cannot be read: {why}"),
            Refusal::NoDate => f.write_str("a signed request needs x-amz-date as YYYYMMDDTHHMMSSZ"),
            Refusal::Skewed => {
                f.write_str("x-amz-date is more than 15 minutes from the box's clock")
            }
            Refusal::UnknownKey => {
                f.write_str("the key is neither the mesh's owner key nor one this box issued")
            }
            Refusal::BadSignature => f.write_str("the signature does not hold for this request"),
            Refusal::UnsignedBody => f.write_str("a PUT must sign its body's SHA-256"),
            Refusal::Presigned => f.write_str("presigned URLs are not supported"),
            Refusal::Replayed => f.write_str("this signature was taken already"),
            Refusal::BeforeStart => {
                f.write_str("the signature is dated at or before this box started")
            }
            Refusal::Busy => f.write_str("too many signatures to remember; try again"),
        }
    }
}

impl core::error::Error for Refusal {}
