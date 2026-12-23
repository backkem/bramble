//! The crossing (decision 0081, section 4) on real boxes: four boxes of membership version 2,
//! checked in under `tests/cross/v2/` as `brambled` built from `main` wrote them (state, objects,
//! an app, a secret and a lease; its README names the commit), started with this tree's
//! `brambled`. Each says what it is (version 2's membership, not yet crossed) and what to type;
//! the owner types `brambled ctl <dir> cross <key file>` at one box and the others follow; after
//! it they hold what they held (every object read back, the map's values, the app's replicas
//! running), and the check prints each thing that changed. Then the failures: a box off during the
//! crossing and started after, one left out and saying why, the command typed twice, a wrong key,
//! a box stopped between its first write and its records, and the command typed at two boxes at
//! once. The lease and the secret still used are `cross_used.rs`'s (the cargo feature `probe`).
//!
//! `make_v2_fixtures` (ignored) made the fixture, once, with a `brambled` built from `main`:
//! `BRAMBLED_V2=<its brambled> BRAMBLE_COMPONENTS_V2=<its target/components> cargo test -p
//! brambled --test cross -- --ignored make_v2_fixtures`.

mod common;
mod crossing;
mod owner;

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{BOOT, Host, STEP, booted_id, field, free_port, fresh, health, list};
use crossing::{
    APP, BOXES, ISSUER, OBJECTS, ORG, OWNER, RULE, Release, SECRET, VALUES, before_of,
    copy_fixtures, deployment, fixtures, key_file, key_file_of, owner_mesh, owner_root, text,
};
use owner::{holds, needles, process_text};

/// Types `line` and waits for the node's reply to `word`.
fn ask(b: &mut Host, line: &str, word: &str) -> String {
    let from = b.mark();
    b.send(line);
    let want = format!("reply command={word} ");
    b.expect_after(from, STEP, word, |l| l.starts_with(&want))
}

/// Waits until replicas of the app are ready on two boxes, after each box's mark.
fn two_replicas(boxes: &mut [Host], marks: &[usize], within: Duration) -> BTreeSet<usize> {
    let deadline = Instant::now() + within;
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

/// The fields of a reply line after its command, as one string.
fn rest(reply: &str) -> String {
    reply
        .split(' ')
        .skip(2)
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end()
        .to_owned()
}

#[test]
#[ignore = "made once with a brambled built from main: BRAMBLED_V2 and BRAMBLE_COMPONENTS_V2"]
fn make_v2_fixtures() {
    let program = std::env::var_os("BRAMBLED_V2").expect("BRAMBLED_V2: main's brambled");
    let components = PathBuf::from(
        std::env::var_os("BRAMBLE_COMPONENTS_V2")
            .expect("BRAMBLE_COMPONENTS_V2: main's components"),
    );
    let root = fresh("cross-make");
    let v2 = Release {
        program,
        components,
        cache: root.join("compile-cache").into(),
    };
    let key = key_file(&root);
    let ports: Vec<u16> = (0..BOXES).map(|_| free_port()).collect();
    let dirs: Vec<PathBuf> = (1..=BOXES).map(|n| root.join(format!("box{n}"))).collect();
    let mut boxes: Vec<Host> = (1..=BOXES)
        .map(|n| v2.start(n, &dirs[usize::from(n) - 1], &ports, &[]))
        .collect();
    for b in &mut boxes {
        b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    }
    let ids: Vec<String> = boxes.iter_mut().map(booted_id).collect();
    // Boxes 1 and 2 entered by the owner's tool, 3 and 4 joining by box 1's invites: version 2's
    // two ways in.
    for k in [0, 1] {
        let from = boxes[k].mark();
        let (tool, code) = v2.ctl(
            "ctl enter",
            &[dirs[k].as_os_str(), OsStr::new("enter"), key.as_os_str()],
        );
        assert_eq!(code, Some(0), "{}", tool.tail());
        boxes[k].expect_after(from, STEP, "entered", |l| {
            l.starts_with("reply command=enter") && field(l, "mesh").is_some()
        });
    }
    for k in [2, 3] {
        let invite = ask(&mut boxes[0], "invite", "invite");
        let invite = field(&invite, "invite").expect("invite=").to_owned();
        boxes[k].send(&format!("join {invite}"));
        boxes[k].expect(STEP, "joined", |l| l.starts_with("joined "));
    }
    for (k, b) in boxes.iter_mut().enumerate() {
        for (j, id) in ids.iter().enumerate() {
            if j != k {
                b.expect(STEP * 2, "up", |l| health(l, id, "up"));
            }
        }
    }
    // The map's values, the objects, the app.
    for (k, v) in VALUES {
        boxes[0].send(&format!("put {k} {v}"));
        boxes[3].expect(STEP, "the value across", |l| {
            l.starts_with("changed ") && field(l, "key") == Some(k)
        });
    }
    let mut lines = Vec::new();
    for (k, size) in OBJECTS {
        boxes[0].send(&format!("object-make {k} {size} 1"));
        boxes[0].expect(STEP, "stored", |l| {
            l.starts_with("stored ") && field(l, "key") == Some(k)
        });
        // Read from box 4, once its map holds the key.
        let deadline = Instant::now() + STEP;
        let got = loop {
            let got = ask(&mut boxes[3], &format!("object-get {k}"), "object-get");
            if field(&got, "hash").is_some() || Instant::now() > deadline {
                break got;
            }
            std::thread::sleep(Duration::from_millis(300));
        };
        let hash = field(&got, "hash").unwrap_or_else(|| panic!("{got}"));
        lines.push(format!("object {k} hash={hash} size={size}"));
    }
    let marks: Vec<usize> = boxes.iter_mut().map(Host::mark).collect();
    let applied = ask(
        &mut boxes[0],
        &format!("app-apply {}", text(deployment().as_bytes())),
        "app-apply",
    );
    assert!(!applied.contains("refused="), "{applied}");
    let running = two_replicas(&mut boxes, &marks, STEP * 2);
    // Box 1's secret and lease, by the owner's tools of that release.
    let secret_file = root.join("provider-key");
    common::write_key(&secret_file, &format!("{SECRET}\n"));
    let d = dirs[0].as_os_str();
    for (name, args) in [
        (
            "ctl secret",
            vec![
                d,
                "secret".as_ref(),
                "provider".as_ref(),
                secret_file.as_os_str(),
            ],
        ),
        (
            "ctl lease new",
            vec![
                d,
                "lease".as_ref(),
                "anthropic".as_ref(),
                "new".as_ref(),
                "federation".as_ref(),
                "--issuer".as_ref(),
                ISSUER.as_ref(),
            ],
        ),
    ] {
        let (tool, code) = v2.ctl(name, &args);
        assert_eq!(code, Some(0), "{}", tool.tail());
    }
    let org = format!("organization={ORG}");
    let rule = format!("rule={RULE}");
    let url = format!(
        "token-url=https://{}:9/v1/oauth/token",
        bramble_box::HOST_LOOPBACK
    );
    let (tool, code) = v2.ctl(
        "ctl lease set",
        &[
            d,
            "lease".as_ref(),
            "anthropic".as_ref(),
            "set".as_ref(),
            org.as_ref(),
            rule.as_ref(),
            url.as_ref(),
        ],
    );
    assert_eq!(code, Some(0), "{}", tool.tail());
    // What each box says of itself, for the check to compare.
    for (k, b) in boxes.iter_mut().enumerate() {
        let n = k + 1;
        lines.push(format!("box {n} {}", rest(&ask(b, "id", "id"))));
        lines.push(format!("appnet {n} {}", rest(&ask(b, "appnet", "appnet"))));
        lines.push(format!("map {n} {}", rest(&ask(b, "map", "map"))));
        lines.push(format!("replica {n} {}", running.contains(&k)));
    }
    let version = boxes[0]
        .seen
        .iter()
        .find(|l| l.starts_with("host ready"))
        .and_then(|l| field(l, "manifest").map(str::to_owned))
        .unwrap_or_default();
    lines.push(format!("manifest {version}"));
    // Placement settles, then every box stops.
    std::thread::sleep(Duration::from_secs(5));
    for b in &mut boxes {
        assert!(b.stop(STEP), "{} stops", b.name);
    }
    for (k, dir) in dirs.iter().enumerate() {
        let to = fixtures().join(format!("box{}", k + 1));
        if to.exists() {
            std::fs::remove_dir_all(&to).unwrap();
        }
        common::copy_dir(dir, &to);
    }
    std::fs::write(fixtures().join("before.txt"), lines.join("\n") + "\n").unwrap();
    eprintln!("{}", lines.join("\n"));
}

/// Starts the fixture's boxes `which` (1-based) with this tree's `brambled`, each with `extra`.
fn start(
    this: &Release,
    dirs: &[PathBuf],
    ports: &[u16],
    which: &[u8],
    extra: &[&str],
) -> Vec<(u8, Host)> {
    let mut boxes: Vec<(u8, Host)> = which
        .iter()
        .map(|&n| (n, this.start(n, &dirs[usize::from(n) - 1], ports, extra)))
        .collect();
    for (_, b) in &mut boxes {
        b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    }
    boxes
}

/// The `crossing-awaiting` line box `b` printed, after it said so in the owner's words.
fn awaiting(b: &mut Host) -> String {
    let line = b.expect(STEP, "awaiting", |l| l.starts_with("crossing-awaiting "));
    b.expect(STEP, "what to type", |l| {
        l.starts_with("host crossing awaiting: ") && l.contains(" cross <owner key file>")
    });
    line
}

/// `brambled ctl <dir> cross <key file> [--leave-out <id>]...` with this tree's tool.
fn cross(this: &Release, dir: &Path, key: &Path, leave_out: &[&str]) -> (Host, Option<i32>) {
    let mut args = vec![dir.as_os_str(), OsStr::new("cross"), key.as_os_str()];
    for id in leave_out {
        args.push(OsStr::new("--leave-out"));
        args.push(OsStr::new(id));
    }
    this.ctl("ctl cross", &args)
}

/// The node ids and the old mesh of the fixture's boxes, as they said before they stopped.
fn fixture_ids() -> (Vec<String>, String) {
    let boxes = before_of("box");
    let ids = boxes
        .iter()
        .map(|l| field(l, "node").expect("node=").to_owned())
        .collect();
    let mesh = field(&boxes[0], "mesh").expect("mesh=").to_owned();
    (ids, mesh)
}

#[test]
fn v2_boxes_cross_by_one_command_and_keep_what_they_held() {
    let root = fresh("cross");
    let dirs = copy_fixtures(&root);
    let key = key_file(&root);
    let this = Release::this();
    let ports: Vec<u16> = (0..BOXES).map(|_| free_port()).collect();
    let (ids, old) = fixture_ids();
    let new = owner_mesh();
    let mut boxes = start(&this, &dirs, &ports, &[1, 2, 3, 4], &[]);

    // Each says what it is, keeps its key and waits.
    for (n, b) in &mut boxes {
        let i = usize::from(*n) - 1;
        assert_eq!(booted_id(b), ids[i], "box {n} keeps its key");
        let line = awaiting(b);
        assert_eq!(field(&line, "from"), Some(old.as_str()), "{line}");
        assert_eq!(field(&line, "mesh"), Some(new.as_str()), "{line}");
        assert_eq!(field(&line, "members"), Some("4"), "{line}");
    }
    let words = boxes[0]
        .1
        .seen
        .iter()
        .find(|l| l.starts_with("host crossing awaiting"))
        .cloned()
        .unwrap();
    eprintln!("before the crossing, box 1: {words}");

    // The crossing, typed at box 2.
    let marks: Vec<usize> = boxes.iter_mut().map(|(_, b)| b.mark()).collect();
    let at = Instant::now();
    let (tool, code) = cross(&this, &dirs[1], &key, &[]);
    let typed = at.elapsed();
    eprintln!(
        "ctl cross at box 2 ({} ms):\n{}",
        typed.as_millis(),
        tool.seen.join("\n")
    );
    assert_eq!(code, Some(0), "{}", tool.tail());
    assert!(
        tool.seen
            .iter()
            .any(|l| l.starts_with("host crossing done ") && field(l, "mesh") == Some(new.as_str())),
        "{}",
        tool.tail()
    );
    for (k, (n, b)) in boxes.iter_mut().enumerate() {
        let crossed = b.expect_after(marks[k], STEP, "crossed", |l| l.starts_with("crossed "));
        assert_eq!(field(&crossed, "from"), Some(old.as_str()), "box {n}");
        let said = b.expect_after(marks[k], STEP, "host crossed", |l| {
            l.starts_with("host crossed: ")
        });
        eprintln!(
            "box {n}, {} ms after the command: {said}",
            at.elapsed().as_millis()
        );
    }
    eprintln!(
        "every box crossed {} ms after the command",
        at.elapsed().as_millis()
    );

    // What they held, they hold.
    for (k, v) in VALUES {
        for (n, b) in &mut boxes {
            let got = ask(b, &format!("get {k}"), "get");
            assert_eq!(field(&got, "value"), Some(v), "box {n}: {got}");
        }
    }
    for line in before_of("object") {
        let k = line.split(' ').next().unwrap();
        for (n, b) in &mut boxes {
            let got = ask(b, &format!("object-get {k}"), "object-get");
            assert_eq!(field(&got, "hash"), field(&line, "hash"), "box {n}: {got}");
            assert_eq!(field(&got, "size"), field(&line, "size"), "box {n}: {got}");
        }
        eprintln!("object {k} read back from every box");
    }
    let mut hosts: Vec<Host> = boxes.into_iter().map(|(_, b)| b).collect();
    let started = Instant::now();
    let running = two_replicas(&mut hosts, &marks, STEP * 4);
    eprintln!(
        "the app's replicas ready on boxes {:?}, {} ms after the command",
        running.iter().map(|k| k + 1).collect::<Vec<_>>(),
        (typed + started.elapsed()).as_millis()
    );

    // What changed, and what did not.
    let mut changed = Vec::new();
    for (k, b) in hosts.iter_mut().enumerate() {
        let n = k + 1;
        for (kind, word) in [("box", "id"), ("appnet", "appnet"), ("map", "map")] {
            let was = before_of(kind)
                .into_iter()
                .find_map(|l| l.strip_prefix(&format!("{n} ")).map(str::to_owned))
                .unwrap_or_default();
            let now = rest(&ask(b, word, word));
            if was == now {
                eprintln!("same box {n} {kind}: {now}");
            } else {
                eprintln!("changed box {n} {kind}: before {was}; after {now}");
                changed.push((n, kind));
            }
        }
        let id = rest(&ask(b, "id", "id"));
        assert_eq!(field(&id, "node"), Some(ids[k].as_str()), "box {n}");
        assert_eq!(field(&id, "mesh"), Some(new.as_str()), "box {n}");
    }
    eprintln!("what changed: {changed:?}");

    // The key: in no line of a box or of the tool, in no file of the run but its own, in no
    // box's command line or environment (on Linux, as `/proc` holds them).
    let key_text = std::fs::read_to_string(&key).unwrap();
    let needles = needles(&key_text.trim_end()[bramble_owner::PREFIX.len()..], &OWNER);
    for p in hosts.iter().chain(std::iter::once(&tool)) {
        for line in &p.seen {
            assert!(
                !holds(line.as_bytes(), &needles),
                "{} wrote the key: {line}",
                p.name
            );
        }
    }
    let mut files = Vec::new();
    list(&root, &mut files);
    for file in files.iter().filter(|f| **f != key) {
        let held = std::fs::read(file).unwrap_or_default();
        assert!(!holds(&held, &needles), "{} holds the key", file.display());
    }
    for (k, b) in hosts.iter().enumerate() {
        let args = [dirs[k].to_str().unwrap_or_default()];
        assert!(
            !holds(&process_text(b, &args), &needles),
            "{} holds the key in its command line or environment",
            b.name
        );
    }
    eprintln!("the key in no line, no file but its own, no box's command line or environment");
    for b in &mut hosts {
        assert!(b.stop(STEP), "{} stops", b.name);
    }

    // The signaller root `ctl enter` wrote from the owner key: the same key, the same root, and
    // the crossing writes none; the file is as it was, and a box joined by an invite still has
    // none.
    for (k, dir) in dirs.iter().enumerate() {
        let n = k + 1;
        let file = |d: &Path| d.join("meeting").join("signaller-root");
        let was = std::fs::read(file(&fixtures().join(format!("box{n}")))).ok();
        let now = std::fs::read(file(dir)).ok();
        assert_eq!(now, was, "box {n}'s signaller root");
        match now {
            Some(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                assert_eq!(
                    text.trim_end(),
                    owner_root(),
                    "box {n}: the owner key's root"
                );
                eprintln!("same box {n} signaller root: the file untouched, the owner key's root");
            }
            None => {
                eprintln!("same box {n} signaller root: none (joined by an invite), none written")
            }
        }
    }
}

/// The boxes as the release's first minutes start them: no peer and no address, each finding the
/// others only on the LAN. A box that awaits is in no mesh, so nothing but its awaiting dials the
/// crossed box (4c's check gave every box every other's address, and missed it; decision 0081).
#[test]
fn boxes_found_only_on_the_lan_cross_by_one_command() {
    let root = fresh("cross-found");
    let dirs = copy_fixtures(&root);
    let key = key_file(&root);
    let this = Release::this();
    let hello = free_port();
    let new = owner_mesh();
    let mut boxes: Vec<Host> = (1..=BOXES)
        .map(|n| this.start_found(n, &dirs[usize::from(n) - 1], hello))
        .collect();
    for b in &mut boxes {
        b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
        awaiting(b);
    }
    let marks: Vec<usize> = boxes.iter_mut().map(Host::mark).collect();
    let at = Instant::now();
    let (tool, code) = cross(&this, &dirs[1], &key, &[]);
    assert_eq!(code, Some(0), "{}", tool.tail());
    for (k, b) in boxes.iter_mut().enumerate() {
        let crossed = b.expect_after(marks[k], STEP, "crossed", |l| l.starts_with("crossed "));
        assert_eq!(field(&crossed, "mesh"), Some(new.as_str()), "box {}", k + 1);
        eprintln!(
            "box {}, found on the LAN only, crossed {} ms after the command",
            k + 1,
            at.elapsed().as_millis()
        );
    }
    for (k, v) in VALUES {
        for b in &mut boxes {
            let got = ask(b, &format!("get {k}"), "get");
            assert_eq!(field(&got, "value"), Some(v), "{}: {got}", b.name);
        }
    }
    for b in &mut boxes {
        assert!(b.stop(STEP), "{} stops", b.name);
    }
}

#[test]
fn the_crossings_failures() {
    let root = fresh("cross-failures");
    let dirs = copy_fixtures(&root);
    let key = key_file(&root);
    let this = Release::this();
    let ports: Vec<u16> = (0..BOXES).map(|_| free_port()).collect();
    let (ids, old) = fixture_ids();
    let new = owner_mesh();

    // Box 3 alone, its peers off: it writes its first write (`gossip/held`) and awaits; stopped
    // hard there, before any record (the power lost between its two writes).
    let mut three = start(&this, &dirs, &ports, &[3], &[]).remove(0).1;
    awaiting(&mut three);
    three.kill();

    // Boxes 1 and 2 up; 3 and 4 off.
    let mut boxes = start(&this, &dirs, &ports, &[1, 2], &[]);
    for (_, b) in &mut boxes {
        awaiting(b);
    }

    // A wrong key: the box refuses it in words, and nothing crosses.
    let other = key_file_of(&root, "other.key", &common::OWNER);
    let (tool, code) = cross(&this, &dirs[0], &other, &[]);
    assert_ne!(code, Some(0), "{}", tool.tail());
    let said = tool.tail();
    eprintln!("a wrong key:\n{said}");
    assert!(said.contains("records of another mesh"), "{said}");
    assert!(said.contains("the box awaits"), "{said}");

    // A --leave-out that names no old member: refused, nothing typed.
    let stranger = "ab".repeat(32);
    let (tool, code) = cross(&this, &dirs[0], &key, &[&stranger]);
    assert_ne!(code, Some(0));
    assert!(
        tool.tail().contains("not one of the 4 members"),
        "{}",
        tool.tail()
    );

    // The crossing at box 1, box 4 left out; typed twice, the second takes nothing new.
    let marks: Vec<usize> = boxes.iter_mut().map(|(_, b)| b.mark()).collect();
    let (tool, code) = cross(&this, &dirs[0], &key, &[&ids[3]]);
    assert_eq!(code, Some(0), "{}", tool.tail());
    eprintln!("the crossing, box 4 left out:\n{}", tool.seen.join("\n"));
    for (k, (_, b)) in boxes.iter_mut().enumerate() {
        b.expect_after(marks[k], STEP, "crossed", |l| l.starts_with("crossed "));
    }
    let (again, code) = cross(&this, &dirs[0], &key, &[&ids[3]]);
    assert_eq!(code, Some(0), "{}", again.tail());
    let reply = again
        .seen
        .iter()
        .find(|l| l.starts_with("reply command=records"))
        .cloned()
        .unwrap();
    assert_eq!(
        (field(&reply, "taken"), field(&reply, "held")),
        (Some("0"), Some("4")),
        "{reply}"
    );
    eprintln!("typed twice: {reply}");

    // Box 3, off during the crossing and stopped after its first write: started, it crosses.
    let mut three = start(&this, &dirs, &ports, &[3], &[]).remove(0).1;
    awaiting(&mut three);
    let crossed = three.expect(STEP, "crossed", |l| l.starts_with("crossed "));
    assert_eq!(field(&crossed, "mesh"), Some(new.as_str()));
    assert_eq!(booted_id(&mut three), ids[2]);

    // Box 4, left out: it awaits, then says it was left out and what to type, and is refused
    // the mesh's services as any box that is not a member.
    let mut four = start(&this, &dirs, &ports, &[4], &[]).remove(0).1;
    awaiting(&mut four);
    let left = four.expect(STEP, "left out", |l| l.starts_with("crossing-left-out "));
    assert_eq!(field(&left, "from"), Some(old.as_str()));
    let words = four.expect(STEP, "what to type", |l| {
        l.starts_with("host crossing left-out: ") && l.contains(" enter <owner key file>")
    });
    eprintln!("box 4: {words}");
    let id = rest(&ask(&mut four, "id", "id"));
    let refused = ask(&mut four, "object-get web/big", "object-get");
    assert!(refused.contains("refused="), "{refused}");
    eprintln!("box 4 asked for an object: {refused}; its id: {id}");
    assert!(four.seen.iter().all(|l| !l.starts_with("crossed ")));

    for b in boxes
        .iter_mut()
        .map(|(_, b)| b)
        .chain([&mut three, &mut four])
    {
        assert!(b.stop(STEP), "{} stops", b.name);
    }
}

#[test]
fn typed_at_two_boxes_at_once() {
    let root = fresh("cross-twice");
    let dirs = copy_fixtures(&root);
    let key = key_file(&root);
    let this = Release::this();
    let ports: Vec<u16> = (0..BOXES).map(|_| free_port()).collect();
    let mut boxes = start(&this, &dirs, &ports, &[1, 2, 3, 4], &[]);
    for (_, b) in &mut boxes {
        awaiting(b);
    }
    let marks: Vec<usize> = boxes.iter_mut().map(|(_, b)| b.mark()).collect();
    let (one, two) = std::thread::scope(|s| {
        let a = s.spawn(|| cross(&this, &dirs[0], &key, &[]));
        let b = s.spawn(|| cross(&this, &dirs[2], &key, &[]));
        (a.join().unwrap(), b.join().unwrap())
    });
    for (tool, code) in [&one, &two] {
        assert_eq!(*code, Some(0), "{}", tool.tail());
        eprintln!("{}", tool.seen.join("\n"));
    }
    for (k, (_, b)) in boxes.iter_mut().enumerate() {
        b.expect_after(marks[k], STEP, "crossed", |l| l.starts_with("crossed "));
    }
    // In step: the same records on every box, one seed and four grants.
    std::thread::sleep(Duration::from_secs(3));
    let digests: BTreeSet<String> = boxes
        .iter_mut()
        .map(|(_, b)| {
            b.mark();
            b.seen
                .iter()
                .rev()
                .find(|l| l.starts_with("digest "))
                .map(|l| {
                    format!(
                        "{} {}",
                        field(l, "value").unwrap_or(""),
                        field(l, "records").unwrap_or("")
                    )
                })
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(digests.len(), 1, "one set of records: {digests:?}");
    for (_, b) in &mut boxes {
        assert!(b.stop(STEP), "{} stops", b.name);
    }
}
