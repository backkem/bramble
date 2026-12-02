//! Node identity: an Ed25519 secret key and the public key that names the node.

use alloc::vec::Vec;
use core::fmt;

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};

use crate::Error;
use crate::codec::{LINK_PROOF, write_hex};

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
