//! The crossing keeps a box's secret and lease in use (decision 0081, section 4; the cargo
//! feature `probe`): box 1 of the version 2 fixture (`tests/cross/v2/`), whose secret `provider`
//! and federation lease `anthropic` that release's tools wrote, crosses with box 2. Then its probe's
//! posts go out through its node's rules: one carries the secret, the other a token the box
//! asked for with the lease's key (the issuer given the keys `brambled ctl jwks` prints of it). The
//! responder on the loopback address stands for the provider (`bramble-provider-standin`, the
//! made-up authority of `components/bramble-http-client/tests/tls`). Only the lease's token URL is
//! set again, since the responder's port is this run's.

mod common;
mod crossing;

use std::ffi::OsStr;
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bramble_provider_standin::{Endpoint, Issuer, Rule, http_date};
use common::{STEP, field, free_port, fresh};
use crossing::{BOXES, ISSUER, ORG, RULE, Release, SECRET, copy_fixtures, key_file};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

const INSIDE: &str = bramble_box::HOST_LOOPBACK;
/// What every token the stand-in gives starts with.
const TOKEN: &str = "sk-ant-oat01-standin-";

fn tls_file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../components/bramble-http-client/tests/tls")
        .join(name)
}

fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// A request's line and its `authorization`.
type Seen = (String, Option<String>);

/// The provider's token endpoint and API by the stand-in, and `/v1/key`, which answers `200` to
/// anything; as `lease.rs`'s, a little copied.
struct Provider {
    port: u16,
    endpoint: Arc<Mutex<Option<Endpoint>>>,
    seen: Arc<Mutex<Vec<Seen>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

fn serve(
    conn: &mut StreamOwned<ServerConnection, TcpStream>,
    endpoint: &Mutex<Option<Endpoint>>,
    seen: &Mutex<Vec<Seen>>,
) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let used = loop {
        match bramble_http_wire::request(&buf) {
            Ok(Some((_, used))) => break used,
            Ok(None) => {}
            Err(_) => return,
        }
        match conn.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8_lossy(&buf[..used]).into_owned();
    let field = |name: &str| {
        head.lines()
            .skip(1)
            .filter_map(|l| l.split_once(':'))
            .find(|(k, _)| k.trim().eq_ignore_ascii_case(name))
            .map(|(_, v)| v.trim().to_owned())
    };
    let length: usize = field("content-length")
        .and_then(|l| l.parse().ok())
        .unwrap_or(0);
    let mut body = buf[used..].to_vec();
    while body.len() < length {
        match conn.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
        }
    }
    let line = head.lines().next().unwrap_or_default().to_owned();
    let authorization = field("authorization");
    seen.lock()
        .unwrap()
        .push((line.clone(), authorization.clone()));
    let now = now_s();
    let mut endpoint = endpoint.lock().unwrap();
    let Some(e) = endpoint.as_mut() else {
        return;
    };
    let (status, answer) = if line.starts_with("POST /v1/oauth/token ") {
        let a = e.exchange(now, &body);
        (a.status, a.body)
    } else if line.starts_with("POST /v1/key ") || e.api(now, authorization.as_deref()) == 200 {
        (200, b"{\"content\":\"a made-up answer\"}".to_vec())
    } else {
        (401, b"{\"type\":\"error\"}".to_vec())
    };
    let fields = [
        ("content-type".to_owned(), b"application/json".to_vec()),
        ("date".to_owned(), http_date(now).into_bytes()),
    ];
    let _ = conn.write_all(&bramble_http_wire::answer_head(
        status,
        &fields,
        answer.len(),
    ));
    let _ = conn.write_all(&answer);
    let _ = conn.flush();
    conn.conn.send_close_notify();
    let _ = conn.flush();
}

impl Provider {
    fn start() -> Provider {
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
        let endpoint = Arc::new(Mutex::new(None));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (e, s, stopping) = (endpoint.clone(), seen.clone(), stop.clone());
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
                serve(&mut conn, &e, &s);
            }
        });
        Provider {
            port,
            endpoint,
            seen,
            stop,
            thread: Some(thread),
        }
    }

    /// The issuer, with the keys `brambled ctl jwks` printed.
    fn register(&self, keys: &str) {
        let issuer = Issuer::inline(ISSUER, keys).unwrap();
        let rule = Rule {
            id: RULE.into(),
            organization: ORG.into(),
            subject_prefix: "bramble-box:*".into(),
            audience: None,
            token_lifetime_s: 600,
            scope: "workspace:inference".into(),
            service_account: String::new(),
            workspaces: vec!["wrkspc_standin".into()],
            archived: false,
        };
        *self.endpoint.lock().unwrap() = Some(Endpoint::new(issuer, rule));
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    fn url(&self, path: &str) -> String {
        format!("https://{INSIDE}:{}{path}", self.port)
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[test]
fn the_secret_and_the_lease_a_box_held_are_used_after_it_crossed() {
    let provider = Provider::start();
    let root = fresh("cross-used");
    let dirs = copy_fixtures(&root);
    let key = key_file(&root);
    let this = Release::this();
    let d = dirs[0].as_os_str();

    // The lease's token URL set to this run's responder; the issuer given its keys.
    let url = format!("token-url={}", provider.url("/v1/oauth/token"));
    let (set, code) = this.ctl(
        "ctl lease set",
        &[
            d,
            "lease".as_ref(),
            "anthropic".as_ref(),
            "set".as_ref(),
            url.as_ref(),
        ],
    );
    assert_eq!(code, Some(0), "{}", set.tail());
    let (jwks, code) = this.ctl("ctl jwks", &[OsStr::new("jwks"), d]);
    assert_eq!(code, Some(0), "{}", jwks.tail());
    let keys = jwks
        .seen
        .iter()
        .find(|l| l.starts_with("[{"))
        .unwrap_or_else(|| panic!("{}", jwks.tail()))
        .clone();
    provider.register(&keys);

    let from = bramble_box::MEETING_ON_SEGMENT;
    let key_url = provider.url("/v1/key");
    let messages = provider.url("/v1/messages");
    let by_secret =
        format!("from={from} to={key_url} methods=POST secret=provider header=authorization cap=3");
    let by_lease = format!(
        "from={from} to={messages} methods=POST lease=anthropic header=authorization cap=3"
    );
    let ca = tls_file("ca.pem");
    let extra = [
        "--way-out",
        "loopback",
        "--roots",
        ca.to_str().unwrap(),
        "--allow",
        &by_secret,
        "--allow",
        &by_lease,
    ];
    let ports: Vec<u16> = (0..BOXES).map(|_| free_port()).collect();
    let mut one = this.start(1, &dirs[0], &ports, &extra);
    let mut two = this.start(2, &dirs[1], &ports, &[]);
    for b in [&mut one, &mut two] {
        b.expect(common::BOOT, "awaiting", |l| {
            l.starts_with("crossing-awaiting ")
        });
    }
    let (tool, code) = this.ctl("ctl cross", &[d, OsStr::new("cross"), key.as_os_str()]);
    assert_eq!(code, Some(0), "{}", tool.tail());
    for b in [&mut one, &mut two] {
        b.expect(STEP, "crossed", |l| l.starts_with("crossed "));
    }
    one.expect(STEP, "the edge device", |l| {
        l.starts_with("host x0 edge-listening")
    });
    one.send(&format!(
        "host probe post={key_url},{messages} field=authorization:device-own every=2000"
    ));
    for i in ["0", "1"] {
        let post = one.expect(STEP * 2, "a post", |l| {
            l.starts_with("host p0 probe-post ") && field(l, "index") == Some(i)
        });
        assert_eq!(
            field(&post, "status"),
            Some("200"),
            "{post}\n{}",
            one.tail()
        );
    }
    let seen = provider.seen();
    let by = |path: &str| {
        seen.iter()
            .find(|(line, _)| line.starts_with(&format!("POST {path} ")))
            .and_then(|(_, a)| a.clone())
            .unwrap_or_else(|| panic!("no request to {path}: {seen:?}"))
    };
    assert_eq!(by("/v1/key"), SECRET, "the secret the box held, put on");
    assert!(
        seen.iter()
            .any(|(l, _)| l.starts_with("POST /v1/oauth/token ")),
        "a token asked with the lease's key: {seen:?}"
    );
    assert!(
        by("/v1/messages").starts_with(&format!("Bearer {TOKEN}")),
        "{seen:?}"
    );
    eprintln!(
        "after the crossing: the secret put on /v1/key, and a token the box asked with its lease \
         put on /v1/messages"
    );
    for b in [&mut one, &mut two] {
        assert!(b.stop(STEP), "{} stops", b.name);
    }
}
