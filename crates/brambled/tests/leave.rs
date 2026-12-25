//! An orderly stop (decision 0063): three boxes, one `brambled` each, tunnelled to each other;
//! one that holds a copy of an object is stopped with `host quit`. Its node says `leave` before
//! the host exits: the other two see it `down` within a second, not after gossip's 15 s, and take
//! the object's second copy at once. On Unix also: a box sent SIGTERM by the system's `kill`
//! stops the same way (`src/signals.rs`); and a box started with SIGHUP ignored (`nohup`) keeps
//! it ignored, while one started without stops on it. On Windows a Ctrl-C cannot be sent to one
//! child process without binding the system's calls in the check too, so that path is not
//! checked here.

mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{BOOT, Host, STEP, booted_id, enter, field, free_port, fresh, health};

/// How soon the others must see the box that left `down`, and hold the object's two copies:
/// within a second of the stop.
const AT_ONCE: Duration = Duration::from_secs(1);

/// Starts box `n` of `ports` (box `n` listens on `ports[n-1]`), with every other box as a peer
/// host and as a node to dial; through `wrapper` if given ([`Host::spawn_through`]).
fn start(n: u8, dir: &Path, ports: &[u16], wrapper: Option<&str>) -> Host {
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
    Host::start_through(wrapper, n, dir, ports[i], &peers, &extra)
}

fn invite(on: &mut Host) -> String {
    let from = on.mark();
    on.send("invite");
    let reply = on.expect_after(from, STEP, "an invite", |l| {
        l.starts_with("reply command=invite") && field(l, "invite").is_some()
    });
    field(&reply, "invite").expect("invite=").to_owned()
}

/// How many objects box `b`'s disk holds, by `objects`.
fn held(b: &mut Host) -> usize {
    let from = b.mark();
    b.send("objects");
    let reply = b.expect_after(from, STEP, "objects", |l| {
        l.starts_with("reply command=objects")
    });
    field(&reply, "held")
        .and_then(|n| n.parse().ok())
        .expect("held=")
}

/// `count` boxes in one mesh, box 1 its founder, every box seeing every other `up`; and their
/// node ids.
fn mesh(name: &str, count: u8) -> (Vec<Host>, Vec<String>) {
    mesh_through(name, count, &[])
}

/// [`mesh`], box `n` started through `wrappers[n-1]` where that is given.
fn mesh_through(name: &str, count: u8, wrappers: &[Option<&str>]) -> (Vec<Host>, Vec<String>) {
    let root = fresh(name);
    let ports: Vec<u16> = (0..count).map(|_| free_port()).collect();
    let dirs: Vec<PathBuf> = (1..=count).map(|n| root.join(format!("box{n}"))).collect();
    let mut boxes: Vec<Host> = (1..=count)
        .map(|n| {
            let i = usize::from(n) - 1;
            start(n, &dirs[i], &ports, wrappers.get(i).copied().flatten())
        })
        .collect();
    for b in &mut boxes {
        b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    }
    let ids: Vec<String> = boxes.iter_mut().map(booted_id).collect();
    enter(&mut boxes[0], &ids[0]);
    for k in 1..boxes.len() {
        let token = invite(&mut boxes[0]);
        boxes[k].send(&format!("join {token}"));
        boxes[k].expect(STEP, "joined", |l| l.starts_with("joined "));
    }
    for (k, b) in boxes.iter_mut().enumerate() {
        for (j, id) in ids.iter().enumerate() {
            if j != k {
                b.expect(STEP, "up", |l| health(l, id, "up"));
            }
        }
    }
    (boxes, ids)
}

#[test]
fn a_box_stopped_with_host_quit_is_down_at_once_and_its_copy_is_taken_at_once() {
    let (mut boxes, ids) = mesh("leave", 3);

    // One object, put on box 1 and safe: on two of the three boxes.
    boxes[0].send("object-make keep/one 2000 1");
    let safe = boxes[0].expect(STEP, "safe", |l| l.starts_with("safe "));
    let hash = field(&safe, "hash").expect("hash=").to_owned();
    // Placement settles: the box that put it lets its copy go if it is not one of the two.
    let deadline = Instant::now() + STEP;
    let counts = loop {
        let counts: Vec<usize> = boxes.iter_mut().map(held).collect();
        if counts.iter().sum::<usize>() == 2 || Instant::now() > deadline {
            break counts;
        }
        std::thread::sleep(Duration::from_millis(300));
    };
    assert_eq!(counts.iter().sum::<usize>(), 2, "two copies: {counts:?}");
    let gone = counts.iter().position(|&c| c == 1).expect("a holder");
    let others: Vec<usize> = (0..3).filter(|&k| k != gone).collect();

    // The holder is stopped: its node says `leave`, and the host exits.
    let marks: Vec<usize> = others.iter().map(|&k| boxes[k].mark()).collect();
    let stopped = Instant::now();
    boxes[gone].send("host quit");
    for (i, &k) in others.iter().enumerate() {
        let id = ids[gone].clone();
        boxes[k].expect_after(marks[i], AT_ONCE, "the box that left down", |l| {
            health(l, &id, "down")
        });
    }
    let down = stopped.elapsed();
    // The other two hold the object now: the one that lacked it took it.
    let lacked = others
        .iter()
        .copied()
        .find(|&k| counts[k] == 0)
        .expect("a box without it");
    let i = others.iter().position(|&k| k == lacked).unwrap_or(0);
    boxes[lacked].expect_after(marks[i], AT_ONCE, "the copy taken", |l| {
        l.starts_with("replicated ") && field(l, "hash") == Some(hash.as_str())
    });
    let copied = stopped.elapsed();
    // It closes its links before it goes: the others hear each end at once, not from a keepalive some
    // seconds later.
    let ended = |l: &str, id: &str| l.starts_with("link-down ") && field(l, "peer") == Some(id);
    for (i, &k) in others.iter().enumerate() {
        let id = ids[gone].clone();
        boxes[k].expect_after(marks[i], AT_ONCE, "the link's end", |l| ended(l, &id));
    }
    let unlinked = stopped.elapsed();
    // The host exits by itself, shortly after its node answered `leave`.
    assert!(
        boxes[gone].exited(STEP).is_some(),
        "the box exits when told"
    );
    let ran = stopped.elapsed();
    boxes[gone].expect(STEP, "the close", |l| {
        l.starts_with("reply command=close links=2")
    });
    let left = boxes[gone].expect(STEP, "the leave", |l| l.starts_with("reply command=leave "));
    assert!(
        boxes[gone].seen.iter().any(|l| l == "host leaving"),
        "{}",
        boxes[gone].tail()
    );
    assert!(down < AT_ONCE && copied < AT_ONCE, "{down:?}, {copied:?}");
    for &k in &others {
        assert_eq!(held(&mut boxes[k]), 1, "box {} holds it", k + 1);
        // And nothing took the ended link's place.
        let last = boxes[k]
            .seen
            .iter()
            .rfind(|l| l.starts_with("link-") && field(l, "peer") == Some(ids[gone].as_str()));
        assert!(
            last.is_some_and(|l| l.starts_with("link-down ")),
            "{last:?}"
        );
    }
    eprintln!(
        "box {} stopped with `host quit` ({left}); it exited after {} ms; the others saw it \
         down {} ms, held both copies {} ms and had no link to it {} ms after `host quit`",
        gone + 1,
        ran.as_millis(),
        down.as_millis(),
        copied.as_millis(),
        unlinked.as_millis()
    );
    for &k in &others {
        assert!(boxes[k].stop(STEP), "box {} stops", k + 1);
    }
}

/// On Unix, the signal path (`src/signals.rs`): box 2 of two is sent SIGTERM by the system's
/// `kill` program, prints `host leaving`, its node answers `leave`, it exits by itself, and box 1
/// sees it `down` within a second.
#[cfg(unix)]
#[test]
fn a_box_sent_sigterm_says_leave_and_is_down_at_once() {
    let (mut boxes, ids) = mesh("leave-sigterm", 2);
    let from = boxes[0].mark();
    let sent = Instant::now();
    let status = std::process::Command::new("kill")
        .args(["-TERM", &boxes[1].pid().to_string()])
        .status()
        .expect("running kill");
    assert!(status.success(), "kill -TERM: {status}");
    let id = ids[1].clone();
    boxes[0].expect_after(from, AT_ONCE, "the box sent SIGTERM down", |l| {
        health(l, &id, "down")
    });
    let down = sent.elapsed();
    assert!(down < AT_ONCE, "{down:?}");
    assert!(boxes[1].exited(STEP).is_some(), "the box exits by itself");
    let ran = sent.elapsed();
    boxes[1].expect(STEP, "host leaving", |l| l == "host leaving");
    let left = boxes[1].expect(STEP, "the leave", |l| l.starts_with("reply command=leave "));
    eprintln!(
        "box 2 sent SIGTERM ({left}); box 1 saw it down {} ms after; it exited after {} ms",
        down.as_millis(),
        ran.as_millis()
    );
    assert!(boxes[0].stop(STEP), "box 1 stops");
}

/// Sends `signal` (`-HUP`, `-TERM`) to process `pid` by the system's `kill` program.
#[cfg(unix)]
fn signal(signal: &str, pid: u32) {
    let status = std::process::Command::new("kill")
        .args([signal, &pid.to_string()])
        .status()
        .expect("running kill");
    assert!(status.success(), "kill {signal}: {status}");
}

/// On Unix, SIGHUP (`src/signals.rs`): box 2 of two is started through `nohup`, so with SIGHUP
/// ignored, and sent SIGHUP it keeps running, says nothing of leaving, and is not `down` on box 1.
/// Box 1, started as usual, sent SIGHUP, says `leave` and exits by itself, and box 2 sees it
/// `down` within a second.
#[cfg(unix)]
#[test]
fn sighup_stops_a_box_unless_it_was_started_ignoring_it() {
    let (mut boxes, ids) = mesh_through("leave-sighup", 2, &[None, Some("nohup")]);
    let (one, two) = (ids[0].clone(), ids[1].clone());

    let from = boxes[0].mark();
    signal("-HUP", boxes[1].pid());
    let downed = boxes[0].wait_after(from, Duration::from_secs(3), |l| health(l, &two, "down"));
    assert!(
        downed.is_none(),
        "box 2, under nohup, seen down: {downed:?}"
    );
    assert!(
        boxes[1].exited(Duration::ZERO).is_none(),
        "box 2, under nohup, exited on SIGHUP: {}",
        boxes[1].tail()
    );
    boxes[1].mark();
    assert!(
        !boxes[1].seen.iter().any(|l| l == "host leaving"),
        "box 2, under nohup, left on SIGHUP: {}",
        boxes[1].tail()
    );

    let from = boxes[1].mark();
    let sent = Instant::now();
    signal("-HUP", boxes[0].pid());
    boxes[1].expect_after(from, AT_ONCE, "box 1 sent SIGHUP down", |l| {
        health(l, &one, "down")
    });
    let down = sent.elapsed();
    assert!(down < AT_ONCE, "{down:?}");
    assert!(boxes[0].exited(STEP).is_some(), "box 1 exits by itself");
    boxes[0].expect(STEP, "host leaving", |l| l == "host leaving");
    boxes[0].expect(STEP, "the leave", |l| l.starts_with("reply command=leave "));
    eprintln!(
        "box 2 (nohup) kept running through SIGHUP; box 1 sent SIGHUP was down on box 2 {} ms after",
        down.as_millis()
    );
    assert!(boxes[1].stop(STEP), "box 2 stops");
}
