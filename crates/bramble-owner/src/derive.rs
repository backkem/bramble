//! What a place derives from the owner secret, and the owner secret a passkey gives.

use alloc::string::String;
use core::fmt::Write as _;

use bramble_membership::{Error, GrantSet, MeshId, NodeId, OwnerKey, OwnerSecret};
use sha2::{Digest as _, Sha256};

use crate::hkdf::hkdf32;

/// The PRF input a passkey is evaluated with for the owner secret (UTF-8, WebAuthn's `prf`
/// extension, `eval.first`). Not the signaller's own input, so its convention never sees it.
pub const PRF_INPUT: &str = "bramble/v1/owner";

/// The HKDF salt of every derivation of this crate.
const SALT: &[u8] = b"bramble-owner-v1";

/// The mesh nonce's domain.
const NONCE: &[u8] = b"bramble-owner mesh nonce\0";

/// The owner secret of a passkey: `HKDF-SHA256(salt "bramble-owner-v1", IKM = prf, info "owner
/// secret")`, where `prf` is the 32-byte PRF output of an assertion with [`PRF_INPUT`] and user
/// verification checked.
pub fn from_passkey(prf: &[u8; 32]) -> OwnerSecret {
    let mut bytes = hkdf32(SALT, prf, b"owner secret");
    let secret = OwnerSecret::from_bytes(&bytes);
    bytes.fill(0);
    secret
}

/// The **signaller root**: `HKDF-SHA256(salt "bramble-owner-v1", IKM = the owner secret, info
/// "signaller root")`, 32 bytes the signaller's passkey convention takes as its root
/// (`PasskeyRoot.fromBytes`, `siggy_passkey::Root::from_bytes`) and derives every room of the
/// tabs from. One-way: it gives nothing of the secret. Treat it as secret: whoever holds it can
/// meet the owner's tabs.
pub fn signaller_root(secret: &OwnerSecret) -> [u8; 32] {
    let mut bytes = secret.to_bytes();
    let root = hkdf32(SALT, &bytes, b"signaller root");
    bytes.fill(0);
    root
}

/// The nonce of the rooted seed of `owner`: `SHA-256("bramble-owner mesh nonce" ‖ 00 ‖ owner)`.
/// A function of the public key, so one key roots one mesh and a tool holding only the owner
/// key can tell which. Not a secret: every member holds the seed.
pub fn mesh_nonce(owner: &OwnerKey) -> [u8; 32] {
    Sha256::new()
        .chain_update(NONCE)
        .chain_update(owner.as_bytes())
        .finalize()
        .into()
}

/// The mesh the owner secret roots: the id of the rooted seed of its owner key and
/// [`mesh_nonce`]. The same wherever the secret is held.
pub fn mesh(secret: &OwnerSecret) -> MeshId {
    GrantSet::root(secret, mesh_nonce(&secret.owner_key())).mesh()
}

/// The admission of `node` into the owner's mesh: the rooted seed and one owner add of `node`
/// whose one parent is the seed (decision 0059). Ed25519 signs deterministically, so the same
/// secret and node give the same bytes every time. Fails with [`Error::OwnerAsNode`] when `node`
/// is the owner key itself.
pub fn admission(secret: &OwnerSecret, node: NodeId) -> Result<GrantSet, Error> {
    GrantSet::admission(secret, mesh_nonce(&secret.owner_key()), node)
}

/// The **mesh mark**: the first 4 bytes of a mesh id as 8 lower-case hex digits, which a page
/// shows and a box's `reply command=enter mesh=…` starts with.
pub fn mesh_mark(mesh: MeshId) -> String {
    let mut mark = String::with_capacity(8);
    for byte in mesh.as_bytes().iter().take(4) {
        // Writing to a `String` cannot fail.
        let _ = write!(mark, "{byte:02x}");
    }
    mark
}

/// The node's admission as its `enter` line takes it: `BRAMBLE-ADMISSION:` and the grant set's
/// bytes in base32 (`bramble-node`'s admission text, decision 0059). Not a secret: it names its
/// node, and admits nobody else. What the owner's tool types to a box, never the secret itself.
pub fn admission_text(secret: &OwnerSecret, node: NodeId) -> Result<String, Error> {
    let mut text = String::from(ADMISSION_PREFIX);
    text.push_str(&crate::base32::encode(&admission(secret, node)?.to_bytes()));
    Ok(text)
}

/// What every admission's text starts with (`bramble-node`'s `admission_text::PREFIX`).
pub const ADMISSION_PREFIX: &str = "BRAMBLE-ADMISSION:";
