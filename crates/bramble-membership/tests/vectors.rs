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
//! `0x5e`, invite token of 16 bytes `0x70`.

mod common;

use bramble_membership::{Grant, GrantKind, GrantSet, Invite};
use common::{NONCE, forge_remove, key, node};

const FILES: [(&str, &str); 6] = [
    ("seed.hex", include_str!("vectors/seed.hex")),
    ("invite.hex", include_str!("vectors/invite.hex")),
    ("add.hex", include_str!("vectors/add.hex")),
    ("remove.hex", include_str!("vectors/remove.hex")),
    ("grant-set.hex", include_str!("vectors/grant-set.hex")),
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
fn build() -> [String; 6] {
    let mut set = GrantSet::claim(&key(1), NONCE);
    let invite = set.invite(&key(1), [0x70; 16]).unwrap();
    let add = set.admit(&key(1), &invite, node(2)).unwrap();
    let seed = set.iter().next().unwrap().clone();
    let remove = Grant::decode(&forge_remove(1, set.mesh(), &[add.id()], node(2))).unwrap();
    let ids = format!(
        "seed {}\nadd {}\nremove {}\nmesh {}\ngrant-set-digest {}\n",
        seed.id(),
        add.id(),
        remove.id(),
        set.mesh(),
        set.digest(),
    );
    [
        to_hex(seed.as_bytes()),
        to_hex(invite.as_bytes()),
        to_hex(add.as_bytes()),
        to_hex(remove.as_bytes()),
        to_hex(&set.to_bytes()),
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
    let [seed, invite, add, remove, set, ids] = FILES.map(|(_, text)| text);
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
}
