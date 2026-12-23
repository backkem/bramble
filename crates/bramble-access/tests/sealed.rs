//! The sealed values' golden vectors (`tests/vectors/sealed.txt`, copied in `spec/delivery.md`,
//! section 4), through the crate's public face only: the records go into a box's core, the
//! sealed value waits for its version, sealing again with the same 32 random bytes gives the same
//! sealed value and the same version, and each node's sealing key, derived from its secret, opens
//! it.

use bramble_access::hook::{Addresses, Agree, Code, Core, MeshId, Named, NamedId, Sign};
use bramble_access::{DerivedSealingKey, SecretValue, ToSeal};
use ed25519_dalek::{Signer as _, SigningKey};

const FILE: &str = include_str!("vectors/sealed.txt");
/// 2027-01-01, in ms: when the vectors' value was sealed.
const NOW: u64 = 1_798_761_600_000;

struct Key(SigningKey);

impl Sign for Key {
    fn public(&self) -> [u8; 32] {
        self.0.verifying_key().to_bytes()
    }
    fn sign(&self, to_be_signed: &[u8]) -> [u8; 64] {
        self.0.sign(to_be_signed).to_bytes()
    }
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn one(name: &str) -> Vec<u8> {
    let mut found = FILE
        .lines()
        .filter_map(|l| l.strip_prefix(name)?.strip_prefix(' '))
        .map(unhex);
    let v = found.next().unwrap_or_else(|| panic!("no vector {name}"));
    assert!(found.next().is_none(), "{name} twice");
    v
}

fn b32(name: &str) -> [u8; 32] {
    one(name).try_into().unwrap()
}

fn api_key() -> Named<'static> {
    Named {
        scope: Some("default"),
        kind: "secret",
        id: NamedId::Text("api-key"),
        subresource: None,
    }
}

#[test]
fn the_vectors_open_and_seal_again_byte_for_byte() {
    let records: Vec<Vec<u8>> = FILE
        .lines()
        .filter_map(|l| l.strip_prefix("record "))
        .map(unhex)
        .collect();
    assert_eq!(records.len(), 7);
    // The seed's record id is the mesh id; any box's core takes the records.
    let mesh = MeshId::from_bytes(b32("mesh"));
    let mut core = Core::new(
        mesh,
        Box::new(Key(SigningKey::from_bytes(&[0x42; 32]))),
        Addresses::default(),
        NOW - 3_600_000,
    );
    for r in &records {
        core.insert(r).unwrap();
    }
    let sealed = one("sealed");
    let node = |tag: &str| DerivedSealingKey::from_secret(&b32(&format!("node-{tag}-secret")));
    // Its version not held yet: the opener is told to ask again.
    let waits = core.open(NOW, api_key(), &sealed, &node("a"));
    let refusal = waits.result().err().unwrap();
    assert_eq!(refusal.code(), Code::Incomplete);
    // The owner, bramble-owner's fixed secret, seals the same value again with the same draw:
    // the same sealed value and the same version, which the core inserts.
    let owner = Key(SigningKey::from_bytes(&[0x0e; 32]));
    let value = SecretValue::new(one("value")).unwrap();
    let to = [b32("recipient-1-key"), b32("recipient-2-key")];
    let again = core.seal(
        NOW,
        &owner,
        &ToSeal {
            secret: api_key(),
            value: &value,
            to: &to,
        },
        b32("random"),
    );
    let made = again.result().map_err(|r| r.words().to_owned()).unwrap();
    assert_eq!(made.value, sealed);
    assert_eq!(made.record, one("version"));
    assert_eq!(*made.id.as_bytes(), b32("version-id"));
    assert_eq!(*made.value_id.as_bytes(), b32("sealed-id"));
    assert_eq!(made.number, 1);
    let current = core.version(api_key()).unwrap();
    assert_eq!(current.value_id, made.value_id);
    for tag in ["a", "b"] {
        let holder = node(tag);
        assert_eq!(holder.public(), b32(&format!("node-{tag}-seal-pk")));
        let opened = core.open(NOW, api_key(), &sealed, &holder);
        assert_eq!(opened.lines().len(), 1);
        let value = opened.result().map_err(|r| r.words().to_owned()).unwrap();
        assert_eq!(value.expose(), one("value"));
        assert_eq!(value.expose(), one(&format!("open-{tag}-value")));
    }
}
