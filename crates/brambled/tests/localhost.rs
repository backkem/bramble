//! The mesh's apps in a browser of a box's own machine (decision 0092, `--localhost`): two boxes
//! on this machine, each with a port of the loopback address; the noticeboard as the published
//! page applies it but for its replicas, one here. It opens by its name at the box that does not
//! run it, notes go both ways, what is not ours is refused in the router's and the access core's
//! words, and once the box that runs it is killed the other runs it itself, the notes there.
//! Then a box without the flag opens no port. And a box that left for good and is forgotten
//! (`bramble_native_host::forget`) joins a mesh again, over the same directory, as a new node.

mod common;

use std::io::{Read as _, Write as _};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::time::{Duration, Instant};

use common::{BOOT, Host, STEP, booted_id, enter, field, free_port, fresh, health};

/// `down` 15 s after a box was last heard, its stand-in 30 s later, the replica's start, and room.
const STAND_IN_BOUND: Duration = Duration::from_secs(75);

/// The app as the page applies it (`web/src/world.ts`): `board`, `noticeboard` to people.
const DEPLOYMENT: &str = r#"{"apiVersion": "apps/v1", "kind": "Deployment",
 "metadata": {"name": "board", "labels": {"app": "board"},
  "annotations": {"bramble/lan-name": "noticeboard"}},
 "spec": {"replicas": 1, "selector": {"matchLabels": {"app": "board"}},
  "template": {"metadata": {"labels": {"app": "board"}},
   "spec": {"containers": [{"name": "board", "image": "board:1",
    "env": [{"name": "app.bramble-app-noticeboard.bucket", "value": "board"}],
    "ports": [{"containerPort": 8080}]}]}}}}"#;

/// The node's text form of a value: printable bytes as they are, others as `%XX`.
fn text(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| match b {
            b'%' | b'"' | b'\\' | b'@' => format!("%{b:02X}"),
            b if b.is_ascii_graphic() => char::from(b).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect()
}

/// Box `n` of two, dialling the other.
fn start(n: u8, dir: &Path, ports: &[u16; 2], extra: &[&str]) -> Host {
    let i = usize::from(n) - 1;
    let dial = format!("203.0.113.{}:7000", 3 - n);
    let mut args = vec!["--dial", &dial];
    args.extend(extra);
    Host::start(n, dir, ports[i], &[ports[1 - i]], &args)
}

/// One request at the loopback's `port`, its fields after `Host` as given: status and body.
fn ask(port: u16, method: &str, path: &str, host: &str, more: &str, body: &str) -> (u16, String) {
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    ask_at(at, method, path, host, more, body)
}

/// The same at `at`, the port at either address of the loopback.
fn ask_at(
    at: SocketAddr,
    method: &str,
    path: &str,
    host: &str,
    more: &str,
    body: &str,
) -> (u16, String) {
    let mut s = TcpStream::connect_timeout(&at, STEP).expect("the port is open");
    s.set_read_timeout(Some(STEP)).expect("a timeout");
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Length: {}\r\n\
         {more}\r\n{body}",
        body.len()
    );
    s.write_all(head.as_bytes()).expect("asked");
    let mut got = Vec::new();
    // A reset after the answer is no matter; an answer that is not whole fails below.
    let _ = s.read_to_end(&mut got);
    let got = String::from_utf8_lossy(&got).into_owned();
    let status = got.split(' ').nth(1).and_then(|s| s.parse().ok());
    let body = got.split_once("\r\n\r\n").map_or("", |(_, b)| b);
    (status.unwrap_or(0), body.to_owned())
}

/// Whether this machine has `::1`.
fn has_six() -> bool {
    TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).is_ok()
}

/// Asks for the board at `port` until it holds every one of `notes`, or `within` has passed.
fn board_with(port: u16, host: &str, notes: &[&str], within: Duration) {
    let until = Instant::now() + within;
    loop {
        let (status, body) = ask(port, "GET", "/notes", host, "", "");
        if status == 200 && notes.iter().all(|n| body.contains(n)) {
            return;
        }
        assert!(Instant::now() < until, "{notes:?} not in {status}: {body}");
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[test]
fn the_mesh_s_apps_open_in_this_machine_s_browser() {
    let root = fresh("localhost");
    let ports = [free_port(), free_port()];
    let dirs = [root.join("box1"), root.join("box2")];
    let mut boxes: Vec<Host> = (0..2u8)
        .map(|k| {
            let i = usize::from(k);
            start(k + 1, &dirs[i], &ports, &["--localhost", "0"])
        })
        .collect();
    let ids: Vec<String> = boxes.iter_mut().map(booted_id).collect();
    enter(&mut boxes[0], &ids[0]);
    let [one, two] = &mut boxes[..] else {
        unreachable!("two boxes")
    };
    join(two, one);
    let mut web = [0u16; 2];
    for (k, b) in boxes.iter_mut().enumerate() {
        b.expect(STEP, "up", |l| health(l, &ids[1 - k], "up"));
        let open = b.expect(BOOT, "the port", |l| {
            l.contains(" uplink-forward-listening ") && l.contains("listen=127.0.0.1:")
        });
        let at: SocketAddr = field(&open, "listen")
            .and_then(|a| a.parse().ok())
            .expect("listen=");
        web[k] = at.port();
    }

    boxes[0].send(&format!("app-apply {}", text(DEPLOYMENT.as_bytes())));
    // Each box says the address, whichever runs the replica.
    for (k, b) in boxes.iter_mut().enumerate() {
        let said = b.expect(STEP * 2, "the app's address", |l| {
            l.starts_with("host app name=board ") && field(l, "ready") == Some("1")
        });
        let url = format!("http://noticeboard.localhost:{}/", web[k]);
        assert_eq!(field(&said, "url"), Some(url.as_str()));
    }
    let runs = boxes
        .iter()
        .position(|b| b.seen.iter().any(|l| l.starts_with("replica-ready ")))
        .expect("one runs it");
    let here = 1 - runs;
    let host = format!("noticeboard.localhost:{}", web[here]);
    let there = format!("noticeboard.localhost:{}", web[runs]);

    // The page, the replica on the other box; a note each way.
    let (status, page) = ask(web[here], "GET", "/", &host, "", "");
    assert_eq!(status, 200, "{page}");
    assert!(page.contains("</html>"), "{page}");
    let own = format!(
        "Content-Type: text/plain\r\nOrigin: http://{host}\r\nSec-Fetch-Site: same-origin\r\n\
         Sec-Fetch-Mode: cors\r\nSec-Fetch-Dest: empty\r\n"
    );
    let (status, said) = ask(web[here], "PUT", &note(1), &host, &own, "from here");
    assert_eq!(status, 201, "{said}");
    let plain = "Content-Type: text/plain\r\n";
    let (status, said) = ask(web[runs], "PUT", &note(2), &there, plain, "from there");
    assert_eq!(status, 201, "{said}");
    board_with(web[runs], &there, &["from here", "from there"], STEP);
    board_with(web[here], &host, &["from here", "from there"], STEP);

    // What is not ours, in the router's words, and another site's page, in the core's.
    let (status, words) = ask(web[here], "GET", "/", "board.evil.example", "", "");
    assert_eq!(status, 421, "{words}");
    let (status, words) = ask(web[here], "GET", "/", "nobody.localhost", "", "");
    assert_eq!(status, 404, "{words}");
    let cross = "Content-Type: text/plain\r\nOrigin: https://evil.example\r\n\
                 Sec-Fetch-Site: cross-site\r\nSec-Fetch-Mode: no-cors\r\nSec-Fetch-Dest: empty\r\n";
    let (status, words) = ask(web[here], "POST", "/notes", &host, cross, "x");
    assert_eq!(status, 403, "{words}");
    assert!(words.contains("not for a page of another site"), "{words}");
    // The same at `::1`, which a browser asks first.
    if has_six() {
        let six = SocketAddr::from((Ipv6Addr::LOCALHOST, web[here]));
        let (status, page) = ask_at(six, "GET", "/", &host, "", "");
        assert!(status == 200 && page.contains("</html>"), "{page}");
    }

    // Both notes on both boxes; the box that runs it vanishes; this one runs it itself.
    board_with(web[here], &host, &["\"copied\":true"], STEP);
    let until = Instant::now() + STEP;
    while ask(web[here], "GET", "/notes", &host, "", "")
        .1
        .contains("\"copied\":false")
    {
        assert!(Instant::now() < until, "a note is never copied");
        std::thread::sleep(Duration::from_millis(250));
    }
    let mark = boxes[here].mark();
    boxes[runs].kill();
    boxes[here].expect_after(mark, STAND_IN_BOUND, "a replica of its own", |l| {
        l.starts_with("replica-ready ") && field(l, "app") == Some("board")
    });
    board_with(web[here], &host, &["from here", "from there"], STEP);
    let (status, said) = ask(web[here], "PUT", &note(3), &host, &own, "alone");
    assert_eq!(status, 201, "{said}");

    // The killed one again, without the flag: no port, and the note put while it was away.
    let n = u8::try_from(runs + 1).expect("a box number");
    let mut off = start(n, &dirs[runs], &ports, &[]);
    off.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    off.expect(STEP, "up", |l| health(l, &ids[here], "up"));
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, web[runs]));
    assert!(TcpStream::connect_timeout(&at, Duration::from_secs(3)).is_err());
    assert!(!off.seen.iter().any(|l| l.contains("uplink-forward")));

    assert!(off.stop(STEP), "stops when told");
    assert!(boxes[here].stop(STEP), "stops when told");
}

/// `who` joins the mesh of `member` by its invite.
fn join(who: &mut Host, member: &mut Host) {
    let from = member.mark();
    member.send("invite");
    let reply = member.expect_after(from, STEP, "an invite", |l| {
        l.starts_with("reply command=invite")
    });
    let invite = field(&reply, "invite").expect("invite=");
    who.send(&format!("join {invite}"));
    let joined = who.wait_after(0, STEP, |l| l.starts_with("joined "));
    member.mark();
    assert!(
        joined.is_some(),
        "never joined:\n{}\n{}",
        who.tail(),
        member.tail()
    );
}

/// Box 2 leaves for good, is stopped and forgotten, and joins box 1 again as a new node.
#[test]
fn a_box_that_left_for_good_is_forgotten_and_joins_anew() {
    let root = fresh("forget");
    let ports = [free_port(), free_port()];
    let dirs = [root.join("box1"), root.join("box2")];
    // A port another program has at `::1` alone, where a browser asks first: refused as a whole and
    // said in words, and the box runs on without it.
    let first: IpAddr = if has_six() {
        Ipv6Addr::LOCALHOST.into()
    } else {
        Ipv4Addr::LOCALHOST.into()
    };
    let held = TcpListener::bind((first, 0)).expect("a port");
    let port = held.local_addr().expect("its address").port();
    let mut one = start(1, &dirs[0], &ports, &["--localhost", &port.to_string()]);
    let mut two = start(2, &dirs[1], &ports, &[]);
    let id = booted_id(&mut one);
    enter(&mut one, &id);
    let refused = format!("host localhost refused: port {port} is in use by another program");
    one.expect(STEP, "the port refused", |l| l == refused);
    // The other program lets go: the port opens without the box being started again.
    drop(held);
    let open = format!("listen={}", SocketAddr::from((first, port)));
    one.expect(STEP * 2, "the port open", |l| {
        l.contains(" uplink-forward-listening ") && l.contains(&open)
    });
    let (status, words) = ask(port, "GET", "/", "nobody.localhost", "", "");
    assert_eq!(status, 404, "{words}");
    let ids = [id, booted_id(&mut two)];
    join(&mut two, &mut one);
    one.expect(STEP, "up", |l| health(l, &ids[1], "up"));
    two.expect(STEP, "up", |l| health(l, &ids[0], "up"));
    two.send("leave for-good");
    two.expect(STEP, "removed", |l| l.starts_with("removed "));
    one.expect(STEP, "the other gone", |l| {
        l.starts_with("member-removed ") && l.contains(&ids[1])
    });
    assert!(two.stop(STEP), "stops when told");
    bramble_native_host::forget(&dirs[1]).expect("forgotten");
    let mut again = start(2, &dirs[1], &ports, &[]);
    assert_ne!(booted_id(&mut again), ids[1], "a key of its own");
    join(&mut again, &mut one);
    assert!(again.stop(STEP), "stops when told");
    assert!(one.stop(STEP), "stops when told");
}

/// Where the page puts a note: an id of 32 hex digits.
fn note(n: u8) -> String {
    format!("/notes/{n:032x}")
}
