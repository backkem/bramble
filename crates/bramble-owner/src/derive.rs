//! What a place derives from the owner secret, and the owner secret a passkey gives.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::fmt::{self, Write as _};

use bramble_access::hook::{Admission, BadText, Issuer, MeshId, RecordId, Sign};
use bramble_keys::{OwnerKey, OwnerSecret};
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
    nonce(owner.as_bytes())
}

/// [`mesh_nonce`] of the owner key's bytes.
fn nonce(owner: &[u8; 32]) -> [u8; 32] {
    Sha256::new()
        .chain_update(NONCE)
        .chain_update(owner)
        .finalize()
        .into()
}

/// The owner secret as the access core's signer of records.
struct Signer<'a>(&'a OwnerSecret);

impl Sign for Signer<'_> {
    fn public(&self) -> [u8; 32] {
        *self.0.owner_key().as_bytes()
    }

    fn sign(&self, to_be_signed: &[u8]) -> [u8; 64] {
        self.0.sign_record(to_be_signed)
    }
}

/// The seed of the owner's mesh (`spec/records.md`, section 4, kind 1): the access core's seed
/// record of the owner key and [`mesh_nonce`], signed by the secret, and the mesh id it names.
/// The same bytes wherever the secret is held: Ed25519 signs deterministically.
pub fn seed(secret: &OwnerSecret) -> (MeshId, Vec<u8>) {
    let signer = Signer(secret);
    bramble_access::hook::seed(&signer, mesh_nonce(&secret.owner_key()))
}

/// The mesh the owner secret roots: the id of [`seed`]. The same wherever the secret is held.
pub fn mesh(secret: &OwnerSecret) -> MeshId {
    seed(secret).0
}

/// The mesh the owner key roots, from the public key alone: [`mesh`] of its secret, which no
/// signature enters (`bramble_access::hook::seed_mesh`). What a box crossing from its old rooted
/// seed awaits (decision 0081, section 4).
pub fn mesh_of(owner: &OwnerKey) -> MeshId {
    bramble_access::hook::seed_mesh(*owner.as_bytes(), mesh_nonce(owner))
}

/// A node that is the owner key itself, which no admission admits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnerAsNode;

impl fmt::Display for OwnerAsNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the node's key is the owner key")
    }
}

/// The admission of `node` (its node key's 32 bytes) into the owner's mesh, as the access core
/// takes it (decision 0081): [`seed`] and the owner's membership grant of `node`, whose one
/// parent is the seed, made by the core's makers and signed by the secret. The same secret and
/// node give the same bytes every time. Fails when `node` is the owner key itself, and in the core's
/// words when it refuses the records (32 bytes that are no node key: a mistyped id).
pub fn admission(secret: &OwnerSecret, node: [u8; 32]) -> Result<Admission, Refused> {
    let (seed, grant) = records(&Signer(secret), node)?;
    Admission::new(alloc::vec![seed, grant]).map_err(Refused::Text)
}

/// The seed and the owner's membership grant of `node`, made by the core's makers with `signer`,
/// whose public key is the owner key. The one way an admission's records are made, whoever
/// signs: the secret ([`admission`]) or a holder that signs elsewhere ([`to_sign`],
/// [`admission_signed`]).
fn records(signer: &dyn Sign, node: [u8; 32]) -> Result<(Vec<u8>, Vec<u8>), OwnerAsNode> {
    let owner = signer.public();
    if node == owner {
        return Err(OwnerAsNode);
    }
    let (mesh, seed) = bramble_access::hook::seed(signer, nonce(&owner));
    // The grant's one parent is the seed, whose record id is the mesh id (`spec/records.md`,
    // section 4): it covers no signature, so a signer that answers later names it too.
    let parent = RecordId::from_bytes(*mesh.as_bytes());
    let grant = Issuer::owner(mesh, signer).membership(node, None, &[parent]);
    Ok((seed, grant))
}

/// What the owner signs to admit a node, when the owner secret is held where this crate cannot
/// sign with it (a page's non-extractable WebCrypto key, decision 0081, "The page"): the mesh, and
/// the two `ToBeSigned` (`spec/records.md`, section 2) of the seed and of the owner's membership
/// grant, each to be signed with Ed25519, pure, by the owner key. Not a secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToSign {
    /// The mesh the owner key roots ([`mesh_of`]).
    pub mesh: MeshId,
    /// The seed's `ToBeSigned`.
    pub seed: Vec<u8>,
    /// The membership grant's `ToBeSigned`.
    pub grant: Vec<u8>,
}

/// Why [`admission_signed`] made no admission: the node is the owner key, or the records the
/// signatures complete are not an admission (a signature that does not verify is
/// `BadText::Record`), in the core's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refused {
    /// The node's key is the owner key.
    OwnerAsNode,
    /// The core refused the records: its reason.
    Text(BadText),
}

impl Refused {
    /// Its word in a line or an answer: `owner-as-node`, or the core's word.
    pub fn word(self) -> &'static str {
        match self {
            Refused::OwnerAsNode => "owner-as-node",
            Refused::Text(t) => t.word(),
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::OwnerAsNode => OwnerAsNode.fmt(f),
            Refused::Text(t) => t.fmt(f),
        }
    }
}

impl From<OwnerAsNode> for Refused {
    fn from(_: OwnerAsNode) -> Refused {
        Refused::OwnerAsNode
    }
}

/// A signer that holds no key: it writes down what it is asked to sign and answers each
/// `ToBeSigned` it was given a signature for with that signature, anything else with 64 zero
/// bytes (which no strict verifier takes).
struct Elsewhere<'a> {
    owner: [u8; 32],
    given: &'a [(&'a [u8], [u8; 64])],
    asked: RefCell<Vec<Vec<u8>>>,
}

impl Sign for Elsewhere<'_> {
    fn public(&self) -> [u8; 32] {
        self.owner
    }

    fn sign(&self, to_be_signed: &[u8]) -> [u8; 64] {
        self.asked.borrow_mut().push(to_be_signed.to_vec());
        self.given
            .iter()
            .find(|(asked, _)| *asked == to_be_signed)
            .map_or([0; 64], |(_, signature)| *signature)
    }
}

/// What the owner key `owner` signs to admit `node` (decision 0081, "The page", the first of two
/// calls): the core's makers run with a signer that holds no key, writes down what it is asked to
/// sign and answers zeros; what they made is dropped. No maker reads a clock or random bytes, and a
/// grant's parent is the seed's id, which covers no signature, so [`admission_signed`] makes the
/// same records again. Fails when `node` is the owner key itself.
pub fn to_sign(owner: &OwnerKey, node: [u8; 32]) -> Result<ToSign, OwnerAsNode> {
    let signer = Elsewhere {
        owner: *owner.as_bytes(),
        given: &[],
        asked: RefCell::new(Vec::new()),
    };
    records(&signer, node)?;
    let mut asked = signer.asked.into_inner().into_iter();
    // The makers ask for the seed's signature, then the grant's: two, always.
    match (asked.next(), asked.next(), asked.next()) {
        (Some(seed), Some(grant), None) => Ok(ToSign {
            mesh: mesh_of(owner),
            seed,
            grant,
        }),
        _ => Err(OwnerAsNode),
    }
}

/// The admission of `node` by the owner key `owner`, from the two signatures of [`to_sign`]'s
/// `ToBeSigned` made where the key is held (the second call): the same makers run again with a
/// signer that answers each `ToBeSigned` with the signature given for it, then the core's
/// `Admission::new`, which opens every record under its strict verifier. A signature that does
/// not verify is refused there, in the core's words, and no admission is made.
pub fn admission_signed(
    owner: &OwnerKey,
    node: [u8; 32],
    seed_signature: [u8; 64],
    grant_signature: [u8; 64],
) -> Result<Admission, Refused> {
    let asked = to_sign(owner, node)?;
    let given = [
        (asked.seed.as_slice(), seed_signature),
        (asked.grant.as_slice(), grant_signature),
    ];
    let signer = Elsewhere {
        owner: *owner.as_bytes(),
        given: &given,
        asked: RefCell::new(Vec::new()),
    };
    let (seed, grant) = records(&signer, node)?;
    Admission::new(alloc::vec![seed, grant]).map_err(Refused::Text)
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

/// The node's admission as its `enter` line takes it: the access core's admission text,
/// `BRAMBLE-ADMISSION:` and its records (`spec/records.md`, section 8). Not a secret: it names
/// its node, and admits nobody else. What the owner's tool types to a box, never the secret
/// itself.
pub fn admission_text(secret: &OwnerSecret, node: [u8; 32]) -> Result<String, Refused> {
    Ok(admission(secret, node)?.text())
}

/// What every admission's text starts with (the access core's `Admission`).
pub const ADMISSION_PREFIX: &str = "BRAMBLE-ADMISSION:";
