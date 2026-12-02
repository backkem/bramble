//! Invites: one-time tokens that let a new node in.

use alloc::vec::Vec;
use core::fmt;

use crate::codec::{INVITE_SIGNATURE, Reader, VERSION, write_hex};
use crate::{Error, MeshId, NodeId, SecretKey};

/// A one-time token, signed by a member, that a new node presents to any member to be added.
///
/// It names the mesh, the member that issued it, and a 16-byte token id the caller supplies
/// (normally random). The token is identified by its issuer and token id together. A member
/// that has seen the token used refuses it for any other node; two members that use it at once
/// for two nodes both succeed, and the grant set reports a [`Conflict`](crate::Conflict).
/// Invites travel out of band, so they have their own canonical encoding;
/// [`Invite::as_bytes`] returns exactly the bytes the invite was decoded from or signed as.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Invite {
    bytes: Vec<u8>,
    mesh: MeshId,
    issuer: NodeId,
    token: [u8; 16],
}

impl Invite {
    /// Signs an invite. Infallible: every field has a fixed size.
    pub(crate) fn sign(key: &SecretKey, mesh: MeshId, token: [u8; 16]) -> Self {
        let issuer = key.node_id();
        let mut bytes = Vec::with_capacity(145);
        bytes.push(VERSION);
        bytes.extend_from_slice(mesh.as_bytes());
        bytes.extend_from_slice(issuer.as_bytes());
        bytes.extend_from_slice(&token);
        let signature = key.sign(INVITE_SIGNATURE, &bytes);
        bytes.extend_from_slice(&signature);
        Self {
            bytes,
            mesh,
            issuer,
            token,
        }
    }

    /// Decodes and verifies an invite.
    ///
    /// Checks the format and the signature only. Whether the issuer is a member, and whether
    /// the token is still unused, depends on a grant set and is checked when the invite is used.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut r = Reader::new(bytes);
        let version = r.u8()?;
        if version != VERSION {
            return Err(Error::UnknownVersion(version));
        }
        let mesh = MeshId::from_bytes(r.array()?);
        let issuer = NodeId::from_bytes(r.array()?)?;
        let token = r.array()?;
        let body = r.consumed();
        let signature = r.array()?;
        r.finish()?;
        issuer.verify(INVITE_SIGNATURE, body, &signature)?;
        Ok(Self {
            bytes: bytes.to_vec(),
            mesh,
            issuer,
            token,
        })
    }

    /// The exact encoded bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The mesh this invite is for.
    pub fn mesh(&self) -> MeshId {
        self.mesh
    }

    /// The member that signed it.
    pub fn issuer(&self) -> NodeId {
        self.issuer
    }

    /// The token id chosen by the issuer.
    pub fn token(&self) -> [u8; 16] {
        self.token
    }
}

impl fmt::Debug for Invite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        struct Hex<'a>(&'a [u8]);
        impl fmt::Debug for Hex<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write_hex(f, self.0)
            }
        }
        f.debug_struct("Invite")
            .field("mesh", &self.mesh)
            .field("issuer", &self.issuer)
            .field("token", &Hex(&self.token))
            .finish()
    }
}
