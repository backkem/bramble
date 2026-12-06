//! A box comes back from its files: one `brambled` founds a mesh, is stopped, and starts again
//! from its directory as the same node, still a member of its mesh. Each stop is orderly (decision
//! 0063): the node says `leave` first, and the box that starts again goes on with a later
//! incarnation.

mod common;

use common::{BOOT, Host, STEP, field, fresh};

#[test]
fn a_box_comes_back_from_its_files_as_the_same_node() {
    let dir = fresh("restart").join("box");

    let mut first = Host::start(1, &dir, 0, &[], &[]);
    first.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let booted = first.expect(STEP, "booted", |l| l.starts_with("booted "));
    assert_eq!(field(&booted, "stored"), Some("no"), "a new box: {booted}");
    let id = field(&booted, "node").expect("node=").to_owned();
    first.send("claim");
    let claimed = first.expect(STEP, "claimed", |l| l.starts_with("reply command=claim"));
    let mesh = field(&claimed, "mesh").expect("mesh=").to_owned();
    assert!(first.stop(STEP), "the first run stops when told");
    let left = first.expect(STEP, "the leave", |l| l.starts_with("reply command=leave "));
    let before: u64 = field(&left, "incarnation")
        .and_then(|i| i.parse().ok())
        .expect("incarnation=");

    let mut second = Host::start(1, &dir, 0, &[], &[]);
    second.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let booted = second.expect(STEP, "booted", |l| l.starts_with("booted "));
    assert_eq!(
        field(&booted, "node"),
        Some(id.as_str()),
        "the same node: {booted}"
    );
    assert_eq!(
        field(&booted, "stored"),
        Some("yes"),
        "from its files: {booted}"
    );
    // Only a member may invite: the box is still in the mesh it founded.
    second.send("invite");
    let invite = second.expect(STEP, "an invite", |l| l.starts_with("reply command=invite"));
    assert!(field(&invite, "invite").is_some(), "{invite}");
    second.send("map");
    let map = second.expect(STEP, "the map", |l| l.starts_with("reply command=map"));
    assert_eq!(field(&map, "member"), Some("yes"), "{map}");
    assert!(second.stop(STEP), "the second run stops when told");
    let left = second.expect(STEP, "the leave", |l| l.starts_with("reply command=leave "));
    let after: u64 = field(&left, "incarnation")
        .and_then(|i| i.parse().ok())
        .expect("incarnation=");
    assert!(
        after > before,
        "a later incarnation: {before}, then {after}"
    );
    eprintln!("mesh {mesh}; after the restart: {map}; left incarnation {before}, then {after}");
}
