//! A box's own short-lived token from the model provider by Workload Identity Federation: the
//! lease of kind `federation` (decision 0078), sans-IO.
//!
//! The box signs for itself. Its owner's tool makes a P-256 key for it and writes it, with the
//! issuer, the subject and the provider's ids, in a lease's text on the box's edge device's disk
//! `leases`; the owner pastes the key's public half into the provider's Console. The edge, at a
//! request that names the lease, makes the lease's machine from that text ([`Federation`], behind
//! [`bramble_out_rules::LeaseKind`]): it signs an assertion, asks the token endpoint for a token
//! with it, puts the token on, renews it before its end and waits out a back-off after a refusal.
//!
//! - [`Key`]: an ES256 (ECDSA over P-256, SHA-256) signing key from 32 bytes the caller supplies,
//!   its public half as a JWK, its key id (the RFC 7638 thumbprint), and [`jwks`] for the issuer.
//! - [`Key::assertion`]: a compact JWT signed with RFC 6979's deterministic nonce, so that the
//!   same key, claims and `jti` give the same bytes on every host, wasm included.
//! - [`Settings`]: who the lease asks as, its text ([`Settings::lease_text`],
//!   [`Settings::from_text`]) and the token request's body.
//! - [`read_answer`]: the token endpoint's answer read: a token and its lifetime, or a refusal.
//! - [`Federation`]: the machine; [`Refused`]: its words when it has no token to give.
//!
//! The caller supplies the time, the random bytes of each `jti`, the key's bytes and the
//! answers. Nothing here reads a clock, a file or a socket.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod b64;
mod date;
mod json;
mod key;
mod kind;
mod token;

pub use key::{Claims, Key, KeyError, jwks};
pub use kind::{Federation, MAX_RETRY_AFTER_S, Refused};
pub use token::{
    AUDIENCE, GRANT_TYPE, JWT_LIFETIME_S, KIND, Settings, SettingsError, TOKEN_URL, Token,
    TokenRefusal, read_answer,
};
