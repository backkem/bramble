//! A box with its app space (decision 0057): three boxes on this machine, each the box
//! `bramble-box` describes. The owner applies Pages through one box's console; two boxes run a
//! replica each; one of them is killed and the third stands in.
//!
//! `measure_at_rest` (`--ignored --nocapture`) is a measure, not a check: each process's memory
//! and processor time at rest, with nothing applied and then with replicas.

mod common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{BOOT, Host, STEP, booted_id, enter, field, free_port, fresh, health};

/// Gossip says a silent member `down` 15 s after it last heard of it (`bramble-gossip`'s
/// `Config::down`); the reconciler stands in for a placed box it has seen `down` for its stand-in
/// interval (30 s, `bramble_apps::Config::stand_in`); then the replica's start, and room.
const STAND_IN_BOUND: Duration = Duration::from_secs(75);

/// The app.
const APP: &str = "web";

/// Pages as a Deployment of two replicas of the tree's image `pages:1`, serving the bucket
/// `web`.
fn deployment() -> String {
    format!(
        r#"{{"apiVersion": "apps/v1", "kind": "Deployment",
 "metadata": {{"name": "{APP}", "labels": {{"app": "{APP}"}}}},
 "spec": {{"replicas": 2, "selector": {{"matchLabels": {{"app": "{APP}"}}}},
  "template": {{"metadata": {{"labels": {{"app": "{APP}"}}}},
   "spec": {{"containers": [{{"name": "web", "image": "pages:1",
    "env": [{{"name": "app.bramble-app-pages.bucket", "value": "web"}}],
    "ports": [{{"containerPort": 8080}}]}}]}}}}}}}}"#
    )
}

/// The node's text form of a value: printable bytes as they are, others as `%XX`.
fn text(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if b.is_ascii_graphic() && !matches!(b, b'%' | b'"' | b'\\' | b'@') {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// Starts box `n` of `ports`, every other box a peer host and a node to dial.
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

fn invite(on: &mut Host) -> String {
    let from = on.mark();
    on.send("invite");
    let reply = on.expect_after(from, STEP, "an invite", |l| {
        l.starts_with("reply command=invite") && field(l, "invite").is_some()
    });
    field(&reply, "invite").expect("invite=").to_owned()
}

/// Three boxes, a mesh: box 1 entered by the owner's admission, boxes 2 and 3 join, each sees the others `up`.
fn mesh(root: &Path) -> (Vec<Host>, Vec<String>, Vec<PathBuf>, Vec<u16>) {
    let ports: Vec<u16> = (0..3).map(|_| free_port()).collect();
    let dirs: Vec<PathBuf> = (1..=3).map(|n| root.join(format!("box{n}"))).collect();
    let mut boxes: Vec<Host> = (1..=3u8)
        .map(|n| start(n, &dirs[usize::from(n) - 1], &ports))
        .collect();
    for b in &mut boxes {
        b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    }
    let ids: Vec<String> = boxes.iter_mut().map(booted_id).collect();
    enter(&mut boxes[0], &ids[0]);
    for k in [1, 2] {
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
    (boxes, ids, dirs, ports)
}

/// Applies the Deployment on box 1 and waits for two boxes to say a replica of it is ready;
/// returns their indexes.
fn apply(boxes: &mut [Host]) -> BTreeSet<usize> {
    let marks: Vec<usize> = boxes.iter_mut().map(Host::mark).collect();
    boxes[0].send(&format!("app-apply {}", text(deployment().as_bytes())));
    boxes[0].expect_after(marks[0], STEP, "applied", |l| {
        l.starts_with("reply command=app-apply") && !l.contains("refused=")
    });
    let deadline = Instant::now() + STEP * 2;
    let mut running = BTreeSet::new();
    while running.len() < 2 && Instant::now() < deadline {
        for (k, b) in boxes.iter_mut().enumerate() {
            let ready = b.wait_after(marks[k], Duration::from_millis(200), |l| {
                l.starts_with("replica-ready ") && field(l, "app") == Some(APP)
            });
            if ready.is_some() {
                running.insert(k);
            }
        }
    }
    assert_eq!(
        running.len(),
        2,
        "two boxes run a replica: {running:?}\n{}",
        boxes
            .iter()
            .map(|b| format!("{}:\n{}", b.name, b.tail()))
            .collect::<Vec<_>>()
            .join("\n")
    );
    running
}

#[test]
fn pages_on_two_boxes_and_a_stand_in_when_one_is_killed() {
    let root = fresh("apps");
    let (mut boxes, ids, _dirs, _ports) = mesh(&root);
    for b in &mut boxes {
        let ready = b.seen.iter().find(|l| l.starts_with("host ready")).cloned();
        eprintln!("{}: {}", b.name, ready.unwrap_or_default());
    }
    let started = Instant::now();
    let running = apply(&mut boxes);
    eprintln!(
        "replicas ready on boxes {:?}, {} ms after the apply",
        running.iter().map(|k| k + 1).collect::<Vec<_>>(),
        started.elapsed().as_millis()
    );
    let third = (0..3).find(|k| !running.contains(k)).expect("a third box");
    // What the app writes is said by the box that runs it, under its name (decision 0101).
    for (k, b) in boxes.iter().enumerate() {
        let said = format!("host app-line box={} app={APP} replica={APP}-", k + 1);
        let spoke = b
            .seen
            .iter()
            .any(|l| l.starts_with(&said) && l.contains(" text=pages-listening "));
        assert_eq!(spoke, running.contains(&k), "{}:\n{}", b.name, b.tail());
    }
    let killed = *running.iter().next().expect("a box that runs one");

    // One box that runs a replica is killed: the third sees it `down` (gossip's bound), stands in
    // once it has seen it `down` for the stand-in interval (the reconciler's), and starts a
    // replica (its app host, with the first compile of Pages on that box).
    let from = boxes[third].mark();
    let at = Instant::now();
    boxes[killed].kill();
    boxes[third].expect_after(from, STAND_IN_BOUND, "the killed box down", |l| {
        health(l, &ids[killed], "down")
    });
    let down = at.elapsed();
    boxes[third].expect_after(from, STAND_IN_BOUND, "the stand-in", |l| {
        l.starts_with("app-stand-in ") && field(l, "app") == Some(APP)
    });
    let stand_in = at.elapsed();
    let ready = boxes[third].expect_after(from, STAND_IN_BOUND, "its replica ready", |l| {
        l.starts_with("replica-ready ") && field(l, "app") == Some(APP)
    });
    eprintln!(
        "box {} killed; box {} sees it down after {} ms, stands in after {} ms, its replica \
         ready after {} ms: {ready}",
        killed + 1,
        third + 1,
        down.as_millis(),
        stand_in.as_millis(),
        at.elapsed().as_millis(),
    );
    let compiled = boxes[third]
        .seen
        .iter()
        .find(|l| l.starts_with("host compiled component=bramble-app-pages"));
    eprintln!("box {}: {}", third + 1, compiled.map_or("", String::as_str));

    for (k, b) in boxes.iter_mut().enumerate() {
        if k != killed {
            assert!(b.stop(STEP), "{} stops when told", b.name);
        }
    }
}

/// A process's working set and processor time, by its id, from the operating system.
fn usage(pid: u32) -> Option<(u64, f64)> {
    let script = format!(
        "$p = Get-Process -Id {pid}; \"$($p.WorkingSet64) $($p.PrivateMemorySize64) $($p.TotalProcessorTime.TotalMilliseconds)\""
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut words = text.split_whitespace();
    let working: u64 = words.next()?.parse().ok()?;
    let _private: u64 = words.next()?.parse().ok()?;
    let cpu: f64 = words.next()?.parse().ok()?;
    Some((working, cpu))
}

/// Each box's memory and processor time over `rest`, as `(box, MB, ms of processor)`.
fn at_rest(boxes: &[Host], rest: Duration) -> Vec<(usize, u64, f64)> {
    let before: Vec<Option<(u64, f64)>> = boxes.iter().map(|b| usage(b.pid())).collect();
    std::thread::sleep(rest);
    boxes
        .iter()
        .zip(before)
        .enumerate()
        .filter_map(|(k, (b, was))| {
            let (_, cpu0) = was?;
            let (working, cpu1) = usage(b.pid())?;
            Some((k + 1, working >> 20, cpu1 - cpu0))
        })
        .collect()
}

#[test]
#[ignore = "a measure, not a check: about 3 minutes, Windows only"]
fn measure_at_rest() {
    let rest = Duration::from_secs(60);
    let root = fresh("apps-measure");
    let (mut boxes, _ids, _dirs, _ports) = mesh(&root);
    std::thread::sleep(Duration::from_secs(5));
    for (n, mb, cpu) in at_rest(&boxes, rest) {
        eprintln!(
            "nothing applied: box {n} working set {mb} MB, {cpu:.0} ms of processor in {} s",
            rest.as_secs()
        );
    }
    let running = apply(&mut boxes);
    std::thread::sleep(Duration::from_secs(5));
    for (n, mb, cpu) in at_rest(&boxes, rest) {
        let has = if running.contains(&(n - 1)) {
            "a replica"
        } else {
            "no replica"
        };
        eprintln!(
            "pages applied, {has}: box {n} working set {mb} MB, {cpu:.0} ms of processor in {} s",
            rest.as_secs()
        );
    }
    for b in &mut boxes {
        b.send("host stats");
    }
    for b in &mut boxes {
        let stats = b.expect(STEP, "stats", |l| l.starts_with("host stats"));
        eprintln!("{}: {stats}", b.name);
    }
    for b in &mut boxes {
        assert!(b.stop(STEP), "{} stops when told", b.name);
    }
}
