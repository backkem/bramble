//! Golden vectors: one fixed scenario, and the exact bytes of each message kind and of an index
//! value.
//!
//! The scenario: nodes 0 and 1 (secret keys 32 bytes `0x01` and `0x02`) are members and linked.
//! Node 0 puts `hello` = `hello, store` (12 bytes) as `text/plain; charset=utf-8`; node 1 takes
//! its copy. Each file in `tests/vectors/` holds, as hex (64 digits per line), the first message
//! of its kind that was sent; `index-value.hex` is the index value of the put (version 2). Each message is also checked against
//! the hand encoder in `common`, written from `docs/protocol.md`. `run.txt` pins a longer run by
//! one hash (see [`long_run`]). Any drift in an encoding or in the machine's behaviour fails
//! these tests.
//!
//! To change the vectors on purpose (a new format version, say), regenerate them and review the
//! diff:
//!
//! ```sh
//! BRAMBLE_REGENERATE_VECTORS=1 cargo test -p bramble-store --test vectors
//! ```

mod common;

use bramble_store::ObjectHash;
use common::*;
use sha2::{Digest as _, Sha256};

const FILES: [(&str, &str); 5] = [
    ("offer.hex", include_str!("vectors/offer.hex")),
    ("status.hex", include_str!("vectors/status.hex")),
    ("fetch.hex", include_str!("vectors/fetch.hex")),
    ("data.hex", include_str!("vectors/data.hex")),
    ("index-value.hex", include_str!("vectors/index-value.hex")),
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

fn regenerate() -> bool {
    std::env::var("BRAMBLE_REGENERATE_VECTORS").is_ok()
}

fn write(name: &str, text: &str) {
    let path = format!("{}/tests/vectors/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::write(path, text).unwrap();
}

#[test]
fn messages_match_their_vectors_and_the_document() {
    let mut net = Net::new(2);
    net.connect_all();
    let bytes = b"hello, store".to_vec();
    let hash = ObjectHash::of(&bytes);
    net.put_typed(0, "hello", bytes.clone(), "text/plain; charset=utf-8");
    net.settle();
    assert!(net.safe().contains(&hash));
    let first = |kind: u8| {
        net.log
            .iter()
            .find(|(_, b)| b[1] == kind)
            .map(|(_, b)| b.clone())
            .unwrap_or_else(|| panic!("no message of kind {kind} was sent"))
    };
    let h = *hash.as_bytes();
    let made = [
        first(1),
        first(2),
        first(3),
        first(4),
        index_value(&h, 12, "text/plain; charset=utf-8"),
    ];
    // Hand-encoded from the document: what the scenario must have sent.
    assert_eq!(made[0], offer(&[h]));
    assert!(made[1] == status(&[(h, false)]) || made[1] == status(&[(h, true)]));
    assert_eq!(made[2], fetch(&[(h, 0, 12)]));
    assert_eq!(made[3], data(&[(h, 0, Some(&bytes))]));
    assert_eq!(
        net.slots[0].map.values().next().unwrap().1.as_deref(),
        Some(made[4].as_slice())
    );
    for ((name, golden), bytes) in FILES.iter().zip(&made) {
        let hex = to_hex(bytes);
        if regenerate() {
            write(name, &hex);
        } else {
            assert_eq!(&hex, golden, "{name} drifted");
        }
    }
}

/// An object of three chunks (decision 0072): `vector` = 2 MiB + 1 bytes of `object("vector")`,
/// put through node 0 of two, node 1's disk full. `chunk-list.hex` is its list (the root: three
/// hashes), `index-value-v3.hex` its index entry, `refusals.hex` the message node 1 sends when
/// its disk does not take the copy. Each is also checked against the hand encoder.
#[test]
fn a_large_object_matches_its_vectors_and_the_document() {
    let mut net = Net::new(2);
    net.slots[1].quota = Some(1_000);
    net.connect_all();
    let bytes = object("vector", (2 << 20) + 1);
    let hash = ObjectHash::of(&bytes);
    net.put(0, "vector", bytes.clone());
    net.settle();
    let (files, root) = files_of(&bytes);
    let root = root.unwrap();
    let list = files[&root].clone();
    assert_eq!(list.len(), 96);
    let value = net.slots[0].map.values().next().unwrap().1.clone().unwrap();
    assert_eq!(
        value,
        index_value_v3(
            hash.as_bytes(),
            bytes.len() as u64,
            root.as_bytes(),
            "application/octet-stream"
        )
    );
    let refused = net
        .log
        .iter()
        .find(|(i, b)| *i == 1 && b[1] == 5)
        .map(|(_, b)| b.clone())
        .expect("node 1 refused");
    assert_eq!(refused, refusals(&[(*hash.as_bytes(), true)]));
    let made = [
        (
            "chunk-list.hex",
            list,
            include_str!("vectors/chunk-list.hex"),
        ),
        (
            "index-value-v3.hex",
            value,
            include_str!("vectors/index-value-v3.hex"),
        ),
        (
            "refusals.hex",
            refused,
            include_str!("vectors/refusals.hex"),
        ),
    ];
    for (name, bytes, golden) in made {
        let hex = to_hex(&bytes);
        if regenerate() {
            write(name, &hex);
        } else {
            assert_eq!(&hex, golden, "{name} drifted");
        }
    }
}

/// A longer run, pinned by one hash over every message sent and every disk at the end: five
/// nodes, sixty puts of up to 90 KiB, overwrites and deletes, a link cut and healed, a crash, a
/// grace period. Native and 32-bit wasm must agree.
#[test]
fn long_run() {
    let mut noise = Vec::new();
    let mut x: u32 = 2026;
    for _ in 0..20_000 {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        noise.push(x >> 8);
    }
    let mut net = Net::new(5).with_noise(noise);
    net.connect_all();
    for n in 0..60usize {
        let size = 1 + (n * 7_919) % 92_000;
        net.put(
            n % 5,
            &format!("k{}", n % 40),
            object(&format!("o{n}"), size),
        );
        for _ in 0..n % 9 {
            net.step();
        }
        if n == 20 {
            net.disconnect(1, 3);
        }
        if n == 30 {
            net.delete(2, "k3");
            net.connect(1, 3);
        }
        if n == 45 {
            net.crash(4);
            net.boot(4);
            net.connect_all();
        }
    }
    net.settle();
    net.advance(net.config.grace + 1);
    let mut h = Sha256::new();
    for (i, bytes) in &net.log {
        h.update((*i as u32).to_be_bytes());
        h.update((bytes.len() as u32).to_be_bytes());
        h.update(bytes);
    }
    for slot in &net.slots {
        for (hash, bytes) in &slot.disk {
            h.update(hash.as_bytes());
            h.update(bytes);
        }
    }
    let hex: String = h.finalize()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if regenerate() {
        write("run.txt", &format!("{hex}\n"));
    } else {
        assert_eq!(hex, include_str!("vectors/run.txt").trim());
    }
}
