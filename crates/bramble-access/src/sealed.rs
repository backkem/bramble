//! A value sealed to its recipients (`spec/delivery.md`, section 4): the value, the type that
//! holds one and cannot be printed, the derived sealing key, the bytes of kind 16, and what a
//! seal makes: the sealed value and its version (kind 11) in the record set.
//!
//! Who may seal to whom and who may open is the core's, through the evaluator ([`crate::Core`]'s
//! `seal` and `open`); this module only makes and opens the bytes.

use alloc::string::String;
use alloc::vec::Vec;

use zeroize::{Zeroize as _, Zeroizing};

use crate::hook::{Agree, Refusal};
use crate::hpke::{self, Failed};
use crate::model::{MeshId, RecordId};
use crate::record::{MAX_VALUE, Seal, Stanza};

/// A secret's value: bytes no line, refusal, `Debug` output or test's message may hold. It has
/// no `Debug` and no `Display`; its bytes are wiped when it is dropped.
pub struct SecretValue(Zeroizing<Vec<u8>>);

impl SecretValue {
    /// The most bytes a value holds: 1 MiB (`spec/delivery.md`, section 4).
    pub const MAX: usize = MAX_VALUE;

    /// The value `bytes`, or `None` (the bytes wiped) if it is longer than [`SecretValue::MAX`].
    pub fn new(bytes: Vec<u8>) -> Option<SecretValue> {
        let bytes = Zeroizing::new(bytes);
        (bytes.len() <= Self::MAX).then_some(SecretValue(bytes))
    }

    /// The value's bytes, for the one place that puts it on or hands it over.
    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

/// A sealing key derived from a node's or a credential's secret, as `spec/delivery.md`, section
/// 4, derives one: `DeriveKeyPair(HKDF-SHA256(salt = "bramble-access seal key v1", IKM = secret,
/// info = "", L = 32))`. Held by the node or the device, never by the core, which asks it to
/// [`Agree`]. No `Debug`; the private key is wiped when it is dropped. A sealing key need not be
/// derived: any holder of an X25519 key may agree for it.
pub struct DerivedSealingKey {
    private: Zeroizing<[u8; 32]>,
    public: [u8; 32],
}

/// The salt of a sealing key's derivation.
const KEY_SALT: &[u8] = b"bramble-access seal key v1";

impl DerivedSealingKey {
    /// The sealing key of the Ed25519 secret key (its 32-byte seed) `secret`.
    pub fn from_secret(secret: &[u8; 32]) -> DerivedSealingKey {
        let prk = Zeroizing::new(hpke::extract(KEY_SALT, &[secret]));
        let ikm: Zeroizing<[u8; 32]> = Zeroizing::new(hpke::expand(&prk, &[]));
        let (private, public) = hpke::derive_key_pair(&*ikm);
        DerivedSealingKey {
            private: Zeroizing::new(private),
            public,
        }
    }
}

impl Agree for DerivedSealingKey {
    fn public(&self) -> [u8; 32] {
        self.public
    }

    fn agree(&self, enc: &[u8; 32]) -> Option<[u8; 32]> {
        Some(hpke::x25519(&self.private, enc))
    }
}

/// What a seal or an open came to: the core's journal lines for each ask it made, to be written
/// as they are, and the thing made or the refusal. It has no `Debug`, so that a value opened is
/// never printed through it.
pub struct Outcome<T> {
    pub(crate) lines: Vec<String>,
    pub(crate) result: Result<T, Refusal>,
}

impl<T> Outcome<T> {
    /// The journal lines, in the order the asks were made (`spec/hook.md`, section 3).
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// The thing made, or the refusal in the core's words.
    pub fn result(self) -> Result<T, Refusal> {
        self.result
    }
}

/// What a writer seals (`spec/delivery.md`, section 4). Its version is the core's to number: one
/// more than the highest of the secret's versions the box holds.
pub struct ToSeal<'a> {
    /// The secret, as the writer names it: kind `secret`, in its scope.
    pub secret: crate::hook::Named<'a>,
    /// The value.
    pub value: &'a SecretValue,
    /// The recipients' sealing keys, each an X25519 key a principal states (kind 10).
    pub to: &'a [[u8; 32]],
}

/// What a seal made (`spec/delivery.md`, section 4): the secret's new version (kind 11), which the
/// core inserted into its record set, to keep and spread as any record; and the sealed value (kind
/// 16) it names, to put in the store. No `Debug` of the value's bytes: its lengths only.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Sealed {
    /// The version's number: one more than the highest the box held.
    pub number: u64,
    /// The version's record id.
    pub id: RecordId,
    /// The version's bytes.
    pub record: Vec<u8>,
    /// The sealed value's record id, which the version names.
    pub value_id: RecordId,
    /// The sealed value's bytes.
    pub value: Vec<u8>,
}

impl core::fmt::Debug for Sealed {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Sealed")
            .field("number", &self.number)
            .field("id", &self.id)
            .field("record_len", &self.record.len())
            .field("value_id", &self.value_id)
            .field("value_len", &self.value.len())
            .finish()
    }
}

/// A secret's current version, as the record set has it ([`crate::hook::Core::version`]): of the
/// versions that stand, the one no other has in its past; of several that did not see each other,
/// the first by the issuer's rank, then by record id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SecretVersion {
    /// Its number.
    pub number: u64,
    /// Its record id (kind 11).
    pub id: RecordId,
    /// The record id of the sealed value it names (kind 16): what to fetch and open.
    pub value_id: RecordId,
}

/// The binding of one value: `"bramble-access seal v1" 00 ‖ mesh id ‖ secret id ‖ version`, to
/// which a recipient's key is added for its `info`.
pub(crate) fn info_0(mesh: MeshId, secret: &[u8; 32], version: u64) -> Vec<u8> {
    [
        b"bramble-access seal v1\0".as_slice(),
        &mesh.0,
        secret,
        &version.to_be_bytes(),
    ]
    .concat()
}

/// The salt under which one draw of 32 random bytes gives the content key and each recipient's
/// `ikmE`: what the writer draws, said once so that a seal is a function of its inputs.
const DRAW_SALT: &[u8] = b"bramble-access seal draw v1";

/// The content key and the recipients' `ikmE` drawn from `random`: `K = Expand(prk, "content")`,
/// `ikmE_r = Expand(prk, "recipient" ‖ key_r)`, `prk = Extract(DRAW_SALT, random)`.
pub(crate) fn drawn(
    random: &[u8; 32],
    keys: &[[u8; 32]],
) -> (Zeroizing<[u8; 32]>, Vec<Zeroizing<[u8; 32]>>) {
    let prk = Zeroizing::new(hpke::extract(DRAW_SALT, &[random]));
    let k = Zeroizing::new(hpke::expand(&prk, &[b"content"]));
    let each = keys
        .iter()
        .map(|key| Zeroizing::new(hpke::expand(&prk, &[b"recipient", key])))
        .collect();
    (k, each)
}

/// The claim `seal` of `value` sealed to `keys` (ascending, each once): the content key and each
/// `ikmE` drawn from `random`. `None` if a key is of small order (an all-zero agreement).
pub(crate) fn seal(
    mesh: MeshId,
    secret: &[u8; 32],
    version: u64,
    value: &SecretValue,
    keys: &[[u8; 32]],
    random: &[u8; 32],
) -> Option<Seal> {
    let (k, each) = drawn(random, keys);
    let base = info_0(mesh, secret, version);
    let mut recipients = Vec::new();
    for (key, ikm_e) in keys.iter().zip(each.iter()) {
        let info = [base.as_slice(), key].concat();
        let (enc, wrapped) = hpke::seal_base(key, &info, b"", &*k, &**ikm_e).ok()?;
        recipients.push(Stanza {
            key: *key,
            enc,
            wrapped: wrapped.try_into().ok()?,
        });
    }
    let ciphertext = hpke::aead_seal(&k, &[0; 12], &base, value.expose());
    Some(Seal {
        version,
        recipients,
        ciphertext,
    })
}

/// Opens `seal`'s value for the holder of one of its recipients' keys: `K` from its stanza, then
/// the value.
pub(crate) fn open(
    mesh: MeshId,
    secret: &[u8; 32],
    seal: &Seal,
    holder: &dyn Agree,
) -> Result<SecretValue, Failed> {
    let key = holder.public();
    let stanza = seal
        .recipients
        .iter()
        .find(|s| s.key == key)
        .ok_or(Failed::Open)?;
    let base = info_0(mesh, secret, seal.version);
    let info = [base.as_slice(), &key].concat();
    let mut k = hpke::open_base(&stanza.enc, holder, &info, b"", &stanza.wrapped)?;
    let k32: Result<Zeroizing<[u8; 32]>, _> = k.as_slice().try_into().map(Zeroizing::new);
    k.zeroize();
    let k32 = k32.map_err(|_| Failed::Open)?;
    let value = hpke::aead_open(&k32, &[0; 12], &base, &seal.ciphertext)?;
    SecretValue::new(value).ok_or(Failed::Open)
}
