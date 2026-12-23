//! The owner's admission of a node, for a holder of the owner key that signs elsewhere: the
//! component a page asks for the mesh of its key, for what to sign, and for the admission made
//! from the signatures (decision 0081, "The page").
//!
//! A page holds its owner secret as a non-extractable WebCrypto key, whose signing is a promise;
//! the access core's makers ask a synchronous signer. So an admission is two calls, as
//! `bramble_owner::to_sign` and `bramble_owner::admission_signed` make it: [`to_sign`] gives the
//! seed's and the owner's membership grant's `ToBeSigned`, the page signs each with Ed25519, and
//! [`admission`] makes the admission from the two signatures, which the core's strict verifier
//! checks. The same records as `brambled ctl <dir> enter` makes from a key file: one way of
//! making an admission, two holders of the key.
//!
//! Every value in and out is public. No call takes the owner secret, and the component imports
//! nothing (`wit/admission.wit`; `cargo run -p xtask -- build` refuses it if its build imports
//! anything), so it holds no key and reaches nothing.

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod component;

use bramble_owner::{OwnerKey, ToSign};

/// Why a call made nothing, as its word: `length` (a key or a signature of another length),
/// `bad-key` (not an owner key), `owner-as-node`, or the access core's word for an admission it
/// refuses (`record` for a signature that does not verify).
pub type Refusal = &'static str;

/// `bytes` as `N` bytes, or `length`.
fn exactly<const N: usize>(bytes: &[u8]) -> Result<[u8; N], Refusal> {
    bytes.try_into().map_err(|_| "length")
}

/// The owner key of `bytes`, or why not.
fn owner_key(bytes: &[u8]) -> Result<OwnerKey, Refusal> {
    OwnerKey::from_bytes(exactly(bytes)?).map_err(|_| "bad-key")
}

/// The mesh the owner key `owner` roots: `bramble_owner::mesh_of`, the id of its seed.
pub fn mesh(owner: &[u8]) -> Result<[u8; 32], Refusal> {
    Ok(*bramble_owner::mesh_of(&owner_key(owner)?).as_bytes())
}

/// What the owner key `owner` signs to admit the node `node`: `bramble_owner::to_sign`.
pub fn to_sign(owner: &[u8], node: &[u8]) -> Result<ToSign, Refusal> {
    bramble_owner::to_sign(&owner_key(owner)?, exactly(node)?).map_err(|_| "owner-as-node")
}

/// The admission's text of the node `node` by the owner key `owner`, from the signatures of
/// [`to_sign`]'s seed and grant: `bramble_owner::admission_signed`, refused in its words.
pub fn admission(
    owner: &[u8],
    node: &[u8],
    seed_signature: &[u8],
    grant_signature: &[u8],
) -> Result<String, Refusal> {
    bramble_owner::admission_signed(
        &owner_key(owner)?,
        exactly(node)?,
        exactly(seed_signature)?,
        exactly(grant_signature)?,
    )
    .map(|a| a.text())
    .map_err(|r| r.word())
}
