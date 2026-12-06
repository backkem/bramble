//! Golden vectors: fixed inputs, and the exact bytes and ids they must produce.
//!
//! The files in `tests/vectors/` hold a seed, an invite, an add, a remove and a small grant
//! set as hex (64 digits per line), and `ids.txt` holds their grant ids, the mesh id and the
//! grant set digest. Any drift in the encoding, the signatures or the ids fails this test.
//!
//! To change the vectors on purpose (a new format version, say), regenerate them and review
//! the diff:
//!
//! ```sh
//! BRAMBLE_REGENERATE_VECTORS=1 cargo test -p bramble-membership --test vectors
//! ```
//!
//! Inputs: secret keys of 32 bytes `0x01` (the founder) and `0x02`, seed nonce of 32 bytes
//! `0x5e`, invite token of 16 bytes `0x70`; for the rooted mesh (decision 0059: `root.hex`,
//! `owner-add.hex`, `admission.hex`), the owner key's secret of 32 bytes `0x0e`, the same nonce,
//! and the subject `0x02`'s node id; the admission is the rooted seed and that owner add.

mod common;

use bramble_membership::{Grant, GrantKind, GrantSet, Invite, Issuer, OwnerSecret};
use common::{NONCE, forge_remove, key, node};

const FILES: [(&str, &str); 9] = [
    ("seed.hex", include_str!("vectors/seed.hex")),
    ("invite.hex", include_str!("vectors/invite.hex")),
    ("add.hex", include_str!("vectors/add.hex")),
    ("remove.hex", include_str!("vectors/remove.hex")),
    ("grant-set.hex", include_str!("vectors/grant-set.hex")),
    ("root.hex", include_str!("vectors/root.hex")),
    ("owner-add.hex", include_str!("vectors/owner-add.hex")),
    ("admission.hex", include_str!("vectors/admission.hex")),
    ("ids.txt", include_str!("vectors/ids.txt")),
];

fn to_hex(bytes: &[u8]) -> String {
    let digits: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let mut out = String::new();
    for line in digits.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(line).unwrap());
        out.push('\n');
    }
    out
}

fn from_hex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

/// Builds every vector from its fixed inputs, in the order of `FILES`.
fn build() -> [String; 9] {
    let mut set = GrantSet::claim(&key(1), NONCE);
    let invite = set.invite(&key(1), [0x70; 16]).unwrap();
    let add = set.admit(&key(1), &invite, node(2)).unwrap();
    let seed = set.iter().next().unwrap().clone();
    let remove = Grant::decode(&forge_remove(1, set.mesh(), &[add.id()], node(2))).unwrap();
    let admission =
        GrantSet::admission(&OwnerSecret::from_bytes(&[0x0e; 32]), NONCE, node(2)).unwrap();
    let root = admission.iter().next().unwrap().clone();
    let owner_add = admission.iter().nth(1).unwrap().clone();
    let ids = format!(
        "seed {}\nadd {}\nremove {}\nmesh {}\ngrant-set-digest {}\nroot {}\nowner-add {}\nrooted-mesh {}\nadmission-digest {}\n",
        seed.id(),
        add.id(),
        remove.id(),
        set.mesh(),
        set.digest(),
        root.id(),
        owner_add.id(),
        admission.mesh(),
        admission.digest(),
    );
    [
        to_hex(seed.as_bytes()),
        to_hex(invite.as_bytes()),
        to_hex(add.as_bytes()),
        to_hex(remove.as_bytes()),
        to_hex(&set.to_bytes()),
        to_hex(root.as_bytes()),
        to_hex(owner_add.as_bytes()),
        to_hex(&admission.to_bytes()),
        ids,
    ]
}

#[test]
fn golden_vectors_do_not_drift() {
    let built = build();
    if std::env::var_os("BRAMBLE_REGENERATE_VECTORS").is_some() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
        std::fs::create_dir_all(&dir).unwrap();
        for ((name, _), content) in FILES.iter().zip(&built) {
            std::fs::write(dir.join(name), content).unwrap();
        }
        return;
    }
    for ((name, checked_in), content) in FILES.iter().zip(&built) {
        assert_eq!(
            checked_in.replace("\r\n", "\n"),
            *content,
            "tests/vectors/{name} has drifted; see this file's docs to regenerate on purpose"
        );
    }
}

/// The checked-in bytes decode on their own, to the values and ids recorded beside them.
#[test]
fn golden_vectors_decode() {
    if std::env::var_os("BRAMBLE_REGENERATE_VECTORS").is_some() {
        // The files were read at compile time, before this run rewrote them.
        return;
    }
    let [
        seed,
        invite,
        add,
        remove,
        set,
        root,
        owner_add,
        admission,
        ids,
    ] = FILES.map(|(_, text)| text);
    let id = |name: &str| {
        ids.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix(' '))
            .unwrap()
            .to_owned()
    };
    let seed = Grant::decode(&from_hex(seed)).unwrap();
    let invite = Invite::decode(&from_hex(invite)).unwrap();
    let add = Grant::decode(&from_hex(add)).unwrap();
    let remove = Grant::decode(&from_hex(remove)).unwrap();
    let set = GrantSet::decode(&from_hex(set)).unwrap();

    assert_eq!(seed.id().to_string(), id("seed"));
    assert_eq!(add.id().to_string(), id("add"));
    assert_eq!(remove.id().to_string(), id("remove"));
    assert_eq!(set.mesh().to_string(), id("mesh"));
    assert_eq!(set.digest().to_string(), id("grant-set-digest"));

    assert!(matches!(seed.kind(), GrantKind::Seed { nonce, .. } if *nonce == NONCE));
    assert_eq!(invite.token(), [0x70; 16]);
    assert!(
        matches!(add.kind(), GrantKind::Add { subject, invite: used, .. } if *subject == node(2) && *used == invite)
    );
    assert!(matches!(remove.kind(), GrantKind::Remove { subject, .. } if *subject == node(2)));
    assert_eq!(set.iter().cloned().collect::<Vec<_>>(), [seed, add]);

    let owner = OwnerSecret::from_bytes(&[0x0e; 32]).owner_key();
    let root = Grant::decode(&from_hex(root)).unwrap();
    let owner_add = Grant::decode(&from_hex(owner_add)).unwrap();
    let admission = GrantSet::decode(&from_hex(admission)).unwrap();
    assert_eq!(root.id().to_string(), id("root"));
    assert_eq!(owner_add.id().to_string(), id("owner-add"));
    assert_eq!(admission.mesh().to_string(), id("rooted-mesh"));
    assert_eq!(admission.digest().to_string(), id("admission-digest"));
    assert!(matches!(root.kind(), GrantKind::Root { nonce, .. } if *nonce == NONCE));
    assert_eq!(root.issuer(), Issuer::Owner(owner));
    assert!(matches!(owner_add.kind(), GrantKind::OwnerAdd { subject, .. } if *subject == node(2)));
    assert_eq!(admission.owner(), Some(owner));
    assert_eq!(
        admission.iter().cloned().collect::<Vec<_>>(),
        [root, owner_add]
    );
    assert_eq!(from_hex(FILES[7].1).len(), 341);
}
