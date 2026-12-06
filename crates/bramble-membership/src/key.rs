//! Node identity: an Ed25519 secret key and the public key that names the node.

use alloc::vec::Vec;
use core::fmt;

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};

use crate::Error;
use crate::codec::{GRANT_SIGNATURE, INCARNATION, LEAVING, LINK_PROOF, OWNER_REQUEST, write_hex};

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
    pub(crate) fn sign(&self, domain: &[u8], message: &[u8]) -> [u8; 64] {
        self.0.sign(&concat(domain, message)).to_bytes()
    }

    /// Signs `message` as a **link proof**: the evidence a transport asks of a peer that it
    /// holds the key of the node id it claims, typically over fresh challenges from both ends.
    ///
    /// The signature is under a domain prefix of its own, so a link proof is never a valid
    /// grant or invite signature, whatever `message` holds. What `message` binds (nonces, node
    /// ids, the connection) is the transport's to decide; check it with
    /// [`NodeId::verify_link_proof`].
    pub fn sign_link_proof(&self, message: &[u8]) -> [u8; 64] {
        self.sign(LINK_PROOF, message)
    }

    /// Signs `message` as a node's word that it is **leaving** (decision 0063): what gossip
    /// relays so that every member passes the node over at once. Under a domain prefix of its
    /// own, like a link proof; what `message` binds (the mesh, the node, its incarnation) is
    /// gossip's to decide. Check it with [`NodeId::verify_leaving`].
    pub fn sign_leaving(&self, message: &[u8]) -> [u8; 64] {
        self.sign(LEAVING, message)
    }

    /// Signs `message` as a node's **signed incarnation** (decision 0065): that it runs in an
    /// incarnation, which only it may raise. Under a domain prefix of its own; what `message` binds
    /// (the mesh, the node, the incarnation) is gossip's to decide. Check it with
    /// [`NodeId::verify_incarnation`].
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
    pub(crate) fn verify(
        &self,
        domain: &[u8],
        message: &[u8],
        signature: &[u8; 64],
    ) -> Result<(), Error> {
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

    /// Checks a word of leaving made by this node's key over `message`
    /// ([`SecretKey::sign_leaving`]): a strict Ed25519 signature under its own domain. Fails
    /// with [`Error::BadSignature`] otherwise.
    pub fn verify_leaving(&self, message: &[u8], signature: &[u8; 64]) -> Result<(), Error> {
        self.verify(LEAVING, message, signature)
    }

    /// Checks a signed incarnation made by this node's key over `message`
    /// ([`SecretKey::sign_incarnation`]): a strict Ed25519 signature under its own domain. Fails
    /// with [`Error::BadSignature`] otherwise.
    pub fn verify_incarnation(&self, message: &[u8], signature: &[u8; 64]) -> Result<(), Error> {
        self.verify(INCARNATION, message, signature)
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
/// [`OwnerKey`], is the issuer of the mesh's **rooted seed** ([`GrantSet::root`](crate::GrantSet::root),
/// decision 0059), so every member holds it and can check what the owner signs with no one to ask.
/// It signs two things: **grants** (a rooted seed, and owner adds that admit nodes,
/// [`GrantSet::admit_as_owner`](crate::GrantSet::admit_as_owner)), under the grant signature's
/// domain like every grant; and **requests** to a box (the store interface's, by
/// `bramble-access`, decision 0052) under a domain of their own, so an owner's request is never a
/// valid grant, invite or link proof signature, and none of those is an owner's request. The
/// key is wiped from memory when dropped, and its `Debug` output shows only the public half.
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

    /// Signs a grant's body, as a node's key signs one.
    pub(crate) fn sign_grant(&self, body: &[u8]) -> [u8; 64] {
        self.0.sign(&concat(GRANT_SIGNATURE, body)).to_bytes()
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

    /// Checks a grant's signature by this key, under the grant signature's domain.
    pub(crate) fn verify_grant(&self, body: &[u8], signature: &[u8; 64]) -> Result<(), Error> {
        NodeId(self.0).verify(GRANT_SIGNATURE, body, signature)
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
        // Domain separation: the same key and bytes signed as an invite are not a link proof,
        // and a link proof is not an invite signature.
        let invite = alice.sign(crate::codec::INVITE_SIGNATURE, b"challenges");
        assert_eq!(
            alice.node_id().verify_link_proof(b"challenges", &invite),
            Err(Error::BadSignature)
        );
        assert_eq!(
            alice
                .node_id()
                .verify(crate::codec::INVITE_SIGNATURE, b"challenges", &proof),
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
