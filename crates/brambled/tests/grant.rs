//! `--grant` (decision 0077, a shortcut): a start with a grant that does not decode is refused
//! naming its field, a second grant is refused, a grant whose prefix covers an app an `--allow`
//! rule names is refused naming the rule; a box started with a grant says, in its first lines,
//! that the grant is a shortcut. The refusals start nothing: they end before the box's
//! components are read. And the owner's one command, `ctl made` (section 5): what was made
//! listed and removed by the owner's signed requests, the owner's own app and the agent's own
//! place left, the key in nothing printed or written.

mod common;
mod owner;

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::time::Duration;

use common::{BOOT, Host, STEP, field, fresh, list, write_key};
use owner::{holds, needles};

const FIELDS: &str = "app=agent prefix=agent-made- count=3 replicas=2 image=script:1";

/// A start with `extra` is refused, with `words` in its `--grant` line.
fn refused(name: &str, extra: &[&str], words: &str) {
    let dir = fresh(name).join("box");
    let mut b = Host::start(1, &dir, 0, &[], extra);
    assert_eq!(b.exited(BOOT), Some(1), "{}", b.tail());
    assert!(
        b.seen
            .iter()
            .any(|l| l.starts_with("stderr brambled: --grant") && l.contains(words)),
        "{name}: {}",
        b.tail()
    );
}

#[test]
fn a_grant_that_does_not_decode_is_refused_naming_its_field() {
    for (i, (fields, words)) in [
        (
            "app=Agent prefix=Agent-made- count=3 replicas=2 image=x",
            "app: ",
        ),
        (
            "app=agent prefix=agent- count=3 replicas=2 image=x",
            "prefix: ",
        ),
        (
            "app=agent prefix=agent-made- count=1001 replicas=2 image=x",
            "count: ",
        ),
        (
            "app=agent prefix=agent-made- count=3 replicas=0 image=x",
            "replicas: ",
        ),
        (
            "app=agent prefix=agent-made- count=3 replicas=2 image=sha256:12",
            "image: ",
        ),
        (
            "app=agent prefix=agent-made- count=3 replicas=2 image=x more=1",
            "grant: ",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        refused(&format!("grant-field-{i}"), &["--grant", fields], words);
    }
}

#[test]
fn a_second_grant_is_refused() {
    refused(
        "grant-second",
        &["--grant", FIELDS, "--grant", FIELDS],
        "a second was given",
    );
}

#[test]
fn a_grant_that_covers_a_rules_app_is_refused_naming_the_rule() {
    refused(
        "grant-covers",
        &[
            "--allow",
            "from=app:agent-made-x to=https://provider.example/v1/messages methods=POST",
            "--grant",
            FIELDS,
        ],
        "covers the app agent-made-x that a rule names",
    );
}

/// Starts a box: run when no other `brambled` boxes run on this machine.
#[test]
fn a_box_with_a_grant_says_it_is_a_shortcut() {
    let dir = fresh("grant-shortcut").join("box");
    let mut b = Host::start(1, &dir, 0, &[], &["--grant", FIELDS]);
    let line = b.expect(BOOT, "the grant's line", |l| {
        l.starts_with("host app-grant")
    });
    assert_eq!(
        line,
        format!("host app-grant {FIELDS} (a shortcut: decision 0077)")
    );
    assert!(b.stop(STEP), "{}", b.tail());
}

/// `brambled ctl <dir> <words>`, run to its end.
fn tool(dir: &Path, words: &[&OsStr]) -> Host {
    let mut args: Vec<OsString> = vec!["ctl".into(), dir.into()];
    args.extend(words.iter().map(OsString::from));
    let shown: Vec<String> = words
        .iter()
        .map(|w| w.to_string_lossy().into_owned())
        .collect();
    eprintln!("ctl {}", shown.join(" "));
    let mut t = Host::spawn("ctl", &args);
    if t.exited(STEP).is_none() {
        // What it printed is kept as it exits: stopped, it says where it waited.
        t.kill();
        let _ = t.exited(Duration::from_secs(2));
        panic!(
            "ctl {} did not end in {STEP:?}:\n{}",
            shown.join(" "),
            t.tail()
        );
    }
    t
}

/// The tool's line for `name`.
fn said<'a>(t: &'a Host, name: &str) -> &'a str {
    let head = format!("made name={name} ");
    t.seen
        .iter()
        .find(|l| l.starts_with(&head))
        .map_or("", String::as_str)
}

/// A Deployment of one replica named `name`, carrying the mark `bramble/made-by: agent` if
/// `marked`. The owner writes the mark here only to stand for the agent, whose runner is not on
/// these boxes; the node keeps it as it keeps every annotation of the owner's.
fn deployment(name: &str, marked: bool) -> String {
    let mark = if marked {
        r#", "annotations": {"bramble/made-by": "agent"}"#
    } else {
        ""
    };
    format!(
        r#"{{"apiVersion": "apps/v1", "kind": "Deployment",
 "metadata": {{"name": "{name}", "labels": {{"app": "{name}"}}{mark}}},
 "spec": {{"replicas": 1, "selector": {{"matchLabels": {{"app": "{name}"}}}},
  "template": {{"metadata": {{"labels": {{"app": "{name}"}}}},
   "spec": {{"containers": [{{"name": "web", "image": "script:1",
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

/// The owner's one command (section 5): two boxes of one key, given the grant, and what an agent
/// would have made, put by the owner (`ctl put`): a marked app with a place and a bucket, the
/// record of one it removed, an app of the owner's under the prefix, and the agent's own place.
/// `ctl made agent` lists the three names under the prefix, with their state and bytes, and never
/// the agent's own; `--remove` deletes the marked Deployment and every key of the two that are not
/// the owner's, skips the owner's and says so, and leaves the agent's place. A prefix that covers
/// the app is refused in words; on Unix, a key file others can read, naming `chmod 600`. No eight
/// characters of the key are in a line printed or a file the boxes wrote. Starts boxes: run when no
/// other `brambled` boxes run on this machine.
#[test]
fn the_owner_lists_and_removes_what_was_made() {
    let root = fresh("grant-made");
    let secret: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(53).wrapping_add(29));
    let words = bramble_owner::encode(&bramble_owner::OwnerSecret::from_bytes(&secret));
    let key = root.join("owner.key");
    write_key(&key, &format!("{words}\n"));
    let needles = needles(&words[bramble_owner::PREFIX.len()..], &secret);
    let mut tools = Vec::new();

    let port = common::free_port().to_string();
    let dirs = [root.join("one"), root.join("two")];
    let box_args = ["--hello", port.as_str(), "--grant", FIELDS];
    let mut boxes: Vec<Host> = (0..2)
        .map(|i| Host::start(i as u8 + 1, &dirs[i], 0, &[], &box_args))
        .collect();
    let mut ids = Vec::new();
    for b in &mut boxes {
        b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
        ids.push(common::booted_id(b));
    }
    // A box refuses a signature dated in the second it started or before (`bramble-access`).
    std::thread::sleep(Duration::from_secs(2));
    for dir in &dirs {
        let mut enter = tool(dir, &["enter".as_ref(), key.as_os_str()]);
        assert_eq!(enter.exited(STEP), Some(0), "{}", enter.tail());
        tools.push(enter);
    }
    let other = ids[1].clone();
    boxes[0].expect(STEP, "the other box up", |l| {
        common::health(l, &other, "up")
    });
    let dir = dirs[0].clone();
    // The box says its grant.
    let mark = boxes[0].mark();
    boxes[0].send("host grant");
    let line = boxes[0].expect_after(mark, STEP, "the grant", |l| l.starts_with("host app-grant"));
    assert!(line.contains(" prefix=agent-made- "), "{line}");

    // What an agent would have made, put by the owner.
    let file = root.join("file");
    for (at, body) in [
        (
            "apps/agent-made-book-0123456789ab/server.js",
            "a guest book\n",
        ),
        (
            "apps/agent-made-book-0123456789ab/.place",
            "bramble-place 1\n",
        ),
        ("agent-made-book/notes/1", "a note\n"),
        ("apps/agent-made-gone-00000000000a/server.js", "gone\n"),
        (
            "apps/agent-made-own-00000000000b/server.js",
            "the owner's\n",
        ),
        ("apps/agent-00000000000c/server.js", "the agent\n"),
    ] {
        std::fs::write(&file, body).unwrap();
        let mut t = tool(
            &dir,
            &[
                "put".as_ref(),
                key.as_os_str(),
                file.as_os_str(),
                at.as_ref(),
            ],
        );
        assert_eq!(t.exited(STEP), Some(0), "{at}: {}", t.tail());
        tools.push(t);
    }
    for (name, marked) in [("agent-made-book", true), ("agent-made-own", false)] {
        let mark = boxes[0].mark();
        boxes[0].send(&format!(
            "app-apply {}",
            text(deployment(name, marked).as_bytes())
        ));
        let applied = boxes[0].expect_after(mark, STEP, "the apply", |l| {
            l.starts_with("reply command=app-apply")
        });
        assert!(!applied.contains("refused="), "{applied}");
    }

    // The listing: three names, never the agent's own.
    let listed = tool(&dir, &["made".as_ref(), "agent".as_ref(), key.as_os_str()]);
    let book = said(&listed, "agent-made-book");
    assert!(
        book.contains(" desired=made replicas=1 places=1 place-bytes=29 objects=1 object-bytes=7"),
        "{}",
        listed.tail()
    );
    assert!(
        said(&listed, "agent-made-gone").contains(" desired=none "),
        "{}",
        listed.tail()
    );
    assert!(
        said(&listed, "agent-made-own").contains(" desired=owner "),
        "{}",
        listed.tail()
    );
    assert!(
        listed
            .seen
            .iter()
            .any(|l| l == "made agent prefix=agent-made- names=3"),
        "{}",
        listed.tail()
    );
    tools.push(listed);

    // The removal.
    let removed = tool(
        &dir,
        &[
            "made".as_ref(),
            "agent".as_ref(),
            key.as_os_str(),
            "--remove".as_ref(),
        ],
    );
    assert!(
        removed
            .seen
            .iter()
            .any(|l| l.starts_with("made name=agent-made-book removed=yes keys=3 bytes=36")),
        "{}",
        removed.tail()
    );
    assert!(
        removed
            .seen
            .iter()
            .any(|l| l.starts_with("made name=agent-made-gone removed=yes keys=1 ")),
        "{}",
        removed.tail()
    );
    assert!(
        removed
            .seen
            .iter()
            .any(|l| l.starts_with("made name=agent-made-own skipped=yes ")),
        "{}",
        removed.tail()
    );
    assert!(
        removed
            .seen
            .iter()
            .any(|l| l == "made agent removed 2 apps"),
        "{}",
        removed.tail()
    );
    tools.push(removed);

    // The map no longer holds the marked app; the owner's stays, and so does the agent's place.
    for (name, found) in [("agent-made-book", false), ("agent-made-own", true)] {
        let mark = boxes[0].mark();
        boxes[0].send(&format!("app-status {name}"));
        let status = boxes[0].expect_after(mark, STEP, "the status", |l| {
            l.starts_with("reply command=app-status")
        });
        assert_eq!(!status.contains(" found=no"), found, "{status}");
    }
    let again = tool(&dir, &["made".as_ref(), "agent".as_ref(), key.as_os_str()]);
    assert!(
        again
            .seen
            .iter()
            .any(|l| l == "made agent prefix=agent-made- names=1"),
        "{}",
        again.tail()
    );
    tools.push(again);
    let store = std::fs::read_to_string(dir.with_extension("ctl")).unwrap();
    let store = store.lines().nth(3).unwrap().to_owned();
    let mark = boxes[0].mark();
    boxes[0].send(&format!(
        "host visit head h1 {store} /apps/agent-00000000000c/server.js"
    ));
    let head = boxes[0].expect_after(mark, STEP, "the agent's place", |l| {
        l.starts_with("host v") && l.contains(" response id=h1 ")
    });
    assert_eq!(field(&head, "status"), Some("200"), "{head}");

    // Refused in words: a prefix that covers the app, and on Unix a key others can read.
    let covering = tool(
        &dir,
        &[
            "made".as_ref(),
            "agent".as_ref(),
            key.as_os_str(),
            "--prefix".as_ref(),
            "agent".as_ref(),
        ],
    );
    assert!(
        covering
            .seen
            .iter()
            .any(|l| l.contains("not covering agent itself")),
        "{}",
        covering.tail()
    );
    tools.push(covering);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let open = root.join("open.key");
        std::fs::copy(&key, &open).unwrap();
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o644)).unwrap();
        let mut t = tool(&dir, &["made".as_ref(), "agent".as_ref(), open.as_os_str()]);
        assert_eq!(t.exited(STEP), Some(1), "{}", t.tail());
        assert!(
            t.seen.iter().any(|l| l.contains("chmod 600")),
            "{}",
            t.tail()
        );
        std::fs::remove_file(&open).unwrap();
        tools.push(t);
    }
    for b in &mut boxes {
        assert!(b.stop(STEP), "{}", b.tail());
    }

    // The key in no line printed and no file the boxes wrote.
    for p in boxes.iter().chain(&tools) {
        for line in &p.seen {
            assert!(
                !holds(line.as_bytes(), &needles),
                "{} printed the key: {line}",
                p.name
            );
        }
    }
    let mut files = Vec::new();
    for d in &dirs {
        list(d, &mut files);
    }
    for file in &files {
        let held = std::fs::read(file).unwrap();
        assert!(!holds(&held, &needles), "{} holds the key", file.display());
    }
}
