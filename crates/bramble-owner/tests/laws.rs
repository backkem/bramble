//! The laws of the owner secret's text and derivations (decision 0064), as property tests.

use bramble_membership::SecretKey;
use bramble_owner::{
    OwnerSecret, PREFIX, ROOT_PREFIX, ROOT_TEXT_LEN, RootTextError, TEXT_LEN, admission, decode,
    decode_root, encode, encode_root, mesh, mesh_mark, mesh_nonce, signaller_root,
};
use proptest::prelude::*;

const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

proptest! {
    /// Every secret has one text, of the one length, and it decodes back to the secret.
    #[test]
    fn the_text_round_trips(bytes in any::<[u8; 32]>()) {
        let secret = OwnerSecret::from_bytes(&bytes);
        let text = encode(&secret);
        prop_assert_eq!(text.len(), TEXT_LEN);
        prop_assert!(text.starts_with(PREFIX));
        prop_assert_eq!(decode(&text).unwrap().to_bytes(), bytes);
    }

    /// No string decodes but a canonical text: whatever decodes encodes back to itself.
    /// Nothing panics.
    #[test]
    fn only_the_canonical_text_decodes(text in ".{0,120}") {
        if let Ok(secret) = decode(&text) {
            prop_assert_eq!(encode(&secret), text);
        }
    }

    /// Strings built of the prefix and the alphabet, of any length: still only canonical texts.
    #[test]
    fn near_texts_decode_only_when_canonical(body in proptest::collection::vec(0usize..32, 0..70)) {
        let text: String = PREFIX.chars().chain(body.iter().map(|&i| char::from(ALPHABET[i]))).collect();
        if let Ok(secret) = decode(&text) {
            prop_assert_eq!(encode(&secret), text);
        }
    }

    /// One character changed, removed or added is refused: never another key.
    #[test]
    fn a_damaged_text_is_refused(
        bytes in any::<[u8; 32]>(),
        at in 0usize..60,
        to in 0usize..32,
        what in 0u8..3,
    ) {
        let text = encode(&OwnerSecret::from_bytes(&bytes));
        let mut body: Vec<u8> = text[PREFIX.len()..].bytes().collect();
        match what {
            0 => {
                prop_assume!(body[at] != ALPHABET[to]);
                body[at] = ALPHABET[to];
            }
            1 => {
                body.remove(at);
            }
            _ => body.insert(at, ALPHABET[to]),
        }
        let damaged = format!("{PREFIX}{}", String::from_utf8(body).unwrap());
        prop_assert!(decode(&damaged).is_err(), "{damaged}");
    }

    /// The admission a node makes from a decoded text is of the secret's mesh, holds the owner
    /// key, and makes that node its one member; the same secret and node give the same bytes.
    #[test]
    fn an_admission_from_the_text_is_of_the_secrets_mesh(
        bytes in any::<[u8; 32]>(),
        node in any::<[u8; 32]>(),
    ) {
        let secret = OwnerSecret::from_bytes(&bytes);
        let node = SecretKey::from_bytes(&node).node_id();
        let decoded = decode(&encode(&secret)).unwrap();
        let set = admission(&decoded, node).unwrap();
        prop_assert_eq!(set.mesh(), mesh(&secret));
        prop_assert_eq!(set.owner(), Some(secret.owner_key()));
        let members = set.resolve();
        prop_assert_eq!(members.len(), 1);
        prop_assert!(members.contains(&node));
        prop_assert_eq!(admission(&secret, node).unwrap().to_bytes(), set.to_bytes());
    }

    /// Two secrets: two owner keys, two nonces, two meshes, two signaller roots.
    #[test]
    fn two_secrets_two_meshes(a in any::<[u8; 32]>(), b in any::<[u8; 32]>()) {
        prop_assume!(a != b);
        let (a, b) = (OwnerSecret::from_bytes(&a), OwnerSecret::from_bytes(&b));
        prop_assert_ne!(mesh_nonce(&a.owner_key()), mesh_nonce(&b.owner_key()));
        prop_assert_ne!(mesh(&a), mesh(&b));
        prop_assert_ne!(signaller_root(&a), signaller_root(&b));
        prop_assert_eq!(mesh_mark(mesh(&a)).len(), 8);
        prop_assert!(mesh(&a).to_string().starts_with(&mesh_mark(mesh(&a))));
    }

    /// Every signaller root has one text, of the one length, and it decodes back (decision 0067).
    #[test]
    fn the_root_text_round_trips(bytes in any::<[u8; 32]>()) {
        let text = encode_root(&bytes);
        prop_assert_eq!(text.len(), ROOT_TEXT_LEN);
        prop_assert!(text.starts_with(ROOT_PREFIX));
        prop_assert_eq!(decode_root(&text), Ok(bytes));
    }

    /// No string decodes as a root but a canonical root text; nothing panics.
    #[test]
    fn only_the_canonical_root_text_decodes(text in ".{0,120}") {
        if let Ok(root) = decode_root(&text) {
            prop_assert_eq!(encode_root(&root), text);
        }
    }

    /// The two texts are never taken for each other: the secret's is no root, the root's no
    /// secret, and the body of one under the other's prefix fails the check.
    #[test]
    fn a_root_text_is_never_a_secret(bytes in any::<[u8; 32]>()) {
        let secret = encode(&OwnerSecret::from_bytes(&bytes));
        let root = encode_root(&bytes);
        prop_assert_eq!(decode_root(&secret), Err(RootTextError::NotARoot));
        prop_assert!(decode(&root).is_err());
        let swapped = format!("{ROOT_PREFIX}{}", &secret[PREFIX.len()..]);
        prop_assert_eq!(decode_root(&swapped), Err(RootTextError::BadCheck));
    }
}
