//! Golden vectors: one fixed scenario, and the exact bytes of each message kind and of the
//! stored state it produces.
//!
//! The scenario: node 0 (secret key 32 bytes `0x01`) claims with nonce 32 bytes `0x5e` and
//! invites with token 16 bytes `0x70`; node 1 (key `0x02`) joins with that invite over a link
//! to node 0, at time 0; one second passes. Then node 2 (key `0x03`) presents the same invite
//! to node 0 and is refused; then node 1 leaves. Each file in `tests/vectors/` holds the first
//! message of its kind that was sent, as hex (64 digits per line); `stored.hex` is node 0's
//! stored state at the end. `run.txt` pins a longer run by one hash (see [`long_run`]). Any
//! drift in an encoding or in the machine's behaviour fails these tests.
//!
//! To change the vectors on purpose (a new format version, say), regenerate them and review
//! the diff:
//!
//! ```sh
//! BRAMBLE_REGENERATE_VECTORS=1 cargo test -p bramble-gossip --test vectors
//! ```

mod common;

use common::*;

const FILES: [(&str, &str); 10] = [
    ("hello.hex", include_str!("vectors/hello.hex")),
    ("digest.hex", include_str!("vectors/digest.hex")),
    ("ids.hex", include_str!("vectors/ids.hex")),
    ("grants.hex", include_str!("vectors/grants.hex")),
    ("heartbeat.hex", include_str!("vectors/heartbeat.hex")),
    ("join.hex", include_str!("vectors/join.hex")),
    ("refused.hex", include_str!("vectors/refused.hex")),
    ("leaving.hex", include_str!("vectors/leaving.hex")),
    ("incarnation.hex", include_str!("vectors/incarnation.hex")),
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

/// Runs the scenario and returns the bytes of each vector, in the order of `FILES`.
fn build() -> (Net, Vec<Vec<u8>>) {
    let mut net = Net::new(3);
    net.claim(0);
    let invite = net.invite(0, [0x70; 16]);
    net.join(1, invite.clone());
    net.connect(0, 1);
    net.deliver_all();
    net.advance(HB);
    net.join(2, invite);
    net.connect(0, 2);
    net.deliver_all();
    // Node 1 leaves: its word goes to node 0.
    net.command(1, bramble_gossip::Command::Leave);
    net.deliver_all();

    let mut all: Vec<Vec<u8>> = Vec::new();
    for i in 0..3 {
        all.extend(net.sent(i).into_iter().map(|(_, _, b)| b));
    }
    let first = |k: u8| all.iter().find(|b| kind(b) == k).cloned().unwrap();
    let vectors = vec![
        first(HELLO),
        first(DIGEST),
        first(IDS),
        first(GRANTS),
        first(HEARTBEAT),
        first(JOIN),
        first(REFUSED),
        first(LEAVING),
        first(INCARNATION),
        net.slots[0].disk.last().cloned().unwrap(),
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
    let set = net.node(0).grants().unwrap();
    let mesh = *set.mesh().as_bytes();
    let invite = set
        .iter()
        .find_map(|g| match g.kind() {
            bramble_membership::GrantKind::Add { invite, .. } => Some(invite.clone()),
            _ => None,
        })
        .unwrap();

    // Node 0 had claimed before the link came up, so its hello carries its seed's digest.
    let seed_only = bramble_membership::GrantSet::from_seed(set.iter().next().unwrap().clone())
        .unwrap()
        .digest();
    assert_eq!(built[0], hello(Some(mesh), Some(*seed_only.as_bytes())));
    assert_eq!(built[5], join(invite.as_bytes()));
    assert_eq!(built[6], refused(1));
    assert_eq!(built[7], leaving(&key_of(1), mesh, 1));
    // The first signed incarnation sent is node 0's own, its first.
    assert_eq!(built[8], incarnation(&key_of(0), mesh, 1));
    assert_eq!(built[9], stored(entropy(0), 1, Some(set), None));
    // The first digest is node 0's, sent to node 1 once it had admitted it.
    assert_eq!(built[1], digest(*set.digest().as_bytes()));
}

/// FNV-1a, 64 bits: enough to pin a long run's bytes without a hashing dependency.
fn fnv(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

/// A longer fixed run, pinned by one hash over every byte any node sent or persisted, in
/// order, with the receiver and time. It runs natively and as wasm, so it checks that the
/// machine gives the same bytes at 32 and 64 bits. Nine nodes on a ring with one chord: node
/// 0 claims, the others join through whichever member is named, then one node falls silent,
/// another restarts from a lost write, and the run goes on until all is quiet again.
fn long_run() -> u64 {
    let n = 9;
    let mut edges: Vec<(usize, usize)> = (0..n).map(|i| (i, (i + 1) % n)).collect();
    edges.push((0, 4));
    let picks: Vec<u32> = (0..16).map(|i| i * 7 + 3).collect();
    let noise: Vec<u32> = (0..32u32)
        .map(|i| i.wrapping_mul(2_654_435_761) >> 7)
        .collect();
    let mut net = mesh(n, &edges, &picks, noise);
    net.advance(5 * HB);
    net.isolate(3);
    net.advance(DOWN + 2 * HB);
    net.crash(6);
    let older = net.slots[6].disk.iter().rev().nth(1).cloned();
    net.restart(6, older);
    for &(a, b) in &edges {
        if (a == 6 || b == 6) && a != 3 && b != 3 {
            net.connect(a, b);
        }
    }
    net.advance(5 * HB);
    for &(a, b) in &edges {
        net.connect(a, b);
    }
    net.advance(5 * HB);

    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for record in &net.log {
        fnv(&mut hash, &record.at.to_be_bytes());
        fnv(&mut hash, &[u8::try_from(record.node).unwrap()]);
        match &record.output {
            bramble_gossip::Output::Send { peer, bytes } => {
                fnv(&mut hash, b"send");
                fnv(&mut hash, peer.as_bytes());
                fnv(&mut hash, bytes);
            }
            bramble_gossip::Output::Persist(bytes) => {
                fnv(&mut hash, b"persist");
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
