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
