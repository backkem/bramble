//! Who may do what through a Bramble box's store interface: requests signed in the shape of
//! S3's Signature Version 4, by the mesh's owner key or by an app's key, and the rule that
//! decides what each may do (decision 0052).
//!
//! **The access core, beside it** (`spec/`, decision 0080, rung W1). The model that replaces
//! the rule, its evaluator, the records' bytes and their resolution, and its face, [`hook`] and
//! [`hook::Core`], are being built here; until the points ask it (rung W3) only the tests do,
//! and the rule below is what a box follows. [`hook::Core::ask`] reads who asks from the bytes
//! that arrived (`spec/adapters.md`: Signature Version 4, RFC 9421's signatures, a link's
//! proof, the port a device was started at), remembers what is taken once, and hands a
//! signed context on to a replica, which a box of the same mesh takes back
//! (`spec/credentials.md`).
//!
//! **Sealed values** (`spec/delivery.md`, section 4). [`hook::Core::seal`] seals a secret's
//! [`SecretValue`] by HPKE (RFC 9180, base mode, X25519, HKDF-SHA256, ChaCha20Poly1305) to the
//! sealing keys of the principals the evaluator lets `read` it, for a writer it lets `write`;
//! [`hook::Core::open`] opens one only for a yes, through an [`hook::Agree`] that holds the
//! private key, so the core holds none. [`DerivedSealingKey`] is the one copy of delivery's
//! derivation, for a node or a device to keep.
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
//! string with the owner key, Ed25519, under the algorithm name `BRAMBLE1-ED25519`: the
//! secret never leaves the owner's devices, and every box checks it against the key the mesh's
//! seed names, with no one to ask and while cut off from every other box.
//! The signing is `bramble-sigv4`'s, which a client signs with alone; the checking is here.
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
//! **An app grant** ([`AppGrant`], decision 0077, a shortcut): the owner's statement, given to a
//! box at its start, that one app, or a service of the box's own (its workbench, decision 0104), may
//! apply apps of its own, within bounds. [`allows`] leaves desired state to the owner all the same: a
//! box that holds a grant asks [`AppGrant::allows`] of the others, and holds what they ask for to the
//! grant's bounds itself.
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
//! use bramble_access::{Act, Reach, Request, Signer, Who, allows, signer};
//! use bramble_keys::OwnerSecret;
//! use bramble_sigv4::sign_as_owner;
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

/// Whether a mutation (`mutation::Mutation`) is on: never, unless the test-only feature
/// `mutation` is.
macro_rules! mutated {
    ($m:ident) => {{
        #[cfg(feature = "mutation")]
        let on = crate::mutation::on(crate::mutation::Mutation::$m);
        #[cfg(not(feature = "mutation"))]
        let on = false;
        on
    }};
}

mod access;
mod b64;
#[cfg_attr(not(test), allow(dead_code))]
mod cbor;
mod evidence;
mod grant;
mod handed;
mod hpke;
mod internet;
mod kept;
mod local;
#[cfg_attr(not(test), allow(dead_code))]
mod make;
#[cfg(feature = "mutation")]
pub mod mutation;
mod once;
mod opened;
mod page;
mod reconcile;
#[cfg_attr(not(test), allow(dead_code))]
mod record;
#[cfg_attr(not(test), allow(dead_code))]
mod resolve;
mod rule;
mod sealed;
mod seen;
#[cfg_attr(not(test), allow(dead_code))]
mod set;
mod sign;
mod text;

// The access core, beside the rule it replaces (`spec/`, rung W1a): the model, the resolved
// view, the evaluator and the hook's face. Only the hook is public. Until the core that holds a
// box's records calls the evaluator (with the records' bytes), only the tests do.
#[cfg_attr(not(test), allow(dead_code))]
mod eval;
pub mod hook;
#[cfg_attr(not(test), allow(dead_code))]
mod line;
#[cfg_attr(not(test), allow(dead_code))]
mod model;
#[cfg_attr(not(test), allow(dead_code))]
mod view;

#[cfg(test)]
mod tests;

use core::fmt;

pub use bramble_sigv4::Request;
pub use grant::{AppGrant, GRANT_VERSION, GrantError, MAX_COUNT, MAX_GRANT, MAX_GRANT_REPLICAS};
pub use rule::{Act, PLACES, Reach, Who, allows};
pub use sealed::{DerivedSealingKey, Outcome, SecretValue, ToSeal};
pub use seen::Seen;
pub use sign::{SKEW, Signer, signer};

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

/// What the canonical request could not be made of, in the core's words.
impl From<bramble_sigv4::Error> for Refusal {
    fn from(e: bramble_sigv4::Error) -> Self {
        Self::Malformed(match e {
            bramble_sigv4::Error::FieldTwice => "a signed field is sent twice",
            bramble_sigv4::Error::FieldMissing => "a signed field is missing",
            bramble_sigv4::Error::PathEscape => "the path has a bad percent escape",
            bramble_sigv4::Error::QueryEscape => "the query has a bad percent escape",
            _ => "what the signature covers cannot be read",
        })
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
