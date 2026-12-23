//! `ctl`: a box run as a daemon (no stdin) is spoken to with `brambled ctl <dir>`, which finds
//! the box's port and token in the file beside its directory; the owner's admission typed
//! through it enters the box; a client without the token is refused; `host quit` through `ctl`
//! stops the box, and its ctl file goes with it.

mod common;

use std::ffi::OsString;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpStream;

use common::{BOOT, Host, STEP, field, fresh, list, write_key};

/// A mesh id as the node writes it.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn the_owner_speaks_to_a_daemon_through_ctl() {
    let root = fresh("ctl");
    let dir = root.join("box");
    let mut daemon = Host::start(1, &dir, 0, &[], &["--daemon"]);
    let ready = daemon.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let id = common::booted_id(&mut daemon);
    // A new box says what its owner types to enter it.
    let new = daemon.expect(STEP, "the new box's words", |l| {
        l.starts_with("host new-box")
    });
    assert!(
        new.contains("brambled key new") && new.contains("enter <key file>"),
        "{new}"
    );

    // The ctl file is beside the box's directory, not in it: the run's, not the node's.
    let file = root.join("box.ctl");
    let text = std::fs::read_to_string(&file).expect("the ctl file");
    let mut parts = text.lines();
    assert_eq!(parts.next(), Some("brambled-ctl 1"), "{text}");
    let address = parts.next().expect("its address").to_owned();
    assert_eq!(Some(address.as_str()), field(&ready, "ctl"), "{ready}");
    assert!(!dir.join("box.ctl").exists());

    // The owner's commands, and the node's events, through `brambled ctl`: an admission made by
    // the owner's tool off the box (the core's, decision 0081), typed by hand. The owner key
    // reaches the box with the seed; nothing in its config names it.
    let owner = bramble_owner::OwnerSecret::from_bytes(&common::OWNER);
    let mut node = [0u8; 32];
    for (k, b) in node.iter_mut().enumerate() {
        *b = u8::from_str_radix(&id[2 * k..2 * k + 2], 16).expect("hex");
    }
    let admission = bramble_owner::admission_text(&owner, node).expect("an admission");
    let mut ctl = Host::spawn("ctl", &[OsString::from("ctl"), dir.clone().into()]);
    ctl.expect(STEP, "accepted", |l| l == "host ctl ok");
    ctl.send(&format!("enter {admission}"));
    let entered = ctl.expect(STEP, "entered", |l| l.starts_with("reply command=enter"));
    assert_eq!(
        field(&entered, "mesh"),
        Some(hex(bramble_owner::mesh(&owner).as_bytes()).as_str()),
        "{entered}"
    );
    ctl.send("map");
    let map = ctl.expect(STEP, "the map", |l| l.starts_with("reply command=map"));
    assert_eq!(field(&map, "member"), Some("yes"), "{map}");
    eprintln!("through ctl, node {id}: {entered}\n{map}");

    // A second client: with a wrong token it is refused and hears nothing.
    let mut stranger = TcpStream::connect(&address).expect("connecting");
    writeln!(stranger, "{}", "0".repeat(32)).expect("sending");
    let mut answer = String::new();
    BufReader::new(stranger.try_clone().expect("clone"))
        .read_line(&mut answer)
        .expect("an answer");
    assert_eq!(answer.trim_end(), "host ctl refused");

    // `host quit` through ctl stops the box; the client ends with it; the ctl file is gone.
    ctl.send("host quit");
    assert_eq!(
        daemon.exited(STEP),
        Some(0),
        "the daemon stops when told through ctl"
    );
    assert!(ctl.exited(STEP).is_some(), "the client ends with the box");
    assert!(!file.exists(), "the ctl file goes with the run");
}

/// Two boxes on one LAN, each given the same key file with `brambled ctl <dir> enter <file>`
/// (decision 0064): the tool asks each its id, makes its admission off the box, and types it.
/// Both enter the key's mesh and find each other by what they say on the LAN, with no address
/// given and no invite. A damaged key file is refused, saying why. Nothing either box or the
/// tool wrote (stdout, stderr), and no file in the boxes' directories or beside them, holds
/// eight characters of the key's text, or its bytes.
#[test]
fn two_boxes_enter_one_mesh_from_one_key_file() {
    let root = fresh("ctl-key");
    let port = common::free_port().to_string();
    // A made-up key, not a pattern a file would hold by chance.
    let bytes: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(37).wrapping_add(11));
    let secret = bramble_owner::OwnerSecret::from_bytes(&bytes);
    let text = bramble_owner::encode(&secret);
    let mesh = hex(bramble_owner::mesh(&secret).as_bytes());
    let key = root.join("owner.key");
    write_key(&key, &format!("{text}\n"));

    let dirs = [root.join("one"), root.join("two")];
    let mut boxes: Vec<Host> = (0..2)
        .map(|i| Host::start(i as u8 + 1, &dirs[i], 0, &[], &["--hello", &port]))
        .collect();
    let mut ids = Vec::new();
    for b in &mut boxes {
        b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
        ids.push(common::booted_id(b));
    }

    let mut tools = Vec::new();
    for dir in &dirs {
        let mut tool = Host::spawn(
            "ctl enter",
            &[
                OsString::from("ctl"),
                dir.clone().into(),
                "enter".into(),
                key.clone().into(),
            ],
        );
        assert_eq!(tool.exited(STEP), Some(0), "{}", tool.tail());
        let entered = tool
            .seen
            .iter()
            .find(|l| l.starts_with("reply command=enter"))
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            field(&entered, "mesh"),
            Some(mesh.as_str()),
            "{}",
            tool.tail()
        );
        tools.push(tool);
    }
    // Each box counts the other up: one mesh, found on the LAN.
    for (i, b) in boxes.iter_mut().enumerate() {
        let other = ids[1 - i].clone();
        b.expect(STEP, "the other box up", |l| {
            common::health(l, &other, "up")
        });
    }

    // A damaged key: refused, saying why, without its contents.
    let damaged = root.join("damaged.key");
    let mut broken = text.clone().into_bytes();
    broken[40] = if broken[40] == b'A' { b'B' } else { b'A' };
    write_key(&damaged, &String::from_utf8(broken).unwrap());
    let mut refused = Host::spawn(
        "ctl enter damaged",
        &[
            OsString::from("ctl"),
            dirs[0].clone().into(),
            "enter".into(),
            damaged.clone().into(),
        ],
    );
    assert_eq!(refused.exited(STEP), Some(1), "{}", refused.tail());
    assert!(
        refused.seen.iter().any(|l| l.contains("not a Bramble key")),
        "{}",
        refused.tail()
    );
    tools.push(refused);

    // A key file others may read is refused on Unix, as ssh refuses such a private key.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let open = root.join("open.key");
        write_key(&open, &text);
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o644)).unwrap();
        let mut wide = Host::spawn(
            "ctl enter open",
            &[
                OsString::from("ctl"),
                dirs[0].clone().into(),
                "enter".into(),
                open.into(),
            ],
        );
        assert_eq!(wide.exited(STEP), Some(1), "{}", wide.tail());
        assert!(
            wide.seen.iter().any(|l| l.contains("chmod 600")),
            "{}",
            wide.tail()
        );
        tools.push(wide);
    }

    for b in &mut boxes {
        assert!(b.stop(STEP), "{}", b.tail());
    }

    // What every process wrote, and every file the boxes left.
    let body = &text[bramble_owner::PREFIX.len()..];
    let runs: Vec<&str> = (0..=body.len() - 8).map(|i| &body[i..i + 8]).collect();
    for p in boxes.iter().chain(&tools) {
        for line in &p.seen {
            assert!(
                !runs.iter().any(|r| line.contains(r)),
                "{} wrote the key: {line}",
                p.name
            );
        }
    }
    let mut files = Vec::new();
    for dir in &dirs {
        list(dir, &mut files);
        files.push(dir.with_extension("ctl"));
    }
    for file in files.iter().filter(|f| f.exists()) {
        let held = std::fs::read(file).unwrap();
        assert!(
            !held.windows(32).any(|w| w == bytes),
            "{} holds the secret",
            file.display()
        );
        assert!(
            !runs
                .iter()
                .any(|r| held.windows(8).any(|w| w == r.as_bytes())),
            "{} holds the key's text",
            file.display()
        );
    }
    eprintln!(
        "two boxes entered mesh {} from one key file; {} files checked",
        bramble_owner::mesh_mark(bramble_owner::mesh(&secret)),
        files.len()
    );
}

/// `brambled admit <key file> <node id>` (decision 0086): the owner's line for a box `ctl` cannot
/// reach. Only `enter <admission>` goes to standard output, the node's short id and the mesh's
/// mark to standard error; typed into the node it names, the box enters the key's mesh; typed
/// into another node, the core refuses it (`not-a-member`) and that box stays in no mesh. A node
/// id that is none is refused in words, and so is a damaged key file; the key is in no line.
#[test]
fn the_admit_line_enters_its_node_and_no_other() {
    let root = fresh("admit");
    let mut a = Host::start(1, &root.join("a"), 0, &[], &[]);
    let mut b = Host::start(2, &root.join("b"), 0, &[], &[]);
    a.expect(BOOT, "a ready", |l| l.starts_with("host ready"));
    b.expect(BOOT, "b ready", |l| l.starts_with("host ready"));
    let id_a = common::booted_id(&mut a);
    common::booted_id(&mut b);

    let secret = bramble_owner::OwnerSecret::from_bytes(&common::OWNER);
    let text = bramble_owner::encode(&secret);
    let key = root.join("owner.key");
    write_key(&key, &format!("{text}\n"));
    let mut admit = Host::spawn(
        "admit",
        &[
            OsString::from("admit"),
            key.clone().into(),
            id_a.clone().into(),
        ],
    );
    assert_eq!(admit.exited(STEP), Some(0), "{}", admit.tail());
    let out: Vec<&String> = admit
        .seen
        .iter()
        .filter(|l| !l.starts_with("stderr "))
        .collect();
    assert_eq!(
        out.len(),
        1,
        "one line on standard output: {:?}",
        admit.seen
    );
    let line = out[0].clone();
    assert!(line.starts_with("enter BRAMBLE-ADMISSION:"), "{line}");
    let mark = bramble_owner::mesh_mark(bramble_owner::mesh(&secret));
    assert!(
        admit
            .seen
            .iter()
            .any(|l| l.starts_with("stderr ") && l.contains(&id_a[..16]) && l.contains(&mark)),
        "the short id and the mark on standard error: {:?}",
        admit.seen
    );
    let words = &text[text.len().saturating_sub(40)..];
    assert!(
        !admit.seen.iter().any(|l| l.contains(words)),
        "the key in a line"
    );

    // Another node: the core refuses it, in its words, and the box is in no mesh.
    let from = b.mark();
    b.send(&line);
    let refused = b.expect_after(from, STEP, "refused", |l| {
        l.starts_with("reply command=enter")
    });
    assert!(field(&refused, "refused").is_some(), "{refused}");
    assert!(field(&refused, "mesh").is_none(), "{refused}");
    assert!(
        b.seen[from..]
            .iter()
            .any(|l| l.contains("enter") && l.contains("not-a-member")),
        "{}",
        b.tail()
    );
    b.send("map");
    let map = b.expect(STEP, "b's map", |l| l.starts_with("reply command=map"));
    assert_ne!(field(&map, "member"), Some("yes"), "{map}");

    // Its own node: entered, into the key's mesh.
    let from = a.mark();
    a.send(&line);
    let entered = a.expect_after(from, STEP, "entered", |l| {
        l.starts_with("reply command=enter")
    });
    assert_eq!(
        field(&entered, "mesh"),
        Some(common::owner_mesh().as_str()),
        "{entered}"
    );

    // A node id that is none, and a damaged key file: refused in words, nothing on stdout.
    for (what, key, node) in [
        ("short id", key.clone(), id_a[..16].to_owned()),
        ("damaged", root.join("damaged.key"), id_a.clone()),
    ] {
        if what == "damaged" {
            let mut broken = text.clone().into_bytes();
            broken[40] = if broken[40] == b'A' { b'B' } else { b'A' };
            write_key(&key, &String::from_utf8(broken).unwrap());
        }
        let mut no = Host::spawn(what, &[OsString::from("admit"), key.into(), node.into()]);
        assert_eq!(no.exited(STEP), Some(1), "{what}: {}", no.tail());
        assert!(
            no.seen.iter().all(|l| l.starts_with("stderr ")),
            "{what}: {:?}",
            no.seen
        );
    }
    a.stop(STEP);
    b.stop(STEP);
}

/// `brambled admit --meet <relay URL>` (decision 0089): the admission and, after it, the meeting's
/// line, the two alone on standard output, the second the key's signaller root and the relay; the
/// key in neither. A relay that is no https URL is refused in words before the key is read, with
/// nothing on standard output.
#[test]
fn admit_with_meet_prints_the_meeting_line_after_the_admission() {
    let root = fresh("admit-meet");
    let secret = bramble_owner::OwnerSecret::from_bytes(&common::OWNER);
    let text = bramble_owner::encode(&secret);
    let key = root.join("owner.key");
    write_key(&key, &format!("{text}\n"));
    let node = "cd".repeat(32);
    let relay = "https://relay.example:8443/";
    let mut admit = Host::spawn(
        "admit-meet",
        &[
            OsString::from("admit"),
            "--meet".into(),
            relay.into(),
            key.clone().into(),
            node.clone().into(),
        ],
    );
    assert_eq!(admit.exited(STEP), Some(0), "{}", admit.tail());
    let out: Vec<&String> = (admit.seen.iter())
        .filter(|l| !l.starts_with("stderr "))
        .collect();
    assert_eq!(
        out.len(),
        2,
        "two lines on standard output: {:?}",
        admit.seen
    );
    assert!(out[0].starts_with("enter BRAMBLE-ADMISSION:"), "{}", out[0]);
    let (got, at) = bramble_owner::decode_meet_line(out[1]).expect("a meeting line");
    assert_eq!(got, bramble_owner::signaller_root(&secret));
    assert_eq!(at, relay);
    let words = &text[text.len().saturating_sub(40)..];
    assert!(
        !admit.seen.iter().any(|l| l.contains(words)),
        "the key in a line"
    );

    let mut bad = Host::spawn(
        "admit-meet-bad",
        &[
            OsString::from("admit"),
            "--meet".into(),
            "http://relay.example".into(),
            key.into(),
            node.into(),
        ],
    );
    assert_ne!(bad.exited(STEP), Some(0), "{}", bad.tail());
    assert!(
        bad.seen.iter().all(|l| l.starts_with("stderr ")),
        "nothing on standard output: {:?}",
        bad.seen
    );
    assert!(
        bad.seen
            .iter()
            .any(|l| l.contains("--meet http://relay.example") && l.contains("https")),
        "refused in words: {:?}",
        bad.seen
    );
}
