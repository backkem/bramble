//! Boxes that meet (decision 0067, section 11.9): `brambled --meet <relay>` with the relay on the
//! loopback address, the signaller's own relay core behind its real binding
//! (`bramble-meeting-relay`'s `Hall`) served here over TLS with the made-up authority of
//! `components/bramble-http-client/tests/tls`, which the boxes are given by `--roots`. TLS, not
//! plain `http:`: the meeting keeps the binding's rule (plain `http:` only to a loopback address,
//! which inside a box is the device's own), so a relay on the machine's loopback is reached at
//! the inside address that stands for it (`198.51.100.1`, `--way-out loopback`), as a real relay
//! is, over TLS.
//!
//! Two boxes of one owner key, each its own directory and process, entered from one key file by
//! `ctl enter`, sharing nothing but the relay's URL and the key: each meeting device reads its
//! signaller root, reaches the relay through its node, its edge device, the HTTP client and its
//! router's uplink; they meet at the door, one keeps and one calls, their descriptions cross the
//! relay, and their peer connection (`bramble-peers`: the uplink's STUN answer naming the
//! loopback's inside address, ICE, DTLS, the three channels) carries the place's frames over the
//! host's real UDP sockets; the keeper's contact reaches the caller's node, and a value put on one
//! box is read on the other. A box with `--meet` and no root waits and says what to type. A third
//! box of another key at the same relay never meets them, and after a restart reads the root it
//! holds. `--stun` (section 11.10): the first box asks a STUN server on the loopback address
//! (this test's own, [`StunServer`]) and offers the address it saw, which the uplink's own answer
//! names too; the second asks one that never answers, links by the uplink's answer and says that
//! server was given up; the third, without `--stun`, says what its peers will not reach. Loopback
//! only.

mod common;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bramble_http_wire::{Message, Received, Receiver, RequestTarget, server};
use bramble_meeting_relay::{Hall, Out, Outs};
use common::{BOOT, Host, STEP, field, fresh};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

/// The made-up certificates (`components/bramble-http-client/tests/tls/README.md`).
fn tls_file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../components/bramble-http-client/tests/tls")
        .join(name)
}

/// How long a meeting may take once both boxes hold their roots.
const MEET: Duration = Duration::from_secs(90);

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// What every connection shares: the hall, and each WebSocket's outbox.
struct Shared {
    hall: Hall,
    outboxes: BTreeMap<u64, Sender<Out>>,
    next: u64,
}

fn deliver(shared: &Mutex<Shared>, outs: Outs) {
    let s = shared.lock().unwrap();
    for (id, out) in outs {
        if let Some(tx) = s.outboxes.get(&id) {
            let _ = tx.send(out);
        }
    }
}

/// The relay on the loopback address: the hall behind TLS, HTTP/1.1 and WebSocket, one thread
/// per connection, as the relay device's glue serves it on the fabric. Keeps a line per request
/// and per socket: `request <method> <route> <status>`, `socket <route> <status>`.
struct Relay {
    port: u16,
    lines: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

type Tls = StreamOwned<ServerConnection, TcpStream>;

/// Whether an I/O error is a read timeout (`WouldBlock` on Unix, `TimedOut` on Windows).
fn timed_out(e: &std::io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

/// A route as kept: its path without the query.
fn route(path: &str) -> String {
    path.split('?').next().unwrap_or_default().to_owned()
}

fn serve(mut conn: Tls, source: Vec<u8>, shared: &Mutex<Shared>, lines: &Mutex<Vec<String>>) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 16384];
    let deadline = Instant::now() + STEP;
    let (request, used) = loop {
        match bramble_http_wire::request(&buf) {
            Ok(Some(done)) => break done,
            Ok(None) => {}
            Err(_) => return,
        }
        match conn.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) if timed_out(&e) && Instant::now() < deadline => {}
            Err(_) => return,
        }
    };
    let mut rest = buf.split_off(used.min(buf.len()));
    let path = match &request.target {
        RequestTarget::Absolute(t) => t.path_and_query.clone(),
        RequestTarget::Origin(p) => p.clone(),
        _ => String::new(),
    };
    let auth = request
        .values(siggy_binding::wspost::AUTH_HEADER)
        .next()
        .and_then(|v| std::str::from_utf8(v).ok())
        .map(str::to_owned);
    if let Some(key) = request.websocket_key().map(str::to_owned) {
        let offered = request.protocols();
        let protocols = (!offered.is_empty()).then(|| offered.join(", "));
        return socket(
            conn, &source, &path, auth, protocols, &key, rest, shared, lines,
        );
    }
    while rest.len() < request.length {
        match conn.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => rest.extend_from_slice(&chunk[..n]),
            Err(e) if timed_out(&e) && Instant::now() < deadline => {}
            Err(_) => return,
        }
    }
    rest.truncate(request.length);
    let (reply, outs) =
        shared
            .lock()
            .unwrap()
            .hall
            .request(unix_now(), &source, &path, auth.as_deref(), rest);
    deliver(shared, outs);
    lines.lock().unwrap().push(format!(
        "request {} {} {}",
        request.method,
        route(&path),
        reply.status
    ));
    let mut fields = Vec::new();
    if let Some(c) = reply.content_type {
        fields.push(("content-type".to_owned(), c.as_bytes().to_vec()));
    }
    let mut bytes = bramble_http_wire::answer_head(reply.status, &fields, reply.body.len());
    bytes.extend_from_slice(&reply.body);
    let _ = conn.write_all(&bytes);
    let _ = conn.flush();
    conn.conn.send_close_notify();
    let _ = conn.flush();
}

#[allow(clippy::too_many_arguments)]
fn socket(
    mut conn: Tls,
    source: &[u8],
    path: &str,
    auth: Option<String>,
    protocols: Option<String>,
    key: &str,
    early: Vec<u8>,
    shared: &Mutex<Shared>,
    lines: &Mutex<Vec<String>>,
) {
    let (tx, rx) = channel();
    let (id, opened) = {
        let mut s = shared.lock().unwrap();
        s.next += 1;
        let id = s.next;
        s.outboxes.insert(id, tx);
        let opened = s.hall.open(
            unix_now(),
            source,
            id,
            path,
            auth.as_deref(),
            protocols.as_deref(),
        );
        (id, opened)
    };
    let outs = match opened {
        Ok(outs) => outs,
        Err(status) => {
            shared.lock().unwrap().outboxes.remove(&id);
            lines
                .lock()
                .unwrap()
                .push(format!("socket {} {status}", route(path)));
            let _ = conn.write_all(&bramble_http_wire::answer_head(status, &[], 0));
            let _ = conn.flush();
            return;
        }
    };
    lines
        .lock()
        .unwrap()
        .push(format!("socket {} 101", route(path)));
    let chosen = protocols
        .as_deref()
        .filter(|p| {
            p.split(',')
                .any(|w| w.trim() == siggy_binding::wspost::SUBPROTOCOL)
        })
        .map(|_| siggy_binding::wspost::SUBPROTOCOL);
    let _ = conn.write_all(&bramble_http_wire::switch_head(key, chosen));
    let _ = conn.flush();
    deliver(shared, outs);
    let _ = conn.sock.set_read_timeout(Some(Duration::from_millis(10)));
    let mut frames = Receiver::from_client(&early);
    let mut chunk = [0u8; 16384];
    'run: loop {
        // To the client: what the hall sent this socket.
        while let Ok(out) = rx.try_recv() {
            let frame = match out {
                Out::Text(t) => server::message_frame(&Message::Text(t)).ok(),
                Out::Binary(b) => server::message_frame(&Message::Binary(b)).ok(),
                Out::Close(code) => {
                    let _ = conn.write_all(&server::close_frame(code, ""));
                    let _ = conn.flush();
                    break 'run;
                }
            };
            if let Some(f) = frame {
                if conn.write_all(&f).is_err() {
                    break 'run;
                }
                let _ = conn.flush();
            }
        }
        // From the client: whole messages to the hall.
        loop {
            match frames.read() {
                Ok(Some(Received::Message(m))) => {
                    let (text, data) = match m {
                        Message::Text(t) => (true, t.into_bytes()),
                        Message::Binary(b) => (false, b),
                    };
                    let outs = shared.lock().unwrap().hall.message(id, text, data);
                    deliver(shared, outs);
                }
                Ok(Some(Received::Close(..))) | Err(_) => break 'run,
                Ok(Some(_)) => {}
                Ok(None) => break,
            }
        }
        match conn.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => frames.push(&chunk[..n]),
            Err(e) if timed_out(&e) => {}
            Err(_) => break,
        }
    }
    let outs = {
        let mut s = shared.lock().unwrap();
        s.outboxes.remove(&id);
        s.hall.closed(id)
    };
    deliver(shared, outs);
}

impl Relay {
    fn start() -> Relay {
        let chain = vec![CertificateDer::from_pem_file(tls_file("server.pem")).unwrap()];
        let key = PrivatePkcs8KeyDer::from(std::fs::read(tls_file("server.key.der")).unwrap());
        let config = Arc::new(
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(chain, key.into())
                .unwrap(),
        );
        let shared = Arc::new(Mutex::new(Shared {
            hall: Hall::new().expect("the relay core"),
            outboxes: BTreeMap::new(),
            next: 0,
        }));
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let lines = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::new();
        // Sessions end at their expiry, as the relay device's timer ends them.
        let (s, stopping) = (shared.clone(), stop.clone());
        threads.push(std::thread::spawn(move || {
            while !stopping.load(Ordering::SeqCst) {
                let outs = s.lock().unwrap().hall.expire(unix_now());
                deliver(&s, outs);
                std::thread::sleep(Duration::from_millis(200));
            }
        }));
        let (seen, stopping) = (lines.clone(), stop.clone());
        threads.push(std::thread::spawn(move || {
            while !stopping.load(Ordering::SeqCst) {
                let (stream, from) = match listener.accept() {
                    Ok(pair) => pair,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    Err(_) => return,
                };
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
                let source = match from {
                    SocketAddr::V4(a) => a.ip().octets().to_vec(),
                    SocketAddr::V6(a) => a.ip().octets().to_vec(),
                };
                let conn = StreamOwned::new(ServerConnection::new(config.clone()).unwrap(), stream);
                let (shared, seen) = (shared.clone(), seen.clone());
                std::thread::spawn(move || serve(conn, source, &shared, &seen));
            }
        }));
        Relay {
            port,
            lines,
            stop,
            threads,
        }
    }

    fn lines(&self) -> Vec<String> {
        self.lines.lock().unwrap().clone()
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

/// A STUN server on the loopback address, for the boxes' `--stun` (decision 0067, section
/// 11.10). It answers each Binding request as a server on the network the boxes share would:
/// with the port it saw the request come from, and the machine's loopback named as the boxes
/// reach it ([`bramble_box::HOST_LOOPBACK`]), as a server of the Internet names the public address
/// a home's router gives. Made silent, it hears and never answers. It keeps each source it saw.
struct StunServer {
    port: u16,
    seen: Arc<Mutex<Vec<SocketAddr>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl StunServer {
    fn start(answers: bool) -> StunServer {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        let port = socket.local_addr().unwrap().port();
        let seen: Arc<Mutex<Vec<SocketAddr>>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (kept, stopped) = (Arc::clone(&seen), Arc::clone(&stop));
        let inside: Ipv4Addr = bramble_box::HOST_LOOPBACK.parse().unwrap();
        let thread = std::thread::spawn(move || {
            let mut buf = [0u8; 1500];
            while !stopped.load(Ordering::SeqCst) {
                let Ok((n, from)) = socket.recv_from(&mut buf) else {
                    continue;
                };
                let cookie = 0x2112_A442u32.to_be_bytes();
                if n < 20 || buf[..2] != [0, 1] || buf[4..8] != cookie {
                    continue;
                }
                kept.lock().unwrap().push(from);
                if !answers {
                    continue;
                }
                let mut m = vec![0x01, 0x01, 0x00, 0x0c];
                m.extend_from_slice(&cookie);
                m.extend_from_slice(&buf[8..20]);
                m.extend_from_slice(&[0x00, 0x20, 0x00, 0x08, 0x00, 0x01]);
                m.extend_from_slice(&(from.port() ^ 0x2112).to_be_bytes());
                for (b, k) in inside.octets().iter().zip(cookie) {
                    m.push(b ^ k);
                }
                let _ = socket.send_to(&m, from);
            }
        });
        StunServer {
            port,
            seen,
            stop,
            thread: Some(thread),
        }
    }

    fn seen(&self) -> Vec<SocketAddr> {
        self.seen.lock().unwrap().clone()
    }
}

impl Drop for StunServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Writes a key file readable by its owner only.
fn write_key(path: &Path, bytes: [u8; 32]) -> String {
    let secret = bramble_owner::OwnerSecret::from_bytes(&bytes);
    let text = bramble_owner::encode(&secret);
    std::fs::write(path, format!("{text}\n")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    text
}

/// `brambled ctl <dir> enter <key>`; its lines.
fn enter(dir: &Path, key: &Path) -> Vec<String> {
    let mut tool = Host::spawn(
        "ctl enter",
        &[
            OsString::from("ctl"),
            dir.into(),
            "enter".into(),
            key.into(),
        ],
    );
    assert_eq!(tool.exited(STEP), Some(0), "{}", tool.tail());
    tool.seen.clone()
}

/// A box that meets at `relay`, started in `dir`, with `--stun <stun>` if given: the relay on
/// this machine, so a way out to its loopback alone.
fn meeting_box(n: u8, dir: &Path, relay: &str, stun: Option<&str>) -> Host {
    let ca = tls_file("ca.pem");
    let mut args = vec![
        "--meet",
        relay,
        "--way-out",
        "loopback",
        "--roots",
        ca.to_str().unwrap(),
        "--discovery",
        "off",
    ];
    if let Some(s) = stun {
        args.extend(["--stun", s]);
    }
    Host::start(n, dir, 0, &[], &args)
}

/// What the relay saw and the last lines of each box but its health, for a failure.
fn report(hosts: &[&Host], relay: &Relay) -> String {
    let mut out = format!("relay saw: {:?}\n", relay.lines());
    for h in hosts {
        let lines: Vec<&str> = h
            .seen
            .iter()
            .map(String::as_str)
            .filter(|l| !l.starts_with("health "))
            .collect();
        let from = lines.len().saturating_sub(200);
        out.push_str(&format!("--- {}\n{}\n", h.name, lines[from..].join("\n")));
    }
    out
}

/// Waits on `h` for a line `want` takes, at most `within`; panics with every box's lines.
fn wait(
    h: &mut Host,
    others: &[&Host],
    relay: &Relay,
    within: Duration,
    what: &str,
    want: impl Fn(&str) -> bool,
) -> String {
    match h.wait_after(0, within, want) {
        Some(line) => line,
        None => {
            let mut all: Vec<&Host> = vec![&*h];
            all.extend(others);
            panic!(
                "{}: no `{what}` within {within:?}\n{}",
                h.name,
                report(&all, relay)
            )
        }
    }
}

/// A meeting device's words (`host m<i> meeting-say words=...`).
fn says(l: &str, device: &str, words: &str) -> bool {
    l.starts_with(&format!("host {device} meeting-say words={words}"))
}

#[test]
fn two_boxes_of_one_key_meet_at_a_relay_and_a_box_of_another_key_does_not() {
    let root = fresh("meet");
    let relay = Relay::start();
    let url = format!("https://{}:{}", bramble_box::HOST_LOOPBACK, relay.port);
    let key = root.join("owner.key");
    let secret = write_key(
        &key,
        std::array::from_fn(|i| (i as u8).wrapping_mul(29) ^ 0x5a),
    );
    let other_key = root.join("other.key");
    write_key(
        &other_key,
        std::array::from_fn(|i| (i as u8).wrapping_mul(53) ^ 0xa5),
    );
    let dirs = [root.join("a"), root.join("b"), root.join("c")];
    // Box a asks a STUN server that answers, box b one that never does (section 11.10).
    let stun = StunServer::start(true);
    let silent = StunServer::start(false);
    let stun_at = format!("127.0.0.1:{}", stun.port);
    let silent_at = format!("127.0.0.1:{}", silent.port);

    // A box that meets and holds no root: it says so before anything leaves, and what to type.
    let mut a = meeting_box(1, &dirs[0], &url, Some(&stun_at));
    let said = a.expect(BOOT, "the meet line", |l| l.starts_with("host meet relay="));
    assert!(
        said.contains("this box talks beyond this machine")
            && said.contains(&format!(" stun={stun_at}: ")),
        "{said}"
    );
    let waiting = a.expect(STEP, "waiting", |l| {
        l.starts_with("host meet waiting for a signaller root")
    });
    assert!(waiting.contains(" enter <key file>"), "{waiting}");
    a.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let ready = a.seen.iter().find(|l| l.starts_with("host ready")).unwrap();
    assert!(
        ready.contains("bramble-meeting-box=") && ready.contains("router="),
        "{ready}"
    );
    let id_a = common::booted_id(&mut a);
    a.expect(STEP, "the meeting device waits", |l| {
        says(l, "m0", "no signaller root yet")
    });

    // Entered by the owner's tool: the root lands where the meeting device reads it.
    let lines = enter(&dirs[0], &key);
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("signaller root written to ")),
        "{lines:?}"
    );
    let root_text = std::fs::read_to_string(dirs[0].join("meeting/signaller-root")).unwrap();
    assert!(
        root_text.starts_with("BRAMBLE-SIGNALLER-ROOT:"),
        "{root_text}"
    );
    assert!(
        !root_text.contains(&secret[22..30]),
        "the secret is not in it"
    );
    a.expect(STEP, "the root read", |l| {
        says(l, "m0", "a signaller root: meeting")
    });
    wait(&mut a, &[], &relay, MEET, "at the door", |l| {
        says(l, "m0", "at the door as")
    });
    // Its requests reach the relay: the relay's Info, through the node, the edge device and
    // the uplink.
    let deadline = Instant::now() + STEP;
    while !relay
        .lines()
        .iter()
        .any(|l| l == "request GET /v1/info 200")
    {
        assert!(
            Instant::now() < deadline,
            "the relay heard nothing\n{}",
            report(&[&a], &relay)
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    wait(&mut a, &[], &relay, MEET, "keeping the door", |l| {
        says(l, "m0", "door keeping")
    });

    // The second box of the key: it calls, the keeper answers, a link opens.
    let mut b = meeting_box(2, &dirs[1], &url, Some(&silent_at));
    b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let id_b = common::booted_id(&mut b);
    // How long the second box takes, on the wall clock, from its root to a link and to a read.
    let entered = Instant::now();
    enter(&dirs[1], &key);
    b.expect(STEP, "the root read", |l| {
        says(l, "m1", "a signaller root: meeting")
    });
    let linked_b = wait(&mut b, &[&a], &relay, MEET, "linked", |l| {
        says(l, "m1", "door ") && !l.ends_with("links=none")
    });
    let to_link = entered.elapsed();
    let linked_a = wait(&mut a, &[&b], &relay, MEET, "linked", |l| {
        says(l, "m0", "door keeping") && !l.ends_with("links=none")
    });
    // The keeper's contact reaches the caller's node.
    let contact = wait(&mut b, &[&a], &relay, MEET, "the keeper's contact", |l| {
        l.starts_with("node-contact ") && field(l, "asked") == Some("write")
    });
    assert_eq!(field(&contact, "status"), Some("202"), "{contact}");
    // Each box's requests went through its uplink to this relay: Info, rings and sends (the
    // descriptions and candidates, sealed), the sessions and doorbells as WebSockets.
    let seen = relay.lines();
    assert!(
        seen.iter().any(|l| l == "request GET /v1/info 200"),
        "{seen:?}"
    );
    assert!(
        seen.iter()
            .any(|l| l.starts_with("socket ") && l.ends_with(" 101")),
        "{seen:?}"
    );
    assert!(
        seen.iter()
            .filter(|l| l.starts_with("request POST ") && l.ends_with(" 202"))
            .count()
            >= 2,
        "{seen:?}"
    );
    // Through the link, the two nodes are one mesh: each counts the other up, and a value put
    // on one is read on the other.
    wait(&mut b, &[&a], &relay, MEET, "the keeper up", |l| {
        common::health(l, &id_a, "up")
    });
    wait(&mut a, &[&b], &relay, MEET, "the caller up", |l| {
        common::health(l, &id_b, "up")
    });
    a.send("put hello across");
    a.expect(STEP, "put", |l| l.starts_with("reply command=put"));
    let deadline = Instant::now() + MEET;
    loop {
        let mark = b.mark();
        b.send("get hello");
        let got = b.expect_after(mark, STEP, "get", |l| l.starts_with("reply command=get"));
        if got.contains("value=across") {
            eprintln!(
                "from the root: linked {to_link:?}, read across {:?}",
                entered.elapsed()
            );
            break;
        }
        assert!(Instant::now() < deadline, "never read across: {got}");
        std::thread::sleep(Duration::from_millis(500));
    }

    // Box a's peer asked its STUN server through the uplink, as an ordinary flow: the server saw
    // the uplink's host socket, and the box offered that address, the one the uplink's own
    // answer names too (one host socket per inside endpoint, whatever the destination).
    let inside = bramble_box::HOST_LOOPBACK;
    let gathered = wait(
        &mut a,
        &[&b],
        &relay,
        MEET,
        "the STUN server's answer",
        |l| {
            l.starts_with(&format!(
                "host m0 peers-gathered server={inside}:{} ",
                stun.port
            ))
        },
    );
    let mapped: SocketAddr = field(&gathered, "mapped").unwrap().parse().unwrap();
    assert_eq!(mapped.ip().to_string(), inside, "{gathered}");
    let saw = stun.seen();
    assert!(
        saw.contains(&SocketAddr::from(([127, 0, 0, 1], mapped.port()))),
        "the server saw {saw:?}; the box offered {gathered}"
    );
    assert!(
        a.seen.iter().any(|l| l.starts_with(&format!(
            "host m0 peers-gathered server=10.255.255.2:3478 mapped={mapped} "
        ))),
        "the uplink's own answer for that socket: {}",
        a.tail()
    );
    // Box b's server never answered: it linked without it, by the uplink's answer, and says so
    // once its four requests went unanswered.
    let unanswered = wait(&mut b, &[&a], &relay, MEET, "the silent server", |l| {
        l.starts_with(&format!(
            "host m1 peers-ungathered server={inside}:{} tries=4",
            silent.port
        ))
    });
    eprintln!(
        "a: {gathered}\nb: {unanswered}\nb linked {to_link:?} after its root, the silent server \
         heard {} requests",
        silent.seen().len()
    );
    assert!(silent.seen().len() >= 4, "{:?}", silent.seen());

    // What each meeting device spent at its busiest instant fits the box's fuel per instant.
    for (h, device) in [(&mut a, "m0"), (&mut b, "m1")] {
        let mark = h.mark();
        h.send("host stats");
        let cost = h.expect_after(mark, STEP, "the meeting device's cost", |l| {
            l.starts_with(&format!("host cost device={device} "))
        });
        let number = |key: &str| -> u64 { field(&cost, key).unwrap().parse().unwrap() };
        eprintln!("{}: {cost}", h.name);
        assert!(number("peak") > 0, "{cost}");
        assert!(number("peak") < number("per-instant"), "{cost}");
    }

    // A box of another key at the same relay never meets them.
    let mut c = meeting_box(3, &dirs[2], &url, None);
    // Without `--stun` it says, before anything leaves, what its peers will not reach.
    let alone = c.expect(BOOT, "no STUN server", |l| {
        l.starts_with("host meet no STUN server: ")
    });
    assert!(alone.contains("give --stun <host>:<port>"), "{alone}");
    c.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    enter(&dirs[2], &other_key);
    c.expect(MEET, "keeping its own door", |l| {
        says(l, "m2", "door keeping")
    });
    let (mark_a, mark_b) = (a.mark(), b.mark());
    let met = c.wait_after(0, Duration::from_secs(20), |l| {
        says(l, "m2", "door ") && !l.ends_with("links=none")
    });
    assert_eq!(met, None, "{}", c.tail());
    for (h, mark, device) in [(&mut a, mark_a, "m0"), (&mut b, mark_b, "m1")] {
        let more = h.wait_after(mark, Duration::from_millis(10), |l| {
            says(l, device, "door ") && l.contains(',')
        });
        assert_eq!(more, None, "a second link: {}", h.tail());
    }

    // Restarted, it reads the root it holds: no waiting, the same ground.
    let ground = std::fs::read_to_string(dirs[2].join("ground")).unwrap();
    assert!(c.stop(STEP));
    let mut c = meeting_box(3, &dirs[2], &url, None);
    c.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    c.expect(MEET, "at the door", |l| says(l, "m2", "at the door as"));
    assert!(
        !c.seen
            .iter()
            .any(|l| l.starts_with("host meet waiting") || says(l, "m2", "no signaller root")),
        "{}",
        c.tail()
    );
    assert_eq!(
        std::fs::read_to_string(dirs[2].join("ground")).unwrap(),
        ground
    );

    eprintln!(
        "a: {linked_a}\nb: {linked_b}\nrelay: {} lines; a={id_a} b={id_b}",
        relay.lines().len()
    );
    for h in [&mut a, &mut b, &mut c] {
        assert!(h.stop(STEP));
    }
}

/// A box whose own device cannot be made does not run on as if well (decision 0067, section
/// 11.9): here its meeting device, whose image is missing from the components directory. The box
/// says which device and why, leaves, and exits with an error.
#[test]
fn a_box_whose_own_device_cannot_be_made_stops_and_says_why() {
    let root = fresh("meet-broken");
    let components = root.join("components");
    common::copy_dir(&common::components(), &components);
    std::fs::remove_file(components.join("node-bramble-meeting-box.wasm")).unwrap();
    let ca = tls_file("ca.pem");
    let url = format!("https://{}:1", bramble_box::HOST_LOOPBACK);
    let dir = root.join("box");
    let args: Vec<OsString> = [
        "--components",
        components.to_str().unwrap(),
        "--dir",
        dir.to_str().unwrap(),
        "--box",
        "1",
        "--listen",
        "127.0.0.1:0",
        "--hello",
        "off",
        "--meet",
        &url,
        "--way-out",
        "loopback",
        "--roots",
        ca.to_str().unwrap(),
        "--discovery",
        "off",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    let mut a = Host::spawn("box 1 (no meeting image)", &args);
    a.infra_failure_expected = true;
    let ready = a.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    assert!(ready.contains("bramble-meeting-box=none"), "{ready}");
    let failed = a.expect(STEP, "host failed", |l| l.starts_with("host failed "));
    assert_eq!(field(&failed, "device"), Some("m0"), "{failed}");
    assert!(
        failed.contains("the box cannot work without it"),
        "{failed}"
    );
    assert_eq!(a.exited(STEP), Some(1), "{}", a.tail());
    assert!(
        a.seen
            .iter()
            .any(|l| l.starts_with("stderr brambled: the box stopped: device=m0")),
        "{}",
        a.tail()
    );
}
