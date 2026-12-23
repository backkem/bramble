//! A Bramble node's key and a mesh's owner key: Ed25519 keys made from bytes the caller
//! supplies, and the signatures they make, each under a domain of its own.
//!
//! ```text
//!  SecretKey ──node_id──▶ NodeId        signs: link proofs, leaving, incarnations,
//!                                              the access core's records
//!  OwnerSecret ──owner_key──▶ OwnerKey  signs: owner requests, the access core's records
//! ```
//!
//! Many parts name a node by its id (placement, subnets, links), and the tools that sign for the
//! owner need the owner's key, without the rules that decide what a key may do. Those rules are
//! the access core's (`bramble-access`), which checks every signature that decides access. This
//! crate holds the keys and the making of each signature, and nothing that decides.
//!
//! **Domains.** Every signature but a record's is over a prefix naming what it is (ASCII and one
//! zero byte, so none is a prefix of another) and then the bytes signed, so a signature of one
//! kind is never a valid signature of another, whatever the bytes hold. The prefixes are those of
//! `docs/protocol.md`; they still begin `bramble-membership`, the name of the crate that first
//! held them (decision 0081 removed it), since the bytes are the contract.
//!
//! **Strict.** A [`NodeId`] or an [`OwnerKey`] is always a canonical encoding of a curve point
//! not of small order, and a signature is checked with strict Ed25519 (canonical `s`, canonical
//! `R` not of small order).
//!
//! Sans-IO and `no_std`: no clock, no randomness of its own. Secret keys are wiped from memory
//! when dropped, and their `Debug` shows only the public half.
//!
//! ```
//! use bramble_keys::{Error, SecretKey};
//!
//! let alice = SecretKey::from_bytes(&[1; 32]);
//! let proof = alice.sign_link_proof(b"challenges");
//! assert_eq!(alice.node_id().verify_link_proof(b"challenges", &proof), Ok(()));
//! // A word of leaving is not a link proof.
//! let leaving = alice.sign_leaving(b"challenges");
//! assert_eq!(alice.node_id().verify_link_proof(b"challenges", &leaving), Err(Error::BadSignature));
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

use alloc::vec::Vec;
use core::fmt;

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};

/// Domain-separation prefixes: each ASCII and one zero byte.
const LINK_PROOF: &[u8] = b"bramble-membership link proof\0";
const OWNER_REQUEST: &[u8] = b"bramble-membership owner request\0";
const LEAVING: &[u8] = b"bramble-membership leaving\0";
const INCARNATION: &[u8] = b"bramble-membership incarnation\0";

/// Why a key or a signature was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Error {
    /// 32 bytes that are not a valid key: not a canonical encoding of a curve point, or a point
    /// of small order (a weak key).
    BadKey,
    /// A signature that does not verify under strict Ed25519 rules.
    BadSignature,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadKey => f.write_str("invalid node id"),
            Self::BadSignature => f.write_str("invalid signature"),
        }
    }
}

impl core::error::Error for Error {}

/// Lowercase hex, two digits a byte.
fn write_hex(f: &mut fmt::Formatter<'_>, bytes: &[u8]) -> fmt::Result {
    for byte in bytes {
        write!(f, "{byte:02x}")?;
    }
    Ok(())
}

/// A node's Ed25519 secret key.
///
/// Made from 32 bytes the caller supplies (normally from the platform's random source at first
/// boot), so this crate never needs randomness of its own. The bytes are the RFC 8032 private
/// key. The key is wiped from memory when dropped, and its `Debug` output shows only the node
/// id.
#[derive(Clone)]
pub struct SecretKey(SigningKey);

impl SecretKey {
    /// Makes a key from 32 secret bytes.
    pub fn from_bytes(bytes: &[u8; 32]) -> Self {
        Self(SigningKey::from_bytes(bytes))
    }

    /// The 32 secret bytes, for the caller to store.
    pub fn to_bytes(&self) -> [u8; 32] {
        self.0.to_bytes()
    }

    /// The node id this key signs as.
    pub fn node_id(&self) -> NodeId {
        // A public key derived from a secret key is a canonical point of large prime order,
        // so it always passes `NodeId::from_bytes`.
        NodeId(self.0.verifying_key().to_bytes())
    }

    /// Signs `domain || message`.
    fn sign(&self, domain: &[u8], message: &[u8]) -> [u8; 64] {
        self.0.sign(&concat(domain, message)).to_bytes()
    }

    /// Signs a record of the access core (`bramble-access`): the `ToBeSigned` of its COSE_Sign1
    /// (RFC 9052, section 4.4). It begins with the CBOR of the context `Signature1`, which is its
    /// domain: no `ToBeSigned` begins with a prefix of this crate, nor any of them with it.
    pub fn sign_record(&self, to_be_signed: &[u8]) -> [u8; 64] {
        self.0.sign(to_be_signed).to_bytes()
    }

    /// Signs `message` as a **link proof**: the evidence a transport asks of a peer that it
    /// holds the key of the node id it claims, typically over fresh challenges from both ends.
    ///
    /// The signature is under a domain prefix of its own, so a link proof is never a valid
    /// signature of another kind, whatever `message` holds. What `message` binds (nonces, node
    /// ids, the connection) is the transport's to decide; check it with
    /// [`NodeId::verify_link_proof`].
    pub fn sign_link_proof(&self, message: &[u8]) -> [u8; 64] {
        self.sign(LINK_PROOF, message)
    }

    /// Signs `message` as a node's word that it is **leaving** (decision 0063): what gossip
    /// relays so that every member passes the node over at once. Under a domain prefix of its
    /// own, like a link proof; what `message` binds (the mesh, the node, its incarnation) is
    /// gossip's to decide. The access core checks it (`Core::said`).
    pub fn sign_leaving(&self, message: &[u8]) -> [u8; 64] {
        self.sign(LEAVING, message)
    }

    /// Signs `message` as a node's **signed incarnation** (decision 0065): that it runs in an
    /// incarnation, which only it may raise. Under a domain prefix of its own; what `message` binds
    /// (the mesh, the node, the incarnation) is gossip's to decide. The access core checks it
    /// (`Core::said`).
    pub fn sign_incarnation(&self, message: &[u8]) -> [u8; 64] {
        self.sign(INCARNATION, message)
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretKey")
            .field("node_id", &self.node_id())
            .finish_non_exhaustive()
    }
}

/// A node's id: its Ed25519 public key, 32 bytes.
///
/// A value of this type is always a valid strict key: the canonical encoding of a curve point
/// that is not of small order. Ordered by its bytes. Displays as 64 lowercase hex digits.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId([u8; 32]);

impl NodeId {
    /// Checks and wraps 32 bytes of public key.
    ///
    /// Fails with [`Error::BadKey`] unless the bytes are the canonical encoding of a curve point
    /// that is not of small order.
    pub fn from_bytes(bytes: [u8; 32]) -> Result<Self, Error> {
        if !is_canonical_y(&bytes) {
            return Err(Error::BadKey);
        }
        let key = VerifyingKey::from_bytes(&bytes).map_err(|_| Error::BadKey)?;
        if key.is_weak() {
            return Err(Error::BadKey);
        }
        Ok(Self(bytes))
    }

    /// The 32 bytes of public key.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Verifies a strict Ed25519 signature over `domain || message`: canonical `s`, canonical
    /// `R` not of small order, and this key not of small order.
    fn verify(&self, domain: &[u8], message: &[u8], signature: &[u8; 64]) -> Result<(), Error> {
        let key = VerifyingKey::from_bytes(&self.0).map_err(|_| Error::BadKey)?;
        key.verify_strict(&concat(domain, message), &Signature::from_bytes(signature))
            .map_err(|_| Error::BadSignature)
    }

    /// Checks a link proof made by this node's key over `message`
    /// ([`SecretKey::sign_link_proof`]): a strict Ed25519 signature under the link proof's
    /// domain. Fails with [`Error::BadSignature`] otherwise.
    pub fn verify_link_proof(&self, message: &[u8], signature: &[u8; 64]) -> Result<(), Error> {
        self.verify(LINK_PROOF, message, signature)
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_hex(f, &self.0)
    }
}

impl fmt::Debug for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NodeId(")?;
        write_hex(f, &self.0)?;
        f.write_str(")")
    }
}

/// The secret half of a mesh's **owner key**: an Ed25519 key that the owner's devices and tools
/// hold and never give to a box.
///
/// Made from 32 bytes the caller supplies, like a [`SecretKey`]. Its public half, the
/// [`OwnerKey`], is the key the mesh's seed states (`spec/records.md`, section 4), so every member
/// holds it and can check what the owner signs with no one to ask. It signs two things: the
/// access core's **records** (the seed, and what the owner grants), and **requests** to a box (the
/// store interface's, by `bramble-access`, decision 0052) under a domain of their own, so an
/// owner's request is never a valid link proof or record signature, and neither of those is an
/// owner's request. The key is wiped from memory when dropped, and its `Debug` output shows only
/// the public half.
#[derive(Clone)]
pub struct OwnerSecret(SigningKey);

impl OwnerSecret {
    /// Makes an owner key from 32 secret bytes.
    pub fn from_bytes(bytes: &[u8; 32]) -> Self {
        Self(SigningKey::from_bytes(bytes))
    }

    /// The 32 secret bytes, for the owner to keep.
    pub fn to_bytes(&self) -> [u8; 32] {
        self.0.to_bytes()
    }

    /// The public owner key, as a rooted seed names it.
    pub fn owner_key(&self) -> OwnerKey {
        // A public key derived from a secret key is always a valid strict key.
        OwnerKey(self.0.verifying_key().to_bytes())
    }

    /// Signs `message` as an owner's request; checked by [`OwnerKey::verify_request`]. What
    /// `message` binds (the request, its time, the box it is for) is the caller's to decide.
    pub fn sign_request(&self, message: &[u8]) -> [u8; 64] {
        self.0.sign(&concat(OWNER_REQUEST, message)).to_bytes()
    }

    /// Signs a record of the access core with the owner key, as [`SecretKey::sign_record`] does.
    pub fn sign_record(&self, to_be_signed: &[u8]) -> [u8; 64] {
        self.0.sign(to_be_signed).to_bytes()
    }
}

impl fmt::Debug for OwnerSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OwnerSecret")
            .field("owner_key", &self.owner_key())
            .finish_non_exhaustive()
    }
}

/// A mesh's **owner key**: the public half of an [`OwnerSecret`], 32 bytes, the issuer of a
/// rooted seed.
///
/// Valid as a [`NodeId`] is: the canonical encoding of a curve point not of small order. It
/// names no node: the owner is a person, whose devices hold the secret half. Ordered by its
/// bytes; displays as 64 lowercase hex digits.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OwnerKey([u8; 32]);

impl OwnerKey {
    /// Checks and wraps 32 bytes of public key. Fails with [`Error::BadKey`] as
    /// [`NodeId::from_bytes`] does.
    pub fn from_bytes(bytes: [u8; 32]) -> Result<Self, Error> {
        NodeId::from_bytes(bytes).map(|_| Self(bytes))
    }

    /// The 32 bytes of public key.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Checks an owner's request signed over `message` ([`OwnerSecret::sign_request`]): a
    /// strict Ed25519 signature under the owner request's domain. Fails with
    /// [`Error::BadSignature`] otherwise.
    pub fn verify_request(&self, message: &[u8], signature: &[u8; 64]) -> Result<(), Error> {
        NodeId(self.0).verify(OWNER_REQUEST, message, signature)
    }
}

impl fmt::Display for OwnerKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_hex(f, &self.0)
    }
}

impl fmt::Debug for OwnerKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OwnerKey(")?;
        write_hex(f, &self.0)?;
        f.write_str(")")
    }
}

fn concat(a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(a.len().saturating_add(b.len()));
    out.extend_from_slice(a);
    out.extend_from_slice(b);
    out
}

/// The field prime p = 2^255 - 19, little-endian.
const P: [u8; 32] = {
    let mut p = [0xff; 32];
    p[0] = 0xed;
    p[31] = 0x7f;
    p
};

/// Whether the y coordinate of an encoded point (the low 255 bits, little-endian) is below p.
/// The decompression in `ed25519-dalek` reduces y modulo p, so without this check 19 encodings
/// would name points that also have a shorter, canonical name.
fn is_canonical_y(bytes: &[u8; 32]) -> bool {
    for (i, (&byte, &p)) in bytes.iter().zip(P.iter()).enumerate().rev() {
        let byte = if i == 31 { byte & 0x7f } else { byte };
        if byte != p {
            return byte < p;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_proof_verifies_only_for_its_key_message_and_domain() {
        let alice = SecretKey::from_bytes(&[1; 32]);
        let bob = SecretKey::from_bytes(&[2; 32]);
        let proof = alice.sign_link_proof(b"challenges");
        assert_eq!(
            alice.node_id().verify_link_proof(b"challenges", &proof),
            Ok(())
        );
        for (who, message) in [
            (alice.node_id(), &b"challengez"[..]),
            (bob.node_id(), b"challenges"),
        ] {
            assert_eq!(
                who.verify_link_proof(message, &proof),
                Err(Error::BadSignature)
            );
        }
        // Domain separation: the same key and bytes signed as a word of leaving or a signed
        // incarnation are not a link proof.
        for other in [
            alice.sign_leaving(b"challenges"),
            alice.sign_incarnation(b"challenges"),
        ] {
            assert_eq!(
                alice.node_id().verify_link_proof(b"challenges", &other),
                Err(Error::BadSignature)
            );
        }
    }

    #[test]
    fn a_record_is_signed_as_its_bytes_and_is_no_other_signature() {
        let node = SecretKey::from_bytes(&[3; 32]);
        let owner = OwnerSecret::from_bytes(&[4; 32]);
        // A COSE `ToBeSigned` begins with an array of four and the text `Signature1`.
        let tbs = b"\x84\x6aSignature1 and what follows";
        for (public, signature) in [
            (*node.node_id().as_bytes(), node.sign_record(tbs)),
            (*owner.owner_key().as_bytes(), owner.sign_record(tbs)),
        ] {
            let key = VerifyingKey::from_bytes(&public).unwrap();
            assert!(
                key.verify_strict(tbs, &Signature::from_bytes(&signature))
                    .is_ok()
            );
        }
        let signed = node.sign_record(tbs);
        assert_eq!(
            node.node_id().verify_link_proof(tbs, &signed),
            Err(Error::BadSignature)
        );
        assert_eq!(
            owner
                .owner_key()
                .verify_request(tbs, &owner.sign_record(tbs)),
            Err(Error::BadSignature)
        );
    }

    #[test]
    fn canonical_y_boundary() {
        let mut below = P;
        below[0] = 0xec;
        assert!(is_canonical_y(&below));
        assert!(!is_canonical_y(&P));
        let mut above = P;
        above[0] = 0xee;
        assert!(!is_canonical_y(&above));
        // The sign bit is not part of y.
        let mut signed = below;
        signed[31] |= 0x80;
        assert!(is_canonical_y(&signed));
        assert!(is_canonical_y(&[0; 32]));
    }
}
