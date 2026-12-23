//! The rules of a box's layer 7 way out (decisions 0074, 0075, 0078 and 0091): which device or app
//! may ask for what, which secret or lease goes on its request and in which field, how often, how
//! long the node waits for its answer and how large its body may be; and which device may open a
//! tunnel to which host and port.
//!
//! The node's out side holds a box's [`Rule`]s and decides; the box's HTTP edge device puts a
//! secret on what the node let through, reading it from a [`Source`], or a lease's value, asking a
//! machine of the lease's kind ([`LeaseKind`]). This crate is what both agree on, sans-IO:
//!
//! - an **out rule**'s text, versioned and canonical ([`Rule::decode`], [`Rule::encode`]), and
//!   whether a request matches it ([`Rule::matches`]); a **tunnel rule**'s, and whether a
//!   `CONNECT` may open it ([`Rule::tunnels`]; [`TUNNEL_FIELD`] tells the edge);
//! - a rule's **cap**, the requests it lets through in any hour ([`Count`]), and its **wait** and
//!   **body** bound ([`Rule::wait_ms`], [`Rule::body_bytes`]; [`WAIT_FIELD`] tells the edge);
//! - the fields a request loses on its way out ([`keep_field`]);
//! - the words between the node and the edge: the fields the node asks a secret or a lease by
//!   ([`SECRET_FIELD`], [`ask_secret`], [`asked_secret`]; [`LEASE_FIELD`], [`ask_lease`],
//!   [`asked_lease`]) and the edge's refusals ([`EDGE_FIELD`], [`EdgeRefusal`],
//!   [`EDGE_WORDS_FIELD`]);
//! - the **secret text** a box keeps in its directory ([`encode_secret`], [`decode_secret`]), and
//!   the seam a value comes through ([`Source`]);
//! - the **lease text** a box keeps beside it ([`LeaseText`]), and the seam a lease's value comes
//!   through: one machine per lease, of the lease's kind ([`LeaseKind`], [`Step`]). No kind is
//!   here.
//!
//! No clock, no randomness, no I/O: the caller gives the time and random bytes. Nothing here
//! panics on bytes from outside.

#![no_std]

extern crate alloc;

mod lease;
mod rule;
mod secret;

pub use lease::{
    ASK_ANSWER, Answered, Ask, AskTo, LEASE_VERSION, LeaseKind, LeaseRefusal, LeaseText,
    LeaseTextError, Leased, MAX_ASK_WAIT, MAX_LEASE_TEXT, MAX_SETTING, MAX_SETTINGS, Step,
};
pub use rule::{
    AppName, Asked, Count, DEFAULT_BODY, DEFAULT_WAIT, LeaseUse, MAX_APP_NAME, MAX_BODY, MAX_CAP,
    MAX_METHODS, MAX_RULE, MAX_RULES, MAX_WAIT, PathRule, RULE_VERSION, RULE_VERSION_2,
    RULE_VERSION_3, RULE_VERSION_4, Requester, Rule, RuleError, Scheme, SecretUse, TUNNEL_FIELD,
    WAIT_FIELD, ask_tunnel, ask_wait, asked_tunnel, asked_wait, safe_path,
};
pub use secret::{
    CREDENTIAL_FIELDS, Credential, EDGE_FIELD, EDGE_WORDS_FIELD, EdgeRefusal, LEASE_FIELD,
    MAX_NAME, MAX_VALUE, MIN_VALUE, Refusal, SECRET_FIELD, SECRET_VERSION, SecretError, Source,
    ask_lease, ask_secret, asked_lease, asked_secret, carries, decode_secret, encode_secret,
    keep_field, valid_header, valid_name, value_from_input,
};

/// An hour, in milliseconds: the span of a rule's cap.
pub const HOUR_MS: u64 = 3_600_000;
