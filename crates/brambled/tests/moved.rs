//! A box's files are the box: a stopped box's directory, copied elsewhere and started there, is
//! the same node, and the mesh takes it back. Then the original directory is started too, as a
//! second box with the same node in it: what the mesh does then is printed, not judged
//! (decision 0053, "The same node twice").

mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{BOOT, Host, STEP, booted_id, copy_dir, field, free_port, fresh, health};

/// Starts box `n`, listening on `ports[slot]`, with every other port as a peer host and the
/// boxes `dial` as nodes to dial.
fn start(n: u8, dir: &Path, ports: &[u16], slot: usize, dial: &[u8]) -> Host {
    let peers: Vec<u16> = ports
        .iter()
        .enumerate()
        .filter(|(j, _)| *j != slot)
        .map(|(_, p)| *p)
        .collect();
    let dials: Vec<String> = dial
        .iter()
        .flat_map(|m| ["--dial".to_owned(), format!("10.0.0.{m}:7000")])
        .collect();
    let extra: Vec<&str> = dials.iter().map(String::as_str).collect();
    Host::start(n, dir, ports[slot], &peers, &extra)
}

fn member(on: &mut Host) -> String {
    let from = on.mark();
    on.send("map");
    let map = on.expect_after(from, STEP, "the map", |l| {
        l.starts_with("reply command=map")
    });
    field(&map, "member").unwrap_or("?").to_owned()
}

#[test]
fn a_box_moved_by_copying_its_directory_is_the_same_node() {
    let root = fresh("moved");
    // Slots: boxes 1, 2 and 3, and a fourth port for the original once the copy runs.
    let ports: Vec<u16> = (0..4).map(|_| free_port()).collect();
    let dirs: Vec<PathBuf> = (1..=3).map(|n| root.join(format!("box{n}"))).collect();
    let mut b1 = start(1, &dirs[0], &ports, 0, &[2, 3]);
    let mut b2 = start(2, &dirs[1], &ports, 1, &[1, 3]);
    let mut b3 = start(3, &dirs[2], &ports, 2, &[1, 2]);
    for b in [&mut b1, &mut b2, &mut b3] {
        b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    }
    let id2 = booted_id(&mut b2);
    b1.send("claim");
    b1.expect(STEP, "claimed", |l| l.starts_with("reply command=claim"));
    for b in [&mut b2, &mut b3] {
        let from = b1.mark();
        b1.send("invite");
        let reply = b1.expect_after(from, STEP, "invite", |l| {
            l.starts_with("reply command=invite")
        });
        b.send(&format!(
            "join {}",
            field(&reply, "invite").expect("invite=")
        ));
        b.expect(STEP, "joined", |l| l.starts_with("joined "));
    }
    b1.expect(STEP, "box 2 up", |l| health(l, &id2, "up"));

    // Box 2 stops; its directory is copied elsewhere and started there, at box 2's address.
    assert!(b2.stop(STEP), "box 2 stops when told");
    let moved = root.join("elsewhere").join("box2");
    copy_dir(&dirs[1], &moved);
    let marks = [b1.mark(), b3.mark()];
    let mut copy = start(2, &moved, &ports, 1, &[1, 3]);
    copy.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let booted = copy.expect(STEP, "booted", |l| l.starts_with("booted "));
    assert_eq!(
        field(&booted, "node"),
        Some(id2.as_str()),
        "the same node: {booted}"
    );
    assert_eq!(
        field(&booted, "stored"),
        Some("yes"),
        "from the copied files: {booted}"
    );
    // The others link to the copy as to box 2's node (box 2 was back before they suspected it,
    // so its health never changed), and the copy sees them up.
    let linked = |l: &str| l.starts_with("link-up ") && field(l, "peer") == Some(id2.as_str());
    b1.expect_after(marks[0], STEP, "a link to the copy at box 1", linked);
    b3.expect_after(marks[1], STEP, "a link to the copy at box 3", linked);
    let id1 = field(
        &b1.expect(STEP, "booted", |l| l.starts_with("booted ")),
        "node",
    )
    .unwrap_or_default()
    .to_owned();
    copy.expect(STEP, "box 1 up at the copy", |l| health(l, &id1, "up"));
    assert_eq!(member(&mut copy), "yes", "the copy is a member");

    // The original is started too, as a box at a fourth address: one node, twice.
    let marks = [b1.mark(), b3.mark(), copy.mark()];
    let mut original = start(4, &dirs[1], &ports, 3, &[1, 2, 3]);
    original.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let twin = booted_id(&mut original);
    let watched = Instant::now();
    while watched.elapsed() < Duration::from_secs(20) {
        let _ = b1.wait_after(b1.seen.len(), Duration::from_millis(500), |_| false);
        let _ = original.mark();
        let _ = copy.mark();
        let _ = b3.mark();
    }
    let about = |b: &Host, from: usize| -> Vec<String> {
        b.seen
            .get(from..)
            .unwrap_or_default()
            .iter()
            .filter(|l| {
                l.contains(&id2) || l.starts_with("token-conflict") || l.starts_with("error")
            })
            .cloned()
            .collect()
    };
    eprintln!("the original booted as node {twin} (box 2's is {id2})");
    for (name, b, from) in [
        ("box 1", &b1, marks[0]),
        ("box 3", &b3, marks[1]),
        ("the copy", &copy, marks[2]),
    ] {
        let lines = about(b, from);
        eprintln!(
            "{name}, about box 2's node, in 20 s with both running: {} lines",
            lines.len()
        );
        for l in lines.iter().take(12) {
            eprintln!("  {l}");
        }
    }
    let lines: Vec<&String> = original
        .seen
        .iter()
        .filter(|l| !l.starts_with("host "))
        .collect();
    let count = |kind: &str| lines.iter().filter(|l| l.starts_with(kind)).count();
    eprintln!(
        "the original: {} lines, {} link-up, {} link-down, {} health; its last ones:",
        lines.len(),
        count("link-up "),
        count("link-down "),
        count("health "),
    );
    for l in lines.iter().rev().take(8).rev() {
        eprintln!("  {l}");
    }
    // Whatever the twins do, the other boxes keep serving.
    assert_eq!(member(&mut b1), "yes", "box 1 still serves");
    assert_eq!(member(&mut b3), "yes", "box 3 still serves");

    for b in [&mut b1, &mut b3, &mut copy, &mut original] {
        assert!(b.stop(STEP), "{} stops when told", b.name);
    }
}
