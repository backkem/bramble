//! The component's calls against `bramble-owner`'s vectors, its laws, and its world: nothing
//! imported, no call that takes a secret (decision 0081, "The page").

use bramble_admission::{admission, mesh, to_sign};
use bramble_keys::{OwnerSecret, SecretKey};
use proptest::prelude::*;

/// `bramble-owner`'s `derived.txt`: the secret `0e`×32's mesh, the node of `02`×32's admission,
/// and what a holder that signs elsewhere is given to sign and signs.
fn derived(name: &str) -> String {
    include_str!("../../../crates/bramble-owner/tests/vectors/derived.txt")
        .lines()
        .find_map(|l| l.strip_prefix(name)?.strip_prefix(' '))
        .unwrap_or_else(|| panic!("derived.txt has no {name}"))
        .to_owned()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn the_vectors_hold() {
    let owner = unhex(&derived("owner-key"));
    let node = unhex(&derived("node"));
    assert_eq!(mesh(&owner).unwrap().to_vec(), unhex(&derived("mesh")));
    let asked = to_sign(&owner, &node).unwrap();
    assert_eq!(asked.mesh.as_bytes().to_vec(), unhex(&derived("mesh")));
    assert_eq!(asked.seed, unhex(&derived("seed-to-sign")));
    assert_eq!(asked.grant, unhex(&derived("grant-to-sign")));
    let seed = unhex(&derived("seed-signature"));
    let grant = unhex(&derived("grant-signature"));
    assert_eq!(
        admission(&owner, &node, &seed, &grant).unwrap(),
        derived("admission-text")
    );
    // One bit of either signature flipped: the core's strict verifier refuses it, in its word.
    for (k, which) in [0usize, 1].into_iter().enumerate() {
        let (mut s, mut g) = (seed.clone(), grant.clone());
        if which == 0 {
            s[7] ^= 0x10
        } else {
            g[40] ^= 0x01
        }
        assert_eq!(admission(&owner, &node, &s, &g), Err("record"), "case {k}");
    }
}

#[test]
fn refusals_are_words() {
    let owner = unhex(&derived("owner-key"));
    let node = unhex(&derived("node"));
    let sig = [0u8; 64];
    assert_eq!(mesh(&owner[..31]), Err("length"));
    assert_eq!(mesh(&[0xff; 32]).err(), Some("bad-key"));
    assert_eq!(to_sign(&owner, &node[..31]).err(), Some("length"));
    assert_eq!(to_sign(&owner, &owner).err(), Some("owner-as-node"));
    assert_eq!(admission(&owner, &node, &sig[..63], &sig), Err("length"));
    assert_eq!(admission(&owner, &owner, &sig, &sig), Err("owner-as-node"));
    // Zeros, as a holder that never signed would give: no admission.
    assert_eq!(admission(&owner, &node, &sig, &sig), Err("record"));
}

/// The world exports the owner's calls and imports nothing; every parameter of every call is one
/// of four public things, and none is a secret.
#[test]
fn the_world_imports_nothing_and_takes_no_secret() {
    let wit = include_str!("../wit/admission.wit");
    let code: Vec<&str> = wit
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("//"))
        .collect();
    assert!(!code.iter().any(|l| l.starts_with("import ")), "{wit}");
    let world: Vec<&&str> = code
        .iter()
        .skip_while(|l| !l.starts_with("world "))
        .collect();
    assert_eq!(world.iter().filter(|l| l.starts_with("export ")).count(), 1);
    let calls: Vec<&&str> = code.iter().filter(|l| l.contains(": func(")).collect();
    assert_eq!(calls.len(), 3, "{calls:?}");
    for call in calls {
        let params = call
            .split_once("func(")
            .and_then(|(_, p)| p.split_once(')'))
            .unwrap()
            .0;
        for param in params.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let name = param.split(':').next().unwrap().trim();
            assert!(
                ["owner-key", "node", "seed-signature", "grant-signature"].contains(&name),
                "{call}: {name}"
            );
        }
        assert!(!call.contains("secret"), "{call}");
    }
}

proptest! {
    /// For any owner secret and node, the two calls signed with the secret make the admission
    /// `bramble-owner` makes with the secret, byte for byte.
    #[test]
    fn two_calls_make_the_owners_admission(s in any::<[u8; 32]>(), n in any::<[u8; 32]>()) {
        let secret = OwnerSecret::from_bytes(&s);
        let owner = *secret.owner_key().as_bytes();
        let node = *SecretKey::from_bytes(&n).node_id().as_bytes();
        prop_assume!(node != owner);
        let asked = to_sign(&owner, &node).unwrap();
        let text = admission(
            &owner,
            &node,
            &secret.sign_record(&asked.seed),
            &secret.sign_record(&asked.grant),
        )
        .unwrap();
        prop_assert_eq!(text, bramble_owner::admission_text(&secret, node).unwrap());
        prop_assert_eq!(mesh(&owner).unwrap(), *bramble_owner::mesh(&secret).as_bytes());
    }
}
