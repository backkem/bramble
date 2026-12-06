//! A copy taken while the box runs (decision 0053, "Moving a box"): the directory is copied
//! file by file while the node keeps writing, as a plain copy tool would, and the copy is
//! started elsewhere with the original stopped. It is the same node, a member, and its state is
//! one the box had at some point: by the rule, the writes up to the first one the copy lacks,
//! never older than the newest snapshot when the copy listed the directory, as long as the box
//! commits fewer than 1,024 writes while it is copied (`bramble-disk`'s linger). That point can
//! lie before the copy began (logs merged into a run after the copy listed the directory are in
//! neither), and nothing says what it lacks: only a stopped box's copy is promised whole
//! (decision 0053).

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use common::{BOOT, Host, STEP, booted_id, field, fresh};

/// Copies `from` into `to` one file at a time, `between` running after each file: a copy that
/// a running box keeps writing under. A file gone by the time it is copied is skipped.
///
/// A copy tool takes the names in the order the directory lists them, which is the file
/// system's own: on ext4 a hash of the name with a seed of that file system's, so each machine
/// has its own. This copy takes, on every machine, the worst order known: every snapshot's
/// manifest (`snap-<seq>`) after everything else, so that the snapshot a copy needs is read
/// last, as a GitHub runner's ext4 listed the one that mattered (decision 0053, "Found after
/// publishing").
fn copy_while(from: &Path, to: &Path, between: &mut dyn FnMut()) -> usize {
    let mut copied = 0;
    for disk in ["state", "objects"] {
        let (src, dst) = (from.join(disk), to.join(disk));
        std::fs::create_dir_all(&dst).expect("making the copy");
        let Ok(entries) = std::fs::read_dir(&src) else {
            continue;
        };
        let mut names: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|e| e.file_name())
            .collect();
        names.sort_by_key(|n| {
            let n = n.to_string_lossy();
            (n.starts_with("snap-") && !n.contains('.'), n.into_owned())
        });
        for name in names {
            if std::fs::copy(src.join(&name), dst.join(&name)).is_ok() {
                copied += 1;
            }
            between();
        }
    }
    copied
}

fn count(on: &mut Host) -> (u64, String) {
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

#[test]
fn a_copy_taken_while_the_box_writes_recovers_a_state_it_had() {
    let root = fresh("running-copy");
    let (dir, copy) = (root.join("box"), root.join("elsewhere").join("box"));
    let mut b = Host::start(1, &dir, 0, &[], &[]);
    b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let id = booted_id(&mut b);
    b.send("claim");
    b.expect(STEP, "claimed", |l| l.starts_with("reply command=claim"));
    for i in 0..100 {
        b.send(&format!("put early/{i:03} value-{i}"));
    }
    while count(&mut b).0 < 100 {}

    // The copy, file by file, while more writes go on: five between every two files, each five
    // in the map before the next file is copied, so that a slow machine and a fast one copy
    // under the same writes.
    let mut next = 0;
    let copied = copy_while(&dir, &copy, &mut || {
        let before = count(&mut b).0;
        for _ in 0..5 {
            b.send(&format!("put during/{next:03} value-{next}"));
            next += 1;
        }
        let deadline = Instant::now() + STEP;
        while count(&mut b).0 < before + 5 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let deadline = Instant::now() + STEP;
    let (written, _) = loop {
        let c = count(&mut b);
        if c.0 >= 100 + next || Instant::now() > deadline {
            break c;
        }
    };
    assert!(b.stop(STEP), "the original stops");

    let mut c = Host::start(1, &copy, 0, &[], &[]);
    c.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let said: Vec<String> = c
        .seen
        .iter()
        .filter(|l| l.starts_with("disk-"))
        .cloned()
        .collect();
    assert!(
        !said.iter().any(|l| l.starts_with("disk-refused")),
        "{said:?}"
    );
    assert_eq!(booted_id(&mut c), id, "the same node");
    let (has, member) = count(&mut c);
    eprintln!(
        "copied {copied} files while {next} writes went on; the box ended with {written} \
         entries, the copy starts with {has}; it said {said:?}"
    );
    assert_eq!(member, "yes");
    assert!(has <= written, "{has} of {written}");
    assert!(c.stop(STEP));
}
