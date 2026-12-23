//! The reader on blobs version 2 wrote: the published release's four boxes
//! (`crates/brambled/tests/cross/v2`), a claimed mesh that admitted a node by an invite (version 2's
//! golden `stored.hex`), and a node that held only an invite. Their readings in
//! `tests/vectors/crossing/expected.txt` are version 2's own decode and resolution, written by the
//! old crate before it went (decision 0081, slice 5). Nothing writes such a blob any more.

extern crate std;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use std::format;

use proptest::prelude::*;

use super::*;

const VECTORS: [(&str, &str); 6] = [
    (
        "release-box1",
        include_str!("../../tests/vectors/crossing/release-box1.hex"),
    ),
    (
        "release-box2",
        include_str!("../../tests/vectors/crossing/release-box2.hex"),
    ),
    (
        "release-box3",
        include_str!("../../tests/vectors/crossing/release-box3.hex"),
    ),
    (
        "release-box4",
        include_str!("../../tests/vectors/crossing/release-box4.hex"),
    ),
    (
        "stored",
        include_str!("../../tests/vectors/crossing/stored.hex"),
    ),
    (
        "invited",
        include_str!("../../tests/vectors/crossing/invited.hex"),
    ),
];

const EXPECTED: &str = include_str!("../../tests/vectors/crossing/expected.txt");

fn unhex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .map(|b| match b {
            b'0'..=b'9' => b - b'0',
            _ => b - b'a' + 10,
        })
        .collect();
    digits.chunks(2).map(|p| p[0] << 4 | p[1]).collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn blob(name: &str) -> Vec<u8> {
    let (_, text) = VECTORS.iter().find(|(n, _)| *n == name).unwrap();
    unhex(text)
}

/// One line of `expected.txt`, as the reader gives it.
fn said(name: &str, c: &Crossing) -> String {
    let opt = |o: Option<[u8; 32]>| o.map_or(String::from("none"), |b| hex(&b));
    let members: Vec<String> = c.members().iter().map(|m| hex(m)).collect();
    format!(
        "{name} node={} incarnation={} mesh={} owner={} members={}",
        hex(&c.node()),
        c.incarnation,
        opt(c.old_mesh()),
        opt(c.owner()),
        if members.is_empty() {
            String::from("none")
        } else {
            members.join(",")
        }
    )
}

#[test]
fn it_reads_what_version_2_read() {
    let lines: Vec<&str> = EXPECTED.lines().collect();
    assert_eq!(lines.len(), VECTORS.len());
    for ((name, text), line) in VECTORS.iter().zip(lines) {
        let c = Crossing::read(&unhex(text)).unwrap();
        assert_eq!(said(name, &c), line);
    }
}

#[test]
fn the_release_boxes_are_one_rooted_mesh_of_four() {
    let read: Vec<Crossing> = (1..=4)
        .map(|b| Crossing::read(&blob(&format!("release-box{b}"))).unwrap())
        .collect();
    for c in &read {
        assert!(c.owner().is_some());
        assert_eq!(c.old_mesh(), read[0].old_mesh());
        assert_eq!(c.members(), read[0].members());
        assert!(c.members().contains(&c.node()));
    }
    assert_eq!(read[0].members().len(), 4);
}

#[test]
fn a_claimed_mesh_has_no_owner_and_an_invite_no_mesh() {
    let claimed = Crossing::read(&blob("stored")).unwrap();
    assert_eq!(claimed.owner(), None);
    assert!(claimed.old_mesh().is_some());
    assert_eq!(claimed.members().len(), 2);
    let invited = Crossing::read(&blob("invited")).unwrap();
    assert_eq!(
        (invited.old_mesh(), invited.owner(), invited.members().len()),
        (None, None, 0)
    );
}

#[test]
fn a_node_of_no_mesh_crosses_with_its_key_alone() {
    let mut bytes = alloc::vec![1u8];
    bytes.extend_from_slice(&[4; 32]);
    bytes.extend_from_slice(&9u64.to_be_bytes());
    bytes.extend_from_slice(&[0, 0]);
    let c = Crossing::read(&bytes).unwrap();
    assert_eq!(
        c.node(),
        *SecretKey::from_bytes(&[4; 32]).node_id().as_bytes()
    );
    assert_eq!(
        (c.old_mesh(), c.owner(), c.members().len()),
        (None, None, 0)
    );
    // Its held blob keeps the key and the incarnation, and names the mesh it awaits.
    let mesh = MeshId::from_bytes([9; 32]);
    let held = Held::decode(&c.held(Some(mesh))).unwrap();
    assert_eq!(held.key.to_bytes(), [4; 32]);
    assert_eq!(held.incarnation, 9);
    assert_eq!(held.mesh, Some(mesh));
    assert!(held.invite.is_none());
}

#[test]
fn what_version_2_did_not_write_is_refused() {
    assert!(Crossing::read(&[]).is_err());
    assert!(Crossing::read(&[2; 50]).is_err());
    let box1 = blob("release-box1");
    // A byte after the last.
    let mut longer = box1.clone();
    longer.push(0);
    assert!(Crossing::read(&longer).is_err());
    // Another version of the blob.
    let mut other = box1.clone();
    other[0] = 2;
    assert!(Crossing::read(&other).is_err());
    // A grant set and an invite together: the invite of `invited` in place of the absent one.
    let invited = blob("invited");
    let mut both = box1.clone();
    both.pop();
    both.push(1);
    both.extend_from_slice(&invited[44..]);
    assert!(Crossing::read(&both).is_err());
    // An invite flag of 2.
    let mut flag = box1;
    *flag.last_mut().unwrap() = 2;
    assert!(Crossing::read(&flag).is_err());
}

/// A blob holding a claimed mesh of its seed alone, its grant set saying it holds `count` grants.
fn seed_alone(count: u32) -> Vec<u8> {
    let founder = SecretKey::from_bytes(&[1; 32]).node_id();
    let mut seed = vec![VERSION, SEED];
    seed.extend_from_slice(founder.as_bytes());
    seed.extend_from_slice(&0u16.to_be_bytes());
    seed.extend_from_slice(&[0x5e; 32]);
    seed.extend_from_slice(&[0; 64]);
    let mut set = vec![VERSION];
    set.extend_from_slice(&count.to_be_bytes());
    set.extend_from_slice(&u32::try_from(seed.len()).unwrap().to_be_bytes());
    set.extend_from_slice(&seed);
    let mut blob = vec![VERSION];
    blob.extend_from_slice(&[1; 32]);
    blob.extend_from_slice(&3u64.to_be_bytes());
    blob.push(1);
    blob.extend_from_slice(&u32::try_from(set.len()).unwrap().to_be_bytes());
    blob.extend_from_slice(&set);
    blob.push(0);
    blob
}

#[test]
fn a_grant_set_says_how_many_it_holds() {
    let founder = SecretKey::from_bytes(&[1; 32]).node_id();
    let read = Crossing::read(&seed_alone(1)).unwrap();
    assert_eq!(read.members(), [*founder.as_bytes()]);
    assert!(read.owner().is_none());
    for count in [0, 2, u32::MAX] {
        assert!(Crossing::read(&seed_alone(count)).is_err(), "{count}");
    }
}

fn any_vector() -> impl Strategy<Value = Vec<u8>> {
    (0..VECTORS.len()).prop_map(|i| unhex(VECTORS[i].1))
}

proptest! {
    /// A damaged file is refused or read, never a panic.
    #[test]
    fn a_damaged_blob_never_panics(
        blob in any_vector(),
        at in any::<prop::sample::Index>(),
        byte in any::<u8>(),
        cut in any::<prop::sample::Index>(),
    ) {
        let mut changed = blob.clone();
        let i = at.index(changed.len());
        changed[i] = byte;
        let _ = Crossing::read(&changed);
        let _ = Crossing::read(&blob[..cut.index(blob.len())]);
    }

    #[test]
    fn bytes_from_nowhere_never_panic(bytes in prop::collection::vec(any::<u8>(), 0..400)) {
        let _ = Crossing::read(&bytes);
    }

    #[test]
    fn a_shorter_blob_is_refused(blob in any_vector(), cut in any::<prop::sample::Index>()) {
        prop_assert!(Crossing::read(&blob[..cut.index(blob.len())]).is_err());
    }
}
