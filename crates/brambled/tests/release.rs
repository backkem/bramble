//! What a release of `brambled` relies on (decision 0066): `key new` writes a new owner key and
//! never prints it or overwrites one; `--version` says what the binary is; a components directory
//! with a manifest is checked against it, and a component changed after the manifest was written
//! refuses the box. (A release's own binary, built with the manifest's hash in it, is checked by
//! `release/first-five.sh` against its archive.)

mod common;

use std::ffi::OsString;
use std::path::Path;

use sha2::{Digest as _, Sha256};

use common::{BOOT, Host, STEP, field, fresh};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn key_new_writes_a_key_once_and_never_prints_it() {
    let root = fresh("release-key");
    let key = root.join("owner.key");
    let mut first = Host::spawn(
        "key new",
        &[OsString::from("key"), "new".into(), key.clone().into()],
    );
    assert_eq!(first.exited(STEP), Some(0), "{}", first.tail());
    let text = std::fs::read_to_string(&key).expect("the key file");
    let line = text.strip_suffix('\n').expect("one line");
    let secret = bramble_owner::decode(line).expect("an owner secret text");
    let mark = bramble_owner::mesh_mark(bramble_owner::mesh(&secret));
    assert_eq!(
        first.seen,
        [format!("key written file={} mesh={mark}", key.display())],
        "it says the file and the mesh's mark, nothing else"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&key)
            .expect("its metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "readable by its owner only");
    }

    // Never overwritten: a second `key new` to the same file is refused, and the key stays.
    let mut second = Host::spawn(
        "key new again",
        &[OsString::from("key"), "new".into(), key.clone().into()],
    );
    assert_eq!(second.exited(STEP), Some(1));
    assert!(
        second.tail().contains("already exists"),
        "{}",
        second.tail()
    );
    assert_eq!(std::fs::read_to_string(&key).expect("the key file"), text);
    for line in first.seen.iter().chain(&second.seen) {
        assert!(!line.contains("BRAMBLE-OWNER-SECRET"), "{line}");
        // Eight characters of the key's base32, after its prefix.
        assert!(
            !line.contains(&text[21..29]),
            "a piece of the key was printed: {line}"
        );
    }

    // Two keys are two meshes.
    let other = root.join("other.key");
    let mut third = Host::spawn(
        "key new other",
        &[OsString::from("key"), "new".into(), other.clone().into()],
    );
    assert_eq!(third.exited(STEP), Some(0), "{}", third.tail());
    assert_ne!(
        std::fs::read(&other).expect("the other key"),
        text.as_bytes()
    );

    // A folder that does not exist yet is made, and said; on Unix readable by its owner only.
    let folder = root.join("bramble").join("keys");
    let nested = folder.join("owner.key");
    let mut fourth = Host::spawn(
        "key new in a new folder",
        &[OsString::from("key"), "new".into(), nested.clone().into()],
    );
    assert_eq!(fourth.exited(STEP), Some(0), "{}", fourth.tail());
    assert_eq!(
        fourth.seen.first().map(String::as_str),
        Some(format!("folder made {}", folder.display()).as_str()),
        "{}",
        fourth.tail()
    );
    let line = std::fs::read_to_string(&nested).expect("the key in the new folder");
    assert!(bramble_owner::decode(line.trim_end()).is_ok());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&folder)
            .expect("its metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700, "the folder readable by its owner only");
    }
}

#[test]
fn version_says_what_the_binary_is() {
    let mut version = Host::spawn("version", &[OsString::from("--version")]);
    assert_eq!(version.exited(STEP), Some(0), "{}", version.tail());
    let line = version.seen.first().expect("a line").clone();
    assert!(line.starts_with("brambled "), "{line}");
    assert!(field(&line, "commit").is_some(), "{line}");
    assert!(field(&line, "components").is_some(), "{line}");
}

/// The first five minutes' last line on Windows, `"host quit" | brambled ctl <dir>`: Windows
/// PowerShell may put a byte order mark before what it pipes, which the box reads past, and the
/// client ends without an error when the box it stopped goes, however its end of the connection
/// closes.
#[test]
fn host_quit_piped_with_a_byte_order_mark_stops_the_box() {
    let root = fresh("release-quit");
    let dir = root.join("box");
    let mut daemon = Host::start(1, &dir, 0, &[], &["--daemon"]);
    daemon.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let mut ctl = Host::spawn("ctl", &[OsString::from("ctl"), dir.into()]);
    ctl.expect(STEP, "accepted", |l| l == "host ctl ok");
    ctl.send("\u{feff}host quit");
    ctl.close_stdin();
    assert_eq!(daemon.exited(STEP), Some(0), "{}", daemon.tail());
    assert_eq!(ctl.exited(STEP), Some(0), "{}", ctl.tail());
}

/// Copies the components a release carries (`release/components.txt`) into `to`, with their
/// manifest; returns the manifest's SHA-256.
fn release_components(to: &Path) -> String {
    std::fs::create_dir_all(to).expect("the components directory");
    let from = common::components();
    let mut manifest = String::new();
    for file in include_str!("../release/components.txt")
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let bytes = std::fs::read(from.join(file)).expect("a built component");
        std::fs::write(to.join(file), &bytes).expect("copying it");
        manifest.push_str(&format!("{}  {file}\n", hex(&Sha256::digest(&bytes))));
    }
    std::fs::write(to.join("SHA256SUMS"), &manifest).expect("the manifest");
    hex(&Sha256::digest(manifest.as_bytes()))
}

#[test]
fn components_are_checked_against_their_manifest() {
    let root = fresh("release-manifest");
    let components = root.join("components");
    let manifest = release_components(&components);
    let dir = components.to_string_lossy().into_owned();

    // Checked, and said: `host ready ... manifest=<its SHA-256>`.
    let mut good = Host::start(1, &root.join("box"), 0, &[], &["--components", &dir]);
    let ready = good.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    assert_eq!(
        field(&ready, "manifest"),
        Some(manifest.as_str()),
        "{ready}"
    );
    assert!(good.stop(STEP), "{}", good.tail());

    // One byte of the router changed after the manifest was written: the box refuses to start,
    // naming the file.
    let router = components.join("router.wasm");
    let mut bytes = std::fs::read(&router).expect("the router");
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    std::fs::write(&router, &bytes).expect("changing it");
    let mut changed = Host::start(1, &root.join("box"), 0, &[], &["--components", &dir]);
    assert_eq!(changed.exited(BOOT), Some(1), "{}", changed.tail());
    let tail = changed.tail();
    assert!(
        tail.contains("router.wasm") && tail.contains("SHA256SUMS"),
        "{tail}"
    );
    assert!(
        !changed.seen.iter().any(|l| l.starts_with("host ready")),
        "{tail}"
    );
}
