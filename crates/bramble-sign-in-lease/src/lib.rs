//! The lease of kind `sign-in` (decision 0091, section 4): a token the box's sign-in device holds
//! for its owner, asked for by the HTTP edge device and put on a request, sans-IO.
//!
//! The owner signs in once per box through its sign-in device, which keeps the sign-in on its own
//! disk, whatever it runs to sign in (decision 0091 says what a device answers). The edge, at a request whose rule names the
//! lease, makes the lease's machine from its text ([`SignIn`], behind
//! [`bramble_out_rules::LeaseKind`]): it asks the device on the box's system segment for the
//! current token, puts it on, asks again shortly before its end, and asks no more often than its
//! floor and back-off allow.
//!
//! - [`Settings`]: the lease's text, `bramble-lease 1 sign-in`, `profile=<name>` and
//!   `host=<name>[:<port>]`, the host the token is for: none is assumed.
//! - [`Answer`]: the device's answer to an ask, read from its status and body, and written by
//!   the device in the same forms ([`Answer::encode`]): `200` with `Bearer <token>` and the token's
//!   end, `404 no-sign-in`, `410 sign-in-ended`, `503 busy`, `502 failed`.
//! - [`Call`]: what the device's two callers ask of it, the edge a lease and the node a sign-in, as
//!   a method, a path and a body, read by the device and written by its callers.
//! - [`SignIn`]: the machine; [`Refused`]: its words when it has no token to give.
//!
//! The caller supplies the time and the answers. Nothing here reads a clock, a file or a socket.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod answer;
mod calls;
mod kind;
mod settings;

pub use answer::{Answer, AnswerError, LEASE_PATH, MAX_TOKEN, PORT, words};
pub use calls::{
    Call, CallRefused, Caller, MAX_CODE, MAX_WORKSPACE, SIGN_IN_PATH, node_words, valid_code,
    valid_profile, valid_workspace,
};
pub use kind::{
    ASK_TIMEOUT_MS, FIRST_BACKOFF_MS, FLOOR_MS, FRESH_MS, MAX_BACKOFF_MS, RENEW_BEFORE_MS, Refused,
    SignIn, USE_MARGIN_MS,
};
pub use settings::{DEVICE, KIND, Settings, SettingsError};
