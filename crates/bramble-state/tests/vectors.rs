//! Golden vectors: one fixed scenario, and the exact bytes of each message kind and of a
//! stored entry.
//!
//! The scenario: nodes 0 and 1 (secret keys 32 bytes `0x01` and `0x02`) are members. Apart,
//! node 0 writes `mode` = `eco` and its owned key `cpu` = `4`; node 1 writes `n/00` to `n/19`
//! = `x`. A link comes up and they repair; then node 0 deletes `mode`. Each file in
//! `tests/vectors/` holds, as hex (64 digits per line), the first message of its kind (and
//! form) that was sent; `stored.hex` is node 0's stored record for `cpu`. `run.txt` pins a
//! longer run by one hash (see [`long_run`]). Any drift in an encoding or in the machine's
//! behaviour fails these tests.
//!
//! To change the vectors on purpose (a new format version, say), regenerate them and review
//! the diff:
//!
//! ```sh
//! BRAMBLE_REGENERATE_VECTORS=1 cargo test -p bramble-state --test vectors
//! ```

mod common;

use bramble_state::{Change, Output};
use common::*;

const FILES: [(&str, &str); 7] = [
    ("root.hex", include_str!("vectors/root.hex")),
    ("push.hex", include_str!("vectors/push.hex")),
    ("ask-leaf.hex", include_str!("vectors/ask-leaf.hex")),
    ("ask-split.hex", include_str!("vectors/ask-split.hex")),
    ("answer-leaf.hex", include_str!("vectors/answer-leaf.hex")),
    ("answer-split.hex", include_str!("vectors/answer-split.hex")),
    ("stored.hex", include_str!("vectors/stored.hex")),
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

/// The form byte of an ask's first item: after version, kind, count, and the branch (depth
/// and prefix).
fn ask_form(bytes: &[u8]) -> u8 {
    let depth = usize::from(bytes[4]);
    bytes[5 + depth.div_ceil(2)]
}

/// The form byte of an answer's first part.
fn answer_form(bytes: &[u8]) -> u8 {
    bytes[44]
}

fn build() -> (Net, Vec<Vec<u8>>) {
    let mut net = Net::new(2);
    net.put(0, b"mode", b"eco");
    let cpu = owned(&net.id(0), b"cpu");
    net.put(0, &cpu, b"4");
    let many: Vec<Change> = (0..20)
        .map(|i| Change::put(format!("n/{i:02}"), "x"))
        .collect();
    net.write(1, many);
    net.connect(0, 1);
    net.settle();
    net.write(0, vec![Change::delete("mode")]);
    net.settle();
    assert!(net.agree());

    let sent: Vec<Vec<u8>> = net.sent_since(0).into_iter().map(|(_, _, b)| b).collect();
    let first = |f: &dyn Fn(&[u8]) -> bool| sent.iter().find(|b| f(b)).cloned().unwrap();
    let stored = net.log.iter().find_map(|r| match &r.output {
        Output::Store { key, bytes } if r.node == 0 && *key == cpu => Some(bytes.clone()),
        _ => None,
    });
    let vectors = vec![
        first(&|b| kind(b) == ROOT),
        first(&|b| kind(b) == PUSH),
        first(&|b| kind(b) == ASK && ask_form(b) == 2),
        first(&|b| kind(b) == ASK && ask_form(b) == 1),
        first(&|b| kind(b) == ANSWER && b.len() > 44 && answer_form(b) == 2),
        first(&|b| kind(b) == ANSWER && b.len() > 44 && answer_form(b) == 1),
        stored.unwrap(),
    ];
    (net, vectors)
}

#[test]
fn golden_vectors_do_not_drift() {
    let (_, built) = build();
    if std::env::var_os("BRAMBLE_REGENERATE_VECTORS").is_some() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
        std::fs::create_dir_all(&dir).unwrap();
        for ((name, _), bytes) in FILES.iter().zip(&built) {
            std::fs::write(dir.join(name), to_hex(bytes)).unwrap();
        }
        return;
    }
    for ((name, checked_in), bytes) in FILES.iter().zip(&built) {
        assert_eq!(
            checked_in.replace("\r\n", "\n"),
            to_hex(bytes),
            "tests/vectors/{name} has drifted; see this file's docs to regenerate on purpose"
        );
    }
}

/// The hand encoder, written from `docs/protocol.md`, makes the same bytes.
#[test]
fn the_spec_gives_the_same_bytes() {
    let (net, built) = build();
    let zero = net.id(0);
    // The first root: node 0 at link-up, holding its two entries.
    let mode = entry(b"mode", 1, zero.as_bytes(), Some(b"eco"));
    let cpu = entry(&owned(&zero, b"cpu"), 2, zero.as_bytes(), Some(b"4"));
    assert_eq!(built[0], root(digest_of(&[mode, cpu.clone()]), 2, true));
    // The push: node 0's delete, a tombstone at counter 21 (it has seen node 1's 1 to 20).
    assert_eq!(built[1], push(&[entry(b"mode", 21, zero.as_bytes(), None)]));
    assert_eq!(built[6], stored(&cpu));
    // The first split ask is about the root, by one node or the other: a bit per child the
    // asker holds entries in, and for each the first 8 bytes of the XOR of their entry hashes.
    let ones: Vec<(Vec<u8>, Vec<u8>)> = (0..20u64)
        .map(|i| {
            let key = format!("n/{i:02}").into_bytes();
            let e = entry(&key, i + 1, net.id(1).as_bytes(), Some(b"x"));
            (key, e)
        })
        .collect();
    let zeros = vec![
        (
            b"mode".to_vec(),
            entry(b"mode", 1, zero.as_bytes(), Some(b"eco")),
        ),
        (owned(&zero, b"cpu"), cpu.clone()),
    ];
    assert!(built[3] == root_split(&ones) || built[3] == root_split(&zeros));
}

/// An ask with one split item about the root, for these (key, entry) pairs.
fn root_split(entries: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
    let mut children = [[0u8; 32]; 16];
    let mut bits = 0u16;
    for (key, e) in entries {
        let n = usize::from(key_hash(key)[0] >> 4);
        bits |= 1 << n;
        for (c, h) in children[n].iter_mut().zip(entry_hash(e)) {
            *c ^= h;
        }
    }
    let mut ask = vec![V, ASK, 0, 1, 0, 1];
    ask.extend_from_slice(&bits.to_be_bytes());
    for (n, child) in children.iter().enumerate() {
        if bits & (1 << n) != 0 {
            ask.extend_from_slice(&child[..8]);
        }
    }
    ask
}

/// FNV-1a, 64 bits: enough to pin a long run's bytes without another hash.
fn fnv(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

/// A longer fixed run, pinned by one hash over every byte any node sent or stored, in order,
/// with the receiver and time. It runs natively and as wasm, so it checks that the machine
/// gives the same bytes at 32 and 64 bits. Five nodes on a ring: writes everywhere, a split,
/// more writes on both sides, a crash and restart, a heal.
fn long_run() -> u64 {
    let n = 5;
    let ring: Vec<(usize, usize)> = (0..n).map(|i| (i, (i + 1) % n)).collect();
    let noise: Vec<u32> = (0..32u32)
        .map(|i| i.wrapping_mul(2_654_435_761) >> 7)
        .collect();
    let mut net = Net::new(n).with_noise(noise);
    net.connect_all(&ring);
    for i in 0..n {
        let changes: Vec<Change> = (0..200)
            .map(|k| {
                Change::put(
                    format!("k/{}", (k * 7 + i * 3) % 500),
                    [u8::try_from(i).unwrap(); 8],
                )
            })
            .collect();
        net.write(i, changes);
        let fact = owned(&net.id(i), b"facts");
        net.put(i, &fact, b"small");
    }
    net.settle();
    net.cut(1, 2);
    net.cut(3, 4);
    for i in [0, 2] {
        let changes: Vec<Change> = (0..40)
            .map(|k| Change::put(format!("k/{}", k * 11 % 500), [9u8; 8]))
            .collect();
        net.write(i, changes);
        net.write(i, vec![Change::delete(format!("k/{}", i + 1))]);
    }
    net.advance(500);
    net.crash(3);
    net.restart(3);
    net.connect_all(&ring);
    net.settle();
    assert!(net.agree());

    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for record in &net.log {
        fnv(&mut hash, &record.at.to_be_bytes());
        fnv(&mut hash, &[u8::try_from(record.node).unwrap()]);
        match &record.output {
            Output::Send { peer, bytes } => {
                fnv(&mut hash, b"send");
                fnv(&mut hash, peer.as_bytes());
                fnv(&mut hash, bytes);
            }
            Output::Store { key, bytes } => {
                fnv(&mut hash, b"store");
                fnv(&mut hash, key);
                fnv(&mut hash, bytes);
            }
            _ => {}
        }
    }
    hash
}

#[test]
fn a_long_run_gives_the_same_bytes_everywhere() {
    let hash = format!("{:016x}\n", long_run());
    if std::env::var_os("BRAMBLE_REGENERATE_VECTORS").is_some() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors/run.txt");
        std::fs::write(path, hash).unwrap();
        return;
    }
    assert_eq!(
        include_str!("vectors/run.txt").replace("\r\n", "\n"),
        hash,
        "tests/vectors/run.txt has drifted; see this file's docs to regenerate on purpose"
    );
}
