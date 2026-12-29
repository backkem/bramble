//! A box's real way out (decision 0067): `--way-out` gives the box's router the host's sockets,
//! and the node's out side, the HTTP edge device and its real client (`bramble-http-client`) reach
//! a TLS responder on the loopback address with a made-up certificate authority added by
//! `--roots`: a request and a WebSocket, both through the node's one rule (`--relay`); a request
//! no rule names is refused by the node; one UDP exchange with a loopback echo and the STUN answer
//! of the uplink, from one socket. With an empty grant nothing leaves (the uplink journals the
//! refusal); without `--way-out` the node answers `502`. The tries are made by a probe device at
//! the meeting device's address (`host probe`). Loopback only; nothing listens beyond it.

mod common;

use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use bramble_http_wire::{Message, Received, Receiver};
use common::{BOOT, Host, STEP, booted_id, enter, field, fresh};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

/// The made-up certificates (`components/bramble-http-client/tests/tls/README.md`).
fn tls_file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../components/bramble-http-client/tests/tls")
        .join(name)
}

/// The inside address that stands for the host's loopback.
const INSIDE: &str = bramble_box::HOST_LOOPBACK;

const BODY: &[u8] = b"hello, inside";

/// A TLS responder on the loopback address: `BODY` to every request, and a WebSocket that
/// echoes each message and answers a close. Keeps each request's first line.
struct Responder {
    port: u16,
    lines: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

fn serve(conn: &mut StreamOwned<ServerConnection, TcpStream>, lines: &Mutex<Vec<String>>) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let (request, used) = loop {
        match bramble_http_wire::request(&buf) {
            Ok(Some(done)) => break done,
            Ok(None) => {}
            Err(_) => return,
        }
        match conn.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8_lossy(&buf[..used]).into_owned();
    lines
        .lock()
        .unwrap()
        .push(head.lines().next().unwrap_or_default().to_owned());
    let Some(key) = request.websocket_key().map(str::to_owned) else {
        let answer = bramble_http_wire::answer_head(200, &[], BODY.len());
        let _ = conn.write_all(&answer);
        let _ = conn.write_all(BODY);
        let _ = conn.flush();
        conn.conn.send_close_notify();
        let _ = conn.flush();
        return;
    };
    let _ = conn.write_all(&bramble_http_wire::switch_head(&key, None));
    let _ = conn.flush();
    let mut frames = Receiver::from_client(&buf[used..]);
    loop {
        match frames.read() {
            Ok(Some(Received::Message(m))) => {
                if let Ok(f) = bramble_http_wire::server::message_frame(&m) {
                    let _ = conn.write_all(&f);
                    let _ = conn.flush();
                }
                if let Message::Text(t) = m {
                    lines.lock().unwrap().push(format!("message {t}"));
                }
            }
            Ok(Some(Received::Close(code, _))) => {
                // Written down first: whoever hears the close may look at once.
                lines.lock().unwrap().push("close".to_owned());
                let _ = conn.write_all(&bramble_http_wire::server::close_frame(
                    code.unwrap_or(1000),
                    "",
                ));
                let _ = conn.flush();
                return;
            }
            Ok(Some(_)) => {}
            Ok(None) => match conn.read(&mut chunk) {
                Ok(0) | Err(_) => return,
                Ok(n) => frames.push(&chunk[..n]),
            },
            Err(_) => return,
        }
    }
}

impl Responder {
    fn start() -> Responder {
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
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let lines = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (seen, stopping) = (lines.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            while !stopping.load(Ordering::SeqCst) {
                let stream = match listener.accept() {
                    Ok((s, _)) => s,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    Err(_) => return,
                };
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
                let conn = ServerConnection::new(config.clone()).unwrap();
                let mut conn = StreamOwned::new(conn, stream);
                serve(&mut conn, &seen);
            }
        });
        Responder {
            port,
            lines,
            stop,
            thread: Some(thread),
        }
    }

    fn lines(&self) -> Vec<String> {
        self.lines.lock().unwrap().clone()
    }
}

impl Drop for Responder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A UDP echo on the loopback address, keeping each sender's address.
struct Echo {
    port: u16,
    peers: Arc<Mutex<Vec<SocketAddr>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Echo {
    fn start() -> Echo {
        let socket = UdpSocket::bind("127.0.0.1:0").expect("bind loopback");
        socket
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let port = socket.local_addr().unwrap().port();
        let peers = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (seen, stopping) = (peers.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            while !stopping.load(Ordering::SeqCst) {
                if let Ok((n, from)) = socket.recv_from(&mut buf) {
                    seen.lock().unwrap().push(from);
                    let _ = socket.send_to(&buf[..n], from);
                }
            }
        });
        Echo {
            port,
            peers,
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for Echo {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A box with `extra` arguments, entered by the owner's admission, its probe made with `settings` once its router and
/// (with a way out) its edge device are up; returns it once the probe is done.
fn probe(name: &str, extra: &[&str], way_out: bool, settings: &str) -> Host {
    let dir = fresh(name).join("box");
    let mut b = Host::start(1, &dir, 0, &[], extra);
    b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let id = booted_id(&mut b);
    enter(&mut b, &id);
    if way_out {
        b.expect(STEP, "the edge device", |l| {
            l.starts_with("host x0 edge-listening")
        });
        for rule in bramble_box::UPLINK_RULES {
            b.expect(STEP, "the uplink's rules", |l| {
                l.starts_with("host r0 uplink-allow-added") && l.contains(rule)
            });
        }
    }
    b.send(&format!("host probe {settings}"));
    b.expect(STEP, "the probe made", |l| {
        l.starts_with("host probe device=p0")
    });
    b.expect(Duration::from_secs(90), "the probe done", |l| {
        l.starts_with("host p0 probe-done")
    });
    b
}

fn line(b: &mut Host, kind: &str, also: impl Fn(&str) -> bool) -> String {
    let prefix = format!("host p0 {kind} ");
    b.expect(STEP, kind, |l| {
        (l.starts_with(&prefix) || l == prefix.trim_end()) && also(l)
    })
}

#[test]
fn a_box_with_a_way_out_reaches_tls_on_loopback_through_its_node_and_its_uplink() {
    let responder = Responder::start();
    let echo = Echo::start();
    let other = Responder::start();
    let relay = format!("https://{INSIDE}:{}", responder.port);
    let ca = tls_file("ca.pem");
    let settings = format!(
        "get={relay}/hello,https://{INSIDE}:{}/nobody ws=wss://{INSIDE}:{}/ws \
         stun={}:3478 udp-refused=192.0.2.1:9 udp={INSIDE}:{}",
        other.port,
        responder.port,
        bramble_box::Inner::NATIVE.uplink(),
        echo.port
    );
    let mut b = probe(
        "way-out",
        &[
            "--way-out",
            "loopback",
            "--relay",
            &relay,
            "--roots",
            ca.to_str().unwrap(),
        ],
        true,
        &settings,
    );
    // The request the rule names: over TLS to the responder, in origin form.
    let got = line(&mut b, "probe-get", |l| field(l, "index") == Some("0"));
    assert_eq!(field(&got, "status"), Some("200"), "{got}\n{}", b.tail());
    assert_eq!(field(&got, "bytes"), Some("13"), "{got}");
    // One no rule names: refused by the node, and nothing reached the other responder.
    let refused = line(&mut b, "probe-get", |l| field(l, "index") == Some("1"));
    assert_eq!(field(&refused, "status"), Some("403"), "{refused}");
    assert!(other.lines().is_empty(), "{:?}", other.lines());
    b.expect(STEP, "the node's refusal", |l| {
        l.starts_with("http-out ") && l.contains(&format!(":{} refused=", other.port))
    });
    // The WebSocket: two messages each way and a close.
    line(&mut b, "probe-ws-opened", |_| true);
    line(&mut b, "probe-ws-message", |l| {
        field(l, "text") == Some("one")
    });
    line(&mut b, "probe-ws-message", |l| {
        field(l, "text") == Some("two")
    });
    let closed = line(&mut b, "probe-ws-closed", |_| true);
    assert_eq!(field(&closed, "code"), Some("1000"), "{closed}");
    // STUN and the echo, from one inside socket: with the loopback all the host grants, the STUN
    // answer names the inside address of the loopback, where a box on this machine reaches it
    // (decision 0067, section 11.9), at the port of the host socket the echo saw.
    let stun = line(&mut b, "probe-stun", |_| true);
    let mapped: SocketAddr = field(&stun, "mapped").unwrap().parse().unwrap();
    // A datagram to an address the host does not grant (as Android refuses one to the local
    // network without its permission, decision 0089) is lost alone: the echo after it, from the
    // same inside socket, is answered through the same host socket.
    let refused = line(&mut b, "probe-udp-refused", |_| true);
    assert_eq!(field(&refused, "to"), Some("192.0.2.1:9"), "{refused}");
    let udp = line(&mut b, "probe-udp", |_| true);
    assert_eq!(field(&udp, "bytes"), Some("4"), "{udp}");
    let peers = echo.peers.lock().unwrap().clone();
    assert_eq!(mapped.ip().to_string(), INSIDE, "{stun}");
    let loopback = SocketAddr::from(([127, 0, 0, 1], mapped.port()));
    assert_eq!(peers, [loopback], "one host socket, the one STUN named");
    let lines = responder.lines();
    assert_eq!(
        lines,
        [
            "GET /hello HTTP/1.1",
            "GET /ws HTTP/1.1",
            "message one",
            "message two",
            "close"
        ],
        "{}",
        b.tail()
    );
    // The node's lines name no path.
    let out = b.expect(STEP, "the node's line", |l| {
        l.starts_with("http-out ") && l.contains("status=200")
    });
    assert!(!out.contains("/hello"), "{out}");
    assert!(b.stop(STEP));
}

#[test]
fn with_an_empty_grant_nothing_leaves() {
    let responder = Responder::start();
    let relay = format!("https://{INSIDE}:{}", responder.port);
    let ca = tls_file("ca.pem");
    let mut b = probe(
        "way-out-none",
        &[
            "--way-out",
            "none",
            "--relay",
            &relay,
            "--roots",
            ca.to_str().unwrap(),
        ],
        true,
        &format!("get={relay}/hello"),
    );
    let got = line(&mut b, "probe-get", |_| true);
    assert_eq!(field(&got, "status"), Some("502"), "{got}\n{}", b.tail());
    let refused = b.expect(STEP, "the uplink's refusal", |l| {
        l.starts_with("host r0 uplink-refused")
    });
    assert_eq!(field(&refused, "reason"), Some("host-denied"), "{refused}");
    assert!(responder.lines().is_empty(), "nothing reached the host");
    assert!(b.stop(STEP));
}

#[test]
fn without_a_way_out_the_node_answers_502() {
    let relay = format!("https://{INSIDE}:443");
    let mut b = probe(
        "way-out-off",
        &["--relay", &relay],
        false,
        &format!("get={relay}/hello"),
    );
    let got = line(&mut b, "probe-get", |_| true);
    assert_eq!(field(&got, "status"), Some("502"), "{got}\n{}", b.tail());
    let ready = b.expect(STEP, "host ready", |l| l.starts_with("host ready"));
    assert!(!ready.contains("router-uplink"), "{ready}");
    assert!(b.stop(STEP));
}
