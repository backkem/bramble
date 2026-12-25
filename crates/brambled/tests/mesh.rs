//! Several boxes on this machine, one `brambled` each, tunnelled to each other: one entered by the
//! owner's admission, two join; a fourth without a token of its own is refused; one is killed and the others see it
//! `down` within gossip's bound; it comes back from its files while the others serve, and
//! catches up on what was written meanwhile.

mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{BOOT, Host, STEP, booted_id, enter, field, free_port, fresh, health};

/// Gossip's `down` (15 s, `bramble-gossip`'s `Config::down`) and room for a beat's delay and
/// the loop's steps.
const DOWN_BOUND: Duration = Duration::from_secs(20);

/// Starts box `n` of `ports` (box `n` listens on `ports[n-1]`), with every other box as a peer
/// host and as a node to dial.
fn start(n: u8, dir: &Path, ports: &[u16]) -> Host {
    let i = usize::from(n) - 1;
    let peers: Vec<u16> = ports
        .iter()
        .enumerate()
        .filter(|(j, _)| *j != i)
        .map(|(_, p)| *p)
        .collect();
    let dials: Vec<String> = (1..=ports.len())
        .filter(|m| *m != usize::from(n))
        .flat_map(|m| ["--dial".to_owned(), format!("203.0.113.{m}:7000")])
        .collect();
    let extra: Vec<&str> = dials.iter().map(String::as_str).collect();
    Host::start(n, dir, ports[i], &peers, &extra)
}

/// `get <key>` on `on` until it answers a value (the map is eventually consistent), at most
/// [`STEP`]; the last answer.
fn read(on: &mut Host, key: &str) -> String {
    let deadline = Instant::now() + STEP;
    loop {
        let from = on.mark();
        on.send(&format!("get {key}"));
        let got = on.expect_after(from, STEP, "a get", |l| l.starts_with("reply command=get"));
        if field(&got, "value").is_some() || Instant::now() > deadline {
            return got;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

fn invite(on: &mut Host) -> String {
    let from = on.mark();
    on.send("invite");
    let reply = on.expect_after(from, STEP, "an invite", |l| {
        l.starts_with("reply command=invite") && field(l, "invite").is_some()
    });
    field(&reply, "invite").expect("invite=").to_owned()
}

#[test]
fn boxes_join_one_is_refused_one_goes_down_and_comes_back_from_its_files() {
    let root = fresh("mesh");
    let ports: Vec<u16> = (0..4).map(|_| free_port()).collect();
    let dirs: Vec<PathBuf> = (1..=4).map(|n| root.join(format!("box{n}"))).collect();
    let mut boxes: Vec<Host> = (1..=4u8)
        .map(|n| start(n, &dirs[usize::from(n) - 1], &ports))
        .collect();
    for b in &mut boxes {
        b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    }
    let ids: Vec<String> = boxes.iter_mut().map(booted_id).collect();

    // Box 1 founds the mesh; boxes 2 and 3 join, each with an invite of its own.
    enter(&mut boxes[0], &ids[0]);
    let mut spent = String::new();
    for k in [1, 2] {
        let token = invite(&mut boxes[0]);
        boxes[k].send(&format!("join {token}"));
        boxes[k].expect(STEP, "joined", |l| l.starts_with("joined "));
        spent = token;
    }
    for (k, b) in boxes.iter_mut().enumerate().take(3) {
        for (j, id) in ids.iter().enumerate().take(3) {
            if j != k {
                b.expect(STEP, "up", |l| health(l, id, "up"));
            }
        }
    }

    // Box 4 has no token of its own: the one box 3 used is refused.
    let from = boxes[3].mark();
    boxes[3].send(&format!("join {spent}"));
    let refused = boxes[3].expect_after(from, STEP, "join-refused", |l| {
        l.starts_with("join-refused ")
    });
    boxes[3].send("map");
    let map = boxes[3].expect_after(from, STEP, "map", |l| l.starts_with("reply command=map"));
    assert_eq!(
        field(&map, "member"),
        Some("no"),
        "box 4 is no member: {map}"
    );
    for b in boxes.iter_mut().take(3) {
        assert!(
            !b.seen
                .iter()
                .any(|l| l.starts_with("member-added ") && field(l, "node") == Some(&ids[3])),
            "{}: box 4 was added",
            b.name
        );
    }
    eprintln!("box 4, with box 3's token: {refused}");

    // Box 2 is killed: boxes 1 and 3 see it `down` within the bound.
    let marks = [boxes[0].mark(), boxes[2].mark()];
    let killed = Instant::now();
    boxes[1].kill();
    // It closed nothing: each keeps its link until its keepalive gives it up.
    for (k, from) in [(0, marks[0]), (2, marks[1])] {
        boxes[k].expect_after(from, DOWN_BOUND, "the link's end", |l| {
            l.starts_with("link-down ") && field(l, "peer") == Some(ids[1].as_str())
        });
        eprintln!(
            "box {} lost its link to box 2 {} ms after the kill",
            k + 1,
            killed.elapsed().as_millis()
        );
    }
    for (k, from) in [(0, marks[0]), (2, marks[1])] {
        boxes[k].expect_after(from, DOWN_BOUND, "box 2 down", |l| {
            health(l, &ids[1], "down")
        });
        eprintln!(
            "box {} sees box 2 down {} ms after the kill",
            k + 1,
            killed.elapsed().as_millis()
        );
    }

    // While it is down the others serve: box 1 writes, box 3 reads it.
    boxes[0].send("put notes/while-down written-while-box-2-was-down");
    let got = read(&mut boxes[2], "notes/while-down");
    assert_eq!(
        field(&got, "value"),
        Some("written-while-box-2-was-down"),
        "{got}"
    );

    // Box 2 comes back from its files: the same node, seen `up`, and it has what was written.
    let marks = [boxes[0].mark(), boxes[2].mark()];
    boxes[1] = start(2, &dirs[1], &ports);
    boxes[1].expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let booted = boxes[1].expect(STEP, "booted", |l| l.starts_with("booted "));
    assert_eq!(field(&booted, "node"), Some(ids[1].as_str()), "{booted}");
    assert_eq!(field(&booted, "stored"), Some("yes"), "{booted}");
    for (k, from) in [(0, marks[0]), (2, marks[1])] {
        boxes[k].expect_after(from, STEP, "box 2 up again", |l| health(l, &ids[1], "up"));
    }
    let value = read(&mut boxes[1], "notes/while-down");
    assert_eq!(
        field(&value, "value"),
        Some("written-while-box-2-was-down"),
        "{value}"
    );

    for b in &mut boxes {
        assert!(b.stop(STEP), "{} stops when told", b.name);
    }
}
