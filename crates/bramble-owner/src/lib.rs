//! The owner's secret as a person carries it: its text, and what a place derives from it
//! (decision 0064).
//!
//! ```text
//!   random bytes ─┐
//!   a text ───────┼──▶ owner secret S ──▶ owner key O ──▶ mesh nonce n ──▶ the mesh (rooted seed of O, n)
//!   a passkey ────┘        │                                   └──▶ a node's admission
//!   (PRF output P)         └──▶ signaller root R ──▶ the tabs' rooms (the signaller's convention)
//! ```
//!
//! A mesh rooted in an owner key (decision 0059) takes every node the owner's secret admits. The
//! secret is held by the owner's tool or page, never by a box (decision 0064): the page makes the
//! admissions of its tab's boxes, and `brambled ctl <dir> enter <key file>` that of a running
//! `brambled` box; each box is typed only its admission, which is no secret. Where the secret
//! comes from is a **key source**:
//! 32 random bytes (a tab's default), an [owner secret text](encode) a person pasted or kept in a
//! file, or a passkey ([`from_passkey`]). From the secret on, everything is the same whatever its
//! source:
//!
//! - the **mesh nonce** ([`mesh_nonce`]) is a function of the public owner key, so one key roots
//!   one mesh, and every place that holds it makes the same rooted seed and mesh id ([`mesh`]);
//! - whoever holds the secret makes a node's **admission** from the node's id ([`admission`]),
//!   and the node, given it, is a member with no member reachable;
//! - the **signaller root** ([`signaller_root`]) is what the page hands the signaller's SDK, from
//!   which it derives every room the tabs meet in; the signaller never holds the secret. A box
//!   that meets the tabs is given it by the owner's tool as a [signaller root
//!   text](encode_root) (decision 0067), never the secret.
//!
//! The text is one line, `BRAMBLE-OWNER-SECRET:` and base32 over a version, the 32 bytes and a
//! check: canonical, one text per secret, and [`decode`] refuses every other string, saying why
//! ([`TextError`]). Whoever holds it owns the mesh.
//!
//! The crate is sans-IO: no clock, no randomness, no files. The caller supplies the random bytes
//! and the passkey's output, and keeps the text where the person chooses. Intermediate secrets
//! live on the stack and are not wiped (best effort is the caller's: the secret itself is an
//! [`OwnerSecret`], which wipes on drop).

#![no_std]

extern crate alloc;

mod base32;
mod derive;
mod hkdf;
mod root;
mod text;

pub use bramble_membership::{OwnerKey, OwnerSecret};
pub use derive::{
    ADMISSION_PREFIX, PRF_INPUT, admission, admission_text, from_passkey, mesh, mesh_mark,
    mesh_nonce, signaller_root,
};
pub use root::{ROOT_PREFIX, ROOT_TEXT_LEN, RootTextError, decode_root, encode_root};
pub use text::{LOCKED_PREFIX, MAX_TEXT, PREFIX, TEXT_LEN, TextError, VERSION, decode, encode};
