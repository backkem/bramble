//! Who is in a Bramble mesh: node keys, signed grants, and the member set they resolve to.
//!
//! ```text
//!  key ──signs──▶ grant ──collected in──▶ grant set ──resolve──▶ members
//!  NodeId         Seed · Add · Remove     merge = set union      who is in
//!  OwnerKey       Root · OwnerAdd
//! ```
//!
//! This crate is pure data. It has no clock, no randomness and no I/O: the caller supplies key
//! bytes, nonces and token ids, and stores the bytes this crate hands back. Merging two grant
//! sets is a set union and resolving one is a pure function, so two nodes that hold the same
//! grants agree on the members. Agreement then needs only that grants spread, which is a job
//! for the layer above.
//!
//! # The model
//!
//! **Identity.** Each node has an Ed25519 [`SecretKey`], made from 32 bytes the caller
//! supplies. Its public key is its [`NodeId`]. A mesh may also have an **owner key**
//! ([`OwnerKey`], decision 0059): the public half of an [`OwnerSecret`] that the owner's
//! devices and tools hold and never give to a box. The owner is a person, never a node and never a member.
//!
//! **Grants.** A [`Grant`] is an immutable signed statement about membership. It has a kind
//! ([`GrantKind`]), an issuer ([`Issuer`]: the node that signed it, or the owner key), the mesh it belongs to, and parents:
//! the ids of the heads its issuer held when signing. Parents put grants in causal order; a
//! grant's *causal past* is all of its ancestors.
//!
//! - A **seed** founds a **claimed mesh**. Its issuer is the first member. It has no parents and
//!   carries a caller-supplied nonce. Its id is the [`MeshId`].
//! - A **rooted seed** founds a **rooted mesh**: signed by the owner key, it names no node and
//!   admits nobody. Its id, the mesh id, depends on the owner key and its nonce alone, so every
//!   place that holds both makes the same mesh. Every member holds the owner key with it.
//! - An **owner add** admits a node on the owner's word, with no invite: signed by the owner
//!   key the rooted seed names, and refused in any other mesh.
//! - An **add** admits a node (its subject). It carries the [`Invite`] the subject presented.
//! - A **remove** removes a node. It is encoded and decoded, but a grant set refuses it with
//!   [`Error::RemoveNotSupported`] until its rule is settled.
//!
//! **Ids.** A [`GrantId`] is SHA-256 over a domain prefix and the grant's signed body, without
//! the signature: one statement has one id, whatever signature bytes accompany it.
//!
//! **Invites.** An [`Invite`] is a one-time token signed by a member: mesh id, issuer, and a
//! 16-byte token id the caller supplies. The new node presents it to any member, which issues
//! the `Add`. The token is identified by its issuer and token id together.
//!
//! **Grant sets.** A [`GrantSet`] is the grants one node holds for one mesh. It is rooted at
//! exactly one seed, closed under parents, and holds only admissible grants. A node that is in
//! no mesh has no grant set.
//!
//! # Admissible and effective
//!
//! These are kept apart on purpose.
//!
//! A grant is **admissible** if it is well-formed and correctly signed (checked by
//! [`Grant::decode`]) and, judged against its causal past alone (checked by
//! [`GrantSet::insert`]):
//!
//! - its parents are all present and none is an ancestor of another;
//! - its issuer had authority there: a node that was a member in its causal past, or, for an
//!   owner add, the owner key the set's rooted seed names (the seed is in every causal past);
//! - no grant admits the owner key as a node;
//! - for an `Add`: the invite is for this mesh, the invite's issuer was a member in the causal
//!   past, and the token had not already admitted a *different* node in the causal past.
//!
//! A grant's ancestors never change, so admissibility is a permanent fact, and the order in
//! which grants arrive cannot matter. A grant set accepts only admissible grants.
//!
//! A grant is **effective** if it still counts once the *whole* set is resolved. Until removal
//! exists every admissible grant is effective, so members only grow; removal (a later rung)
//! is what will make an admissible grant stop counting.
//!
//! # Resolution
//!
//! [`GrantSet::resolve`] computes [`Members`] in two steps:
//!
//! 1. **Tokens.** A token (invite issuer and token id) that `Add`s used for two or more
//!    different nodes is reported as a [`Conflict`], so a caller can raise an event. Nothing is
//!    overruled: both nodes stay. Only concurrent uses get this far, since a member that has
//!    seen a token used refuses it for another node. Several `Add`s for the same node with the
//!    same token are not a conflict.
//! 2. **Causal pass.** In parents-first order: a seed is effective and admits its issuer; a
//!    rooted seed is effective and admits nobody; an owner add is effective and admits its
//!    subject. An `Add` is effective if both its issuer and its invite's issuer were admitted by
//!    effective grants in its causal past.
//!
//! The members are a claimed mesh's first node and the subjects of effective `Add`s and owner
//! adds. Admitting an existing member again changes nothing.
//!
//! # Bytes
//!
//! Grants, invites and grant sets have hand-written, versioned, length-prefixed encodings with
//! one valid encoding per value. Integers are fixed-width big-endian; nothing hashed, signed or
//! sent depends on the platform's word size. Decoders reject trailing bytes, unknown versions
//! and kinds, unsorted or duplicate parents, non-canonical keys and non-canonical signatures;
//! they never panic. Signatures are strict Ed25519 over a domain prefix and the exact body
//! bytes. A [`Grant`] and an [`Invite`] keep the bytes they came from and are never
//! re-encoded. The byte formats are specified in the repository's `docs/protocol.md`.
//!
//! # Example
//!
//! ```
//! use bramble_membership::{Error, Grant, GrantSet, Invite, SecretKey};
//!
//! let alice = SecretKey::from_bytes(&[1; 32]);
//! let bob = SecretKey::from_bytes(&[2; 32]);
//!
//! // Alice claims her node: a new mesh with her as its only member.
//! let mut grants = GrantSet::claim(&alice, [7; 32]);
//!
//! // She invites Bob. The invite travels out of band, as bytes.
//! let invite = grants.invite(&alice, [9; 16])?;
//! let presented = Invite::decode(invite.as_bytes())?;
//!
//! // Bob presents it to a member (here Alice), who admits him.
//! let add = grants.admit(&alice, &presented, bob.node_id())?;
//! assert!(grants.resolve().contains(&bob.node_id()));
//!
//! // Bob's node builds the same set from the grants it receives, parents first.
//! let seed = grants.iter().next().ok_or(Error::NotSeed)?;
//! let mut bobs = GrantSet::from_seed(Grant::decode(seed.as_bytes())?)?;
//! bobs.insert(Grant::decode(add.as_bytes())?)?;
//! assert_eq!(bobs.digest(), grants.digest());
//! assert_eq!(bobs.resolve(), grants.resolve());
//!
//! // A whole set persists as one canonical blob.
//! assert_eq!(GrantSet::decode(&grants.to_bytes())?, grants);
//!
//! // A key that is not a member cannot issue invites.
//! let carol = SecretKey::from_bytes(&[3; 32]);
//! assert_eq!(grants.invite(&carol, [1; 16]), Err(Error::IssuerNotMember));
//! # Ok::<(), Error>(())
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

mod codec;
mod error;
mod grant;
mod id;
mod invite;
mod key;
mod resolve;
mod set;

pub use error::Error;
pub use grant::{Grant, GrantKind, Issuer};
pub use id::{Digest, GrantId, MeshId};
pub use invite::Invite;
pub use key::{NodeId, OwnerKey, OwnerSecret, SecretKey};
pub use resolve::{Conflict, Members};
pub use set::GrantSet;
