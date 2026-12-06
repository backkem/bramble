//! A box's files damaged on purpose (decision 0053, "The rule"): a box writes a few dozen times
//! and stops; then, each on a copy of its directory, a write cut off, a file cut short, bytes
//! flipped, a half copy, and nothing left that holds. Each time the node says what it found and
//! comes back to the last good state by the rule, as the same node, or refuses to start as
//! another.
//!
//! The listing of the box's directory after the writes is printed: what a node's files look like.

mod common;

use std::path::{Path, PathBuf};

use common::{BOOT, Host, STEP, booted_id, copy_dir, field, fresh};

/// The files of `disk` in `dir`, by name, with their sizes.
fn listing(dir: &Path, disk: &str) -> Vec<(String, u64)> {
    let mut out: Vec<(String, u64)> = std::fs::read_dir(dir.join(disk))
        .map(|d| {
            d.filter_map(Result::ok)
                .map(|e| {
                    let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                    (e.file_name().to_string_lossy().into_owned(), size)
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// The newest file of `disk` whose name starts with `prefix`: a snapshot's part with `parts`, else
/// a file whose name has no `.`.
fn newest(dir: &Path, disk: &str, prefix: &str, parts: bool) -> PathBuf {
    let name = listing(dir, disk)
        .into_iter()
        .map(|(n, _)| n)
        .rfind(|n| n.starts_with(prefix) && n.contains('.') == parts)
        .unwrap_or_else(|| {
            panic!(
                "no {prefix} file in {}: {:?}",
                dir.display(),
                listing(dir, disk)
            )
        });
    dir.join(disk).join(name)
}

/// Flips one byte in the middle of a file.
fn flip(file: &Path) {
    let mut bytes = std::fs::read(file).expect("the file");
    let at = bytes.len() / 2;
    bytes[at] ^= 0x5a;
    std::fs::write(file, bytes).expect("flipping");
}

/// How many entries the node's map holds, and whether it is a member.
fn map(on: &mut Host) -> (u64, String) {
    let from = on.mark();
    on.send("map");
    let line = on.expect_after(from, STEP, "the map", |l| {
        l.starts_with("reply command=map")
    });
    (
        field(&line, "count")
            .and_then(|c| c.parse().ok())
            .unwrap_or(0),
        field(&line, "member").unwrap_or("?").to_owned(),
    )
}

/// Starts the box in `dir` and waits for its first lines: `booted`, or the refusal.
fn start(dir: &Path) -> Host {
    let mut b = Host::start(1, dir, 0, &[], &[]);
    b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    b.expect(STEP, "booted or refused", |l| {
        l.starts_with("booted ") || l.starts_with("disk-refused ")
    });
    b
}

#[test]
fn damaged_files_come_back_by_the_rule_or_are_refused() {
    let root = fresh("damage");
    let dir = root.join("box");

    // A box that founds a mesh, keeps two objects and writes 70 entries, one write each.
    let mut b = start(&dir);
    let id = booted_id(&mut b);
    b.send("claim");
    b.expect(STEP, "claimed", |l| l.starts_with("reply command=claim"));
    b.send("object-make photos/a 2000 1");
    b.send("object-make photos/b 70000 1");
    for key in ["photos/a", "photos/b"] {
        b.expect(STEP, "stored", |l| {
            l.starts_with("stored ") && field(l, "key") == Some(key)
        });
    }
    for i in 0..70 {
        b.send(&format!("put notes/{i:03} value-{i}"));
    }
    let (count, _) = loop {
        let m = map(&mut b);
        if m.0 >= 72 {
            break m;
        }
    };
    assert!(b.stop(STEP), "the box stops");
    eprintln!("the box's directory after {count} entries:");
    for disk in ["state", "objects"] {
        for (name, size) in listing(&dir, disk) {
            eprintln!("  {disk}/{name}  {size}");
        }
    }

    // Each damage on a copy of the stopped box's directory.
    let case = |name: &str, damage: &dyn Fn(&Path)| -> (Vec<String>, Host) {
        let copy = root.join(name).join("box");
        copy_dir(&dir, &copy);
        damage(&copy);
        let b = start(&copy);
        let said: Vec<String> = b
            .seen
            .iter()
            .filter(|l| l.starts_with("disk-"))
            .cloned()
            .collect();
        eprintln!("{name}: {said:?}");
        (said, b)
    };

    // A write cut off: the newest log cut in half. The writes before it stand; it is set aside.
    let newest_log = newest(&dir, "state", "log-", false);
    let cut = newest_log
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (said, mut b) = case("cut-off", &|d| {
        let log = newest(d, "state", "log-", false);
        let bytes = std::fs::read(&log).expect("the log");
        std::fs::write(&log, &bytes[..bytes.len() / 2]).expect("cutting it");
    });
    assert!(
        said.iter().any(|l| l.starts_with("disk-recovered ")
            && l.contains(&format!("damaged={cut}:"))
            && l.contains(&format!("lost={cut}"))),
        "{said:?}"
    );
    assert!(
        root.join("cut-off/box/state")
            .join(format!("lost-{cut}"))
            .is_file(),
        "kept aside"
    );
    assert_eq!(booted_id(&mut b), id, "the same node");
    let (n, member) = map(&mut b);
    assert!(n >= count - 1 && member == "yes", "{n} {member}");
    assert!(b.stop(STEP));

    // A file cut short: the newest snapshot's first part, to nothing. The older generation and
    // the runs and logs after it carry the state.
    let (said, mut b) = case("truncated", &|d| {
        let part = newest(d, "state", "snap-", true);
        std::fs::write(&part, b"").expect("truncating");
    });
    assert!(
        said.iter().any(|l| l.starts_with("disk-recovered ")),
        "{said:?}"
    );
    assert_eq!(booted_id(&mut b), id, "the same node");
    assert_eq!(map(&mut b), (count, "yes".to_owned()), "nothing lost");
    assert!(b.stop(STEP));

    // A byte flipped in the run the snapshot already holds: the rule does not need it, so the
    // node starts from the snapshot and says nothing (the run goes at the next snapshot).
    let (said, mut b) = case("flipped-behind", &|d| {
        flip(&newest(d, "state", "run-", false));
    });
    assert!(said.is_empty(), "{said:?}");
    assert_eq!(map(&mut b), (count, "yes".to_owned()), "nothing lost");
    assert!(b.stop(STEP));

    // A byte flipped in the snapshot: the run and the logs carry the state.
    let (said, mut b) = case("flipped", &|d| {
        flip(&newest(d, "state", "snap-", true));
    });
    assert!(said.iter().any(|l| l.contains(":hash")), "{said:?}");
    assert_eq!(map(&mut b), (count, "yes".to_owned()), "nothing lost");
    assert_eq!(booted_id(&mut b), id, "the same node");
    assert!(b.stop(STEP));

    // A half copy: the state's files after the first half, by name, did not arrive.
    let (said, mut b) = case("half-copy", &|d| {
        let names = listing(d, "state");
        for (n, _) in names.iter().skip(names.len() / 2) {
            std::fs::remove_file(d.join("state").join(n)).expect("dropping");
        }
    });
    if said.iter().any(|l| l.starts_with("disk-refused ")) {
        assert!(
            !b.seen.iter().any(|l| l.starts_with("booted ")),
            "no new node"
        );
    } else {
        assert_eq!(booted_id(&mut b), id, "the same node");
    }
    assert!(b.stop(STEP));

    // Nothing holds: every snapshot, every run and the first write's log gone (the logs a run
    // merged stay a while after it: decision 0053, "Found after publishing"). The node does not
    // start as a new node; it says why.
    let (said, mut b) = case("nothing-holds", &|d| {
        for (n, _) in listing(d, "state") {
            if n.starts_with("snap-") || n.starts_with("run-") || n == "log-0000000000000001" {
                std::fs::remove_file(d.join("state").join(n)).expect("dropping");
            }
        }
    });
    assert!(
        said.iter().any(|l| l.starts_with("disk-refused ")),
        "{said:?}"
    );
    assert!(
        !b.seen.iter().any(|l| l.starts_with("booted ")),
        "it did not start as another node"
    );
    b.expect(STEP, "the node's error", |l| l.starts_with("error "));
    assert!(b.stop(STEP));
}
