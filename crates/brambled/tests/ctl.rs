//! `ctl`: a box run as a daemon (no stdin) is spoken to with `brambled ctl <dir>`, which finds
//! the box's port and token in the file beside its directory; a client without the token is
//! refused; `host quit` through `ctl` stops the box, and its ctl file goes with it.

mod common;

use std::ffi::OsString;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpStream;

use common::{BOOT, Host, STEP, field, fresh};

#[test]
fn the_owner_speaks_to_a_daemon_through_ctl() {
    let root = fresh("ctl");
    let dir = root.join("box");
    let mut daemon = Host::start(1, &dir, 0, &[], &["--daemon"]);
    let ready = daemon.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let id = common::booted_id(&mut daemon);

    // The ctl file is beside the box's directory, not in it: the run's, not the node's.
    let file = root.join("box.ctl");
    let text = std::fs::read_to_string(&file).expect("the ctl file");
    let mut parts = text.lines();
    assert_eq!(parts.next(), Some("brambled-ctl 1"), "{text}");
    let address = parts.next().expect("its address").to_owned();
    assert_eq!(Some(address.as_str()), field(&ready, "ctl"), "{ready}");
    assert!(!dir.join("box.ctl").exists());

    // The owner's commands, and the node's events, through `brambled ctl`.
    let mut ctl = Host::spawn("ctl", &[OsString::from("ctl"), dir.clone().into()]);
    ctl.expect(STEP, "accepted", |l| l == "host ctl ok");
    ctl.send("claim");
    let claimed = ctl.expect(STEP, "claimed", |l| l.starts_with("reply command=claim"));
    ctl.send("map");
    let map = ctl.expect(STEP, "the map", |l| l.starts_with("reply command=map"));
    assert_eq!(field(&map, "member"), Some("yes"), "{map}");
    eprintln!("through ctl, node {id}: {claimed}\n{map}");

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

/// A box enters a mesh rooted at the owner's key through `ctl` (decisions 0052 and 0059): the
/// owner's tool, holding the key, makes an admission for the box's node id, and the owner types
/// `enter` with it. The owner key reaches the box with the seed; nothing in its config names it.
#[test]
fn a_daemon_enters_a_rooted_mesh_through_ctl() {
    use bramble_membership::{GrantSet, NodeId, OwnerSecret};
    let root = fresh("ctl-enter");
    let dir = root.join("box");
    let mut daemon = Host::start(1, &dir, 0, &[], &["--daemon"]);
    daemon.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let id = common::booted_id(&mut daemon);

    // A made-up owner key: the owner's tool's, never the box's.
    let owner = OwnerSecret::from_bytes(&[0x0e; 32]);
    let bytes: Vec<u8> = (0..32)
        .map(|k| u8::from_str_radix(&id[2 * k..2 * k + 2], 16).expect("hex"))
        .collect();
    let node = NodeId::from_bytes(bytes.try_into().expect("32 bytes")).expect("a node id");
    let admission = GrantSet::admission(&owner, [0x6e; 32], node).expect("an admission");

    let mut ctl = Host::spawn("ctl", &[OsString::from("ctl"), dir.clone().into()]);
    ctl.expect(STEP, "accepted", |l| l == "host ctl ok");
    ctl.send(&format!(
        "enter BRAMBLE-ADMISSION:{}",
        base32(&admission.to_bytes())
    ));
    let entered = ctl.expect(STEP, "entered", |l| l.starts_with("reply command=enter"));
    assert_eq!(
        field(&entered, "mesh"),
        Some(admission.mesh().to_string().as_str()),
        "{entered}"
    );
    ctl.send("map");
    let map = ctl.expect(STEP, "the map", |l| l.starts_with("reply command=map"));
    assert_eq!(field(&map, "member"), Some("yes"), "{map}");

    ctl.send("host quit");
    assert_eq!(daemon.exited(STEP), Some(0));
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
    let mesh = bramble_owner::mesh(&secret).to_string();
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

/// Writes a key file readable by its owner only, as the person is asked to keep it.
fn write_key(path: &std::path::Path, text: &str) {
    std::fs::write(path, text).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
}

/// Every file under `dir`.
fn list(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            list(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// RFC 4648 base32, upper case, no padding: the node's text for an admission.
fn base32(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = String::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for &b in bytes {
        acc = (acc << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(ALPHABET[((acc >> bits) & 31) as usize]));
        }
        acc &= (1 << bits) - 1;
    }
    if bits > 0 {
        out.push(char::from(ALPHABET[((acc << (5 - bits)) & 31) as usize]));
    }
    out
}
