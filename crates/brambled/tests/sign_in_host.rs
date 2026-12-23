//! A box's sign-in device names its host (decision 0091): `--sign-in` without `--sign-in-host` is
//! refused in words, as `--sign-in-host` without `--sign-in` is, before the box's components are
//! read. No host is assumed. (The device itself, with a real image, is checked beside the sign-in
//! helper that has one.)

mod common;

use common::{BOOT, Host, fresh};

/// A start with `extra` is refused, with `words` in its line.
fn refused(name: &str, extra: &[&str], words: &str) {
    let dir = fresh(name).join("box");
    let mut b = Host::start(1, &dir, 0, &[], extra);
    assert_eq!(b.exited(BOOT), Some(1), "{}", b.tail());
    assert!(
        b.seen
            .iter()
            .any(|l| l.starts_with("stderr brambled: ") && l.contains(words)),
        "{name}: {}",
        b.tail()
    );
}

#[test]
fn a_sign_in_device_without_its_host_is_refused() {
    let image = format!("sha256:{}", "ab".repeat(32));
    refused(
        "sign-in-no-host",
        &["--way-out", "any", "--sign-in", &image],
        "--sign-in needs --sign-in-host <host>:<port>",
    );
    refused(
        "sign-in-host-alone",
        &["--sign-in-host", "api.example:443"],
        "--sign-in-host is for a box with a sign-in device",
    );
}
