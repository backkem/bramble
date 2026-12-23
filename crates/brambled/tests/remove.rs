//! A removal on real boxes (decision 0081, section 6): three boxes, each with its app space, each
//! entered by `brambled ctl <dir> enter` from one key file; objects put and Pages applied, a
//! replica on two. The owner removes one that runs a replica and holds copies, by `brambled ctl
//! <dir> remove <node id> <key file>` typed through another box: the removed box says `removed`
//! with the record and its issuer, stops its replica and takes no write; the others count it out,
//! start a replica in its place and hold every object between them. Started again from its files it
//! says `removed` again and its owner's admission is refused `ended-key`; started from a new
//! directory and entered with the same key, it is a new node and a member. No line, file or
//! process of the run holds eight characters of the key. Printed, asserting nothing (an
//! observation for the owner's open question): what the removed box still holds at rest (its
//! objects' copies by count and bytes, its map, its records, a secret and a lease) and its links.
//!
//! And the box's own acts: a member's `remove` of a box it neither admitted nor invited refused in
//! the core's words, nothing taken; the invite's issuer's `remove` of the box another member
//! admitted on its invite taken, the removed box naming it (the owner's answer of 2026-12-15); a
//! box leaving for good (`ctl leave --for-good`), naming itself, and saying so again at its next
//! start.

mod common;
mod owner;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{
    BOOT, Host, STEP, booted_id, enter, field, free_port, fresh, health, list, write_key,
};
use owner::{holds, needles, process_text};

/// Gossip's `down` and the reconciler's stand-in interval are not waited for here: a box that is
/// no member is placed on no more. Room for the replica's start, its first compile on that box
/// included.
const COVER: Duration = Duration::from_secs(75);

/// The app.
const APP: &str = "web";

/// Objects put before the removal.
const OBJECTS: usize = 6;

/// Pages as a Deployment of two replicas of the tree's image `pages:1`.
fn deployment() -> String {
    format!(
        r#"{{"apiVersion":"apps/v1","kind":"Deployment","metadata":{{"name":"{APP}","labels":{{"app":"{APP}"}}}},"spec":{{"replicas":2,"selector":{{"matchLabels":{{"app":"{APP}"}}}},"template":{{"metadata":{{"labels":{{"app":"{APP}"}}}},"spec":{{"containers":[{{"name":"web","image":"pages:1","env":[{{"name":"app.bramble-app-pages.bucket","value":"web"}}],"ports":[{{"containerPort":8080}}]}}]}}}}}}}}"#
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

/// Starts box `n` of `ports` in `dir`, every other box a peer host and a node to dial.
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

/// Runs `brambled` with `args` to its end; its exit code, and the process for its lines.
fn tool(name: &str, args: &[OsString]) -> (Host, Option<i32>) {
    let mut t = Host::spawn(name, args);
    let code = t.exited(STEP);
    (t, code)
}

fn ctl(dir: &Path, rest: &[&str]) -> Vec<OsString> {
    let mut args = vec![OsString::from("ctl"), dir.into()];
    args.extend(rest.iter().map(OsString::from));
    args
}

/// How many objects box `b` holds.
fn objects(b: &mut Host) -> usize {
    let from = b.mark();
    b.send("objects");
    let reply = b.expect_after(from, STEP, "objects", |l| {
        l.starts_with("reply command=objects")
    });
    field(&reply, "held")
        .and_then(|h| h.parse().ok())
        .unwrap_or_else(|| panic!("{reply}"))
}

/// An invite of `on`'s.
fn invite(on: &mut Host) -> String {
    let from = on.mark();
    on.send("invite");
    let reply = on.expect_after(from, STEP, "an invite", |l| {
        l.starts_with("reply command=invite") && field(l, "invite").is_some()
    });
    field(&reply, "invite").expect("invite=").to_owned()
}

/// An observation for the owner's open question (decision 0081, section 6), asserting nothing
/// that needs a rule there is not: what the removed box still holds at rest, and which links it
/// keeps or is given. Printed.
fn observe_at_rest(
    boxes: &mut [Host],
    victim: usize,
    ids: &[String],
    dirs: &[PathBuf],
    marks: &[usize],
) {
    std::thread::sleep(Duration::from_secs(3));
    let n = victim + 1;
    let ask = |b: &mut Host, line: &str, word: &str| {
        let from = b.mark();
        b.send(line);
        let want = format!("reply command={word} ");
        b.expect_after(from, STEP, word, |l| l.starts_with(&want))
    };
    let v = &mut boxes[victim];
    let objects = ask(v, "objects", "objects");
    let map = ask(v, "map", "map");
    let digest = v
        .seen
        .iter()
        .rev()
        .find(|l| l.starts_with("digest "))
        .cloned()
        .unwrap_or_default();
    let mut files = Vec::new();
    list(&dirs[victim].join("objects"), &mut files);
    let bytes: u64 = files
        .iter()
        .map(|f| std::fs::metadata(f).map_or(0, |m| m.len()))
        .sum();
    eprintln!(
        "at rest, removed box {n}: objects held={} bytes={} ({} files, {bytes} bytes on disk) \
         of {OBJECTS} made",
        field(&objects, "held").unwrap_or("?"),
        field(&objects, "bytes").unwrap_or("?"),
        files.len()
    );
    eprintln!(
        "at rest, removed box {n}: map count={} digest={}",
        field(&map, "count").unwrap_or("?"),
        field(&map, "digest").unwrap_or("?")
    );
    for k in (0..boxes.len()).filter(|k| *k != victim) {
        let theirs = ask(&mut boxes[k], "map", "map");
        eprintln!(
            "at rest, box {}: map count={} digest={}",
            k + 1,
            field(&theirs, "count").unwrap_or("?"),
            field(&theirs, "digest").unwrap_or("?")
        );
    }
    eprintln!(
        "at rest, removed box {n}: records={} (its last digest line)",
        field(&digest, "records").unwrap_or("?")
    );
    for (what, path) in [
        ("secret", "secrets/provider"),
        ("lease", "leases/anthropic"),
    ] {
        eprintln!(
            "at rest, removed box {n}: {what} {path} {}",
            if dirs[victim].join(path).is_file() {
                "kept"
            } else {
                "gone"
            }
        );
    }
    // Its links: each peer's last link line since the removal.
    for (k, id) in ids.iter().enumerate().filter(|(k, _)| *k != victim) {
        let last = |b: &Host, from: usize, peer: &str| {
            b.seen[from..]
                .iter()
                .rev()
                .find(|l| {
                    (l.starts_with("link-up ") || l.starts_with("link-down "))
                        && field(l, "peer") == Some(peer)
                })
                .cloned()
                .unwrap_or_else(|| "no link line since the removal (as it was)".to_owned())
        };
        eprintln!(
            "at rest, removed box {n}'s link with box {}: {}",
            k + 1,
            last(&boxes[victim], marks[victim], id)
        );
        eprintln!(
            "at rest, box {}'s link with removed box {n}: {}",
            k + 1,
            last(&boxes[k], marks[k], &ids[victim])
        );
    }
}

#[test]
fn the_owner_removes_a_box_that_runs_a_replica() {
    let root = fresh("remove");
    // A made-up key, not a pattern a file would hold by chance.
    let bytes: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(53).wrapping_add(7));
    let secret = bramble_owner::OwnerSecret::from_bytes(&bytes);
    let key_text = bramble_owner::encode(&secret);
    drop(secret);
    let key = root.join("owner.key");
    write_key(&key, &format!("{key_text}\n"));
    let key_arg = key.to_str().expect("a path");

    let ports: Vec<u16> = (0..3).map(|_| free_port()).collect();
    let dirs: Vec<PathBuf> = (1..=3).map(|n| root.join(format!("box{n}"))).collect();
    let mut boxes: Vec<Host> = (1..=3u8)
        .map(|n| start(n, &dirs[usize::from(n) - 1], &ports))
        .collect();
    for b in &mut boxes {
        b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    }
    let ids: Vec<String> = boxes.iter_mut().map(booted_id).collect();
    let mut tools = Vec::new();
    for dir in &dirs {
        let (t, code) = tool("ctl enter", &ctl(dir, &["enter", key_arg]));
        assert_eq!(code, Some(0), "{}", t.tail());
        tools.push(t);
        // A made-up secret and a lease on every box, for what the removed one keeps of them.
        let secret = root.join("made-up-secret");
        write_key(&secret, "mu-0e1d2c3b4a5968778695a4b3\n");
        let s = secret.to_str().expect("a path");
        for (name, args) in [
            ("ctl secret", vec!["secret", "provider", s]),
            (
                "ctl lease",
                vec![
                    "lease",
                    "anthropic",
                    "new",
                    "federation",
                    "--issuer",
                    "https://bramble.invalid/owner/0a0b0c0d",
                ],
            ),
        ] {
            let (t, code) = tool(name, &ctl(dir, &args));
            assert_eq!(code, Some(0), "{}", t.tail());
        }
    }
    for (k, b) in boxes.iter_mut().enumerate() {
        for (j, id) in ids.iter().enumerate() {
            if j != k {
                b.expect(STEP, "up", |l| health(l, id, "up"));
            }
        }
    }

    // Objects, safe on two boxes each; Pages, a replica on two.
    for i in 0..OBJECTS {
        boxes[0].send(&format!("object-make photos/{i} 3000 1"));
    }
    for i in 0..OBJECTS {
        let key = format!("photos/{i}");
        boxes[0].expect(STEP, "safe", |l| {
            l.starts_with("safe ") && field(l, "key") == Some(key.as_str())
        });
    }
    let marks: Vec<usize> = boxes.iter_mut().map(Host::mark).collect();
    boxes[0].send(&format!("app-apply {}", text(deployment().as_bytes())));
    boxes[0].expect_after(marks[0], STEP, "applied", |l| {
        l.starts_with("reply command=app-apply") && !l.contains("refused=")
    });
    let deadline = Instant::now() + STEP * 2;
    let mut running = BTreeSet::new();
    while running.len() < 2 && Instant::now() < deadline {
        for (k, b) in boxes.iter_mut().enumerate() {
            if b.wait_after(marks[k], Duration::from_millis(200), |l| {
                l.starts_with("replica-ready ") && field(l, "app") == Some(APP)
            })
            .is_some()
            {
                running.insert(k);
            }
        }
    }
    assert_eq!(running.len(), 2, "two boxes run a replica: {running:?}");
    let held: Vec<usize> = boxes.iter_mut().map(objects).collect();
    eprintln!("replicas on boxes {running:?}; objects held {held:?}");
    let victim = *running
        .iter()
        .find(|k| held[**k] > 0)
        .expect("a box that runs a replica and holds copies");
    let third = (0..3).find(|k| !running.contains(k)).expect("a third box");
    let through = (0..3).find(|k| *k != victim).expect("another box");

    // The owner removes it, through another box's console.
    let marks: Vec<usize> = boxes.iter_mut().map(Host::mark).collect();
    let at = Instant::now();
    let (t, code) = tool(
        "ctl remove",
        &ctl(&dirs[through], &["remove", &ids[victim], key_arg]),
    );
    assert_eq!(code, Some(0), "{}", t.tail());
    let taken = t
        .seen
        .iter()
        .find(|l| l.starts_with("taken-back "))
        .cloned()
        .unwrap_or_else(|| panic!("no taken-back line:\n{}", t.tail()));
    let record = field(&taken, "record").expect("record=").to_owned();
    tools.push(t);

    let removed = boxes[victim].expect_after(marks[victim], STEP, "removed", |l| {
        l.starts_with("removed ")
    });
    eprintln!(
        "{} ms after the tool was started: {removed}",
        at.elapsed().as_millis()
    );
    assert_eq!(
        field(&removed, "record"),
        Some(record.as_str()),
        "{removed}"
    );
    assert_eq!(field(&removed, "by"), Some("owner"), "{removed}");
    // The node writes a value's spaces as `\x20`.
    assert!(
        removed
            .replace("\\x20", " ")
            .contains("never be a member again"),
        "{removed}"
    );
    let stopped = boxes[victim].expect_after(marks[victim], STEP, "its replica stopped", |l| {
        l.starts_with("replica-stop ") && field(l, "app") == Some(APP)
    });
    eprintln!("{} ms: {stopped}", at.elapsed().as_millis());
    for k in (0..3).filter(|k| *k != victim) {
        boxes[k].expect_after(marks[k], STEP, "the removed box counted out", |l| {
            l.starts_with("member-removed ") && field(l, "node") == Some(ids[victim].as_str())
        });
    }
    let ready = boxes[third].expect_after(marks[third], COVER, "a replica in its place", |l| {
        l.starts_with("replica-ready ") && field(l, "app") == Some(APP)
    });
    eprintln!("{} ms: box {} {ready}", at.elapsed().as_millis(), third + 1);
    // Every object on both boxes left (two copies each, and two boxes).
    let deadline = Instant::now() + COVER;
    let mut left = Vec::new();
    while Instant::now() < deadline {
        left = (0..3)
            .filter(|k| *k != victim)
            .map(|k| objects(&mut boxes[k]))
            .collect();
        if left.iter().all(|n| *n == OBJECTS) {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    assert!(
        left.iter().all(|n| *n == OBJECTS),
        "the boxes left hold {left:?} of {OBJECTS}"
    );
    eprintln!(
        "{} ms: every object on both boxes left",
        at.elapsed().as_millis()
    );
    observe_at_rest(&mut boxes, victim, &ids, &dirs, &marks);
    // The removed box takes no write, and says what it still reads.
    let from = boxes[victim].mark();
    boxes[victim].send("put after/removal yes");
    let put = boxes[victim].expect_after(from, STEP, "its put", |l| {
        l.starts_with("reply command=put")
    });
    assert!(put.contains("refused"), "{put}");
    boxes[victim].send("object-get photos/0");
    let got = boxes[victim].expect_after(from, STEP, "its read", |l| {
        l.starts_with("reply command=object-get")
    });
    eprintln!("the removed box: {put}; {got}");

    // Started again from its files: it says so again, and stays out.
    assert!(boxes[victim].stop(STEP), "{}", boxes[victim].tail());
    let mut again = start(victim as u8 + 1, &dirs[victim], &ports);
    again.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let said = again.expect(STEP, "removed again", |l| l.starts_with("removed "));
    assert_eq!(field(&said, "record"), Some(record.as_str()), "{said}");
    assert!(
        !again.seen.iter().any(|l| l.starts_with("host new-box")),
        "a box with its files is no new box:\n{}",
        again.tail()
    );
    let marks: Vec<usize> = boxes.iter_mut().map(Host::mark).collect();
    let (t, code) = tool("ctl enter again", &ctl(&dirs[victim], &["enter", key_arg]));
    assert_eq!(code, Some(1), "its key is ended: {}", t.tail());
    assert!(
        t.seen.iter().any(|l| l.contains("ended-key")),
        "refused in the core's words:\n{}",
        t.tail()
    );
    tools.push(t);
    std::thread::sleep(Duration::from_secs(5));
    for k in (0..3).filter(|k| *k != victim) {
        assert!(
            !boxes[k].seen[marks[k]..]
                .iter()
                .any(|l| l.starts_with("member-added ") && l.contains(&ids[victim])),
            "box {} counts the removed box again",
            k + 1
        );
    }
    assert!(again.stop(STEP), "{}", again.tail());
    boxes[victim] = again;

    // From a new directory, under a new key, entered by the same owner: a new node.
    let fresh_dir = root.join("box-new");
    let mut new = start(victim as u8 + 1, &fresh_dir, &ports);
    new.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let new_id = booted_id(&mut new);
    assert_ne!(new_id, ids[victim], "a new directory is a new node");
    let (t, code) = tool("ctl enter new", &ctl(&fresh_dir, &["enter", key_arg]));
    assert_eq!(code, Some(0), "{}", t.tail());
    tools.push(t);
    for k in (0..3).filter(|k| *k != victim) {
        boxes[k].expect_after(marks[k], STEP, "the new node", |l| {
            l.starts_with("member-added ") && field(l, "node") == Some(new_id.as_str())
        });
    }
    new.expect(STEP, "the others up", |l| {
        (0..3)
            .filter(|k| *k != victim)
            .any(|k| health(l, &ids[k], "up"))
    });

    // The key: in no line of any process, in no file of the run but its own, in no box's
    // command line or environment.
    let needles = needles(&key_text[bramble_owner::PREFIX.len()..], &bytes);
    for p in boxes.iter().chain(&tools).chain(std::iter::once(&new)) {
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
    for (k, b) in boxes.iter().enumerate().filter(|(k, _)| *k != victim) {
        let args = [dirs[k].to_str().unwrap_or_default()];
        assert!(
            !holds(&process_text(b, &args), &needles),
            "{} holds the key",
            b.name
        );
    }
    for (k, b) in boxes.iter_mut().enumerate() {
        if k != victim {
            assert!(b.stop(STEP), "{}", b.tail());
        }
    }
    assert!(new.stop(STEP), "{}", new.tail());
}

#[test]
fn an_inviter_removes_what_its_invite_brought_in_and_a_box_leaves_for_good() {
    let root = fresh("remove-own");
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
    // A joiner's invite is taken by whichever member answers it first, which signs its membership
    // grant. Box 2 joins on box 1's invite, box 1 the only member. Box 3 joins on box 2's invite
    // while box 2 is stopped, so box 1 answers and admits it: box 2 is its inviter, box 1 its
    // admitter.
    let token = invite(&mut boxes[0]);
    boxes[1].send(&format!("join {token}"));
    boxes[1].expect(STEP, "joined", |l| l.starts_with("joined "));
    boxes[1].expect(STEP, "up", |l| health(l, &ids[0], "up"));
    let token = invite(&mut boxes[1]);
    assert!(boxes[1].stop(STEP), "{}", boxes[1].tail());
    boxes[2].send(&format!("join {token}"));
    boxes[2].expect(STEP, "joined", |l| l.starts_with("joined "));
    boxes[1] = start(2, &dirs[1], &ports);
    boxes[1].expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    for (k, b) in boxes.iter_mut().enumerate() {
        for (j, id) in ids.iter().enumerate() {
            if j != k {
                b.expect(STEP, "up", |l| health(l, id, "up"));
            }
        }
    }

    // Box 3 neither admitted nor invited box 2: refused, in the core's words, nothing taken.
    let marks: Vec<usize> = boxes.iter_mut().map(Host::mark).collect();
    let (t, code) = tool("ctl remove by 3", &ctl(&dirs[2], &["remove", &ids[1]]));
    assert_eq!(code, Some(1), "{}", t.tail());
    assert!(
        t.seen.iter().any(|l| l.starts_with("access ")) && t.tail().contains("authority"),
        "refused in the core's words:\n{}",
        t.tail()
    );
    // Box 2 invited box 3, which box 1 admitted: taken, and the removed box names box 2.
    let (t, code) = tool("ctl remove by 2", &ctl(&dirs[1], &["remove", &ids[2]]));
    assert_eq!(code, Some(0), "{}", t.tail());
    let removed = boxes[2].expect_after(marks[2], STEP, "removed", |l| l.starts_with("removed "));
    assert_eq!(field(&removed, "by"), Some(ids[1].as_str()), "{removed}");
    assert!(
        !boxes[1].seen[marks[1]..]
            .iter()
            .any(|l| l.starts_with("removed ")),
        "box 3's refused taking back removed nothing"
    );
    boxes[0].expect_after(marks[0], STEP, "box 3 counted out", |l| {
        l.starts_with("member-removed ") && field(l, "node") == Some(ids[2].as_str())
    });

    // Box 2 leaves for good: its own key, named in its line.
    let (t, code) = tool("ctl leave", &ctl(&dirs[1], &["leave", "--for-good"]));
    assert_eq!(code, Some(0), "{}", t.tail());
    let said = t
        .seen
        .iter()
        .find(|l| l.starts_with("removed "))
        .cloned()
        .unwrap_or_else(|| panic!("the tool prints the box's removed line:\n{}", t.tail()));
    assert_eq!(field(&said, "by"), Some(ids[1].as_str()), "{said}");
    boxes[0].expect_after(marks[0], STEP, "box 2 counted out", |l| {
        l.starts_with("member-removed ") && field(l, "node") == Some(ids[1].as_str())
    });
    // Again, it is refused: it is no member.
    let (t, code) = tool("ctl leave again", &ctl(&dirs[1], &["leave", "--for-good"]));
    assert_eq!(code, Some(1), "{}", t.tail());

    // Started again, it says so again.
    assert!(boxes[1].stop(STEP), "{}", boxes[1].tail());
    let mut again = start(2, &dirs[1], &ports);
    again.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let said = again.expect(STEP, "removed again", |l| l.starts_with("removed "));
    assert_eq!(field(&said, "by"), Some(ids[1].as_str()), "{said}");
    assert!(again.stop(STEP), "{}", again.tail());
    for k in [0, 2] {
        assert!(boxes[k].stop(STEP), "{}", boxes[k].tail());
    }
}
