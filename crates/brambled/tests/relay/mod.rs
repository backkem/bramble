//! The relay on the loopback address, for the checks that meet (decision 0067, section 11.9) and
//! for `examples/relay-standin.rs`: the signaller's own relay core behind its real binding
//! (`bramble-meeting-relay`'s `Hall`), served over TLS with the made-up authority of
//! `components/bramble-http-client/tests/tls`.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bramble_http_wire::{Message, Received, Receiver, RequestTarget, server};
use bramble_meeting_relay::{Hall, Out, Outs};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

/// How long a request's head and body may take to arrive.
const STEP: Duration = Duration::from_secs(30);

/// The made-up certificates (`components/bramble-http-client/tests/tls/README.md`).
pub(crate) fn tls_file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../components/bramble-http-client/tests/tls")
        .join(name)
}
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
pub(crate) struct Relay {
    pub(crate) port: u16,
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
    pub(crate) fn start() -> Relay {
        Self::start_at("127.0.0.1:0")
    }

    /// The relay on `bind` (`address:port`; port 0 for one the system chooses).
    pub(crate) fn start_at(bind: &str) -> Relay {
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
        let listener = TcpListener::bind(bind).expect("bind the relay's address");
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

    pub(crate) fn lines(&self) -> Vec<String> {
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
