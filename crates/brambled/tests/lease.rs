//! A box's own token at its way out (decision 0078): the owner makes the box's federation key
//! with `brambled ctl <dir> lease anthropic new federation`, sets the stand-in's ids and token URL
//! with `... set`, and gives the issuer the key `brambled ctl jwks` prints; a device's posts are
//! allowed with `--allow ... lease=anthropic header=authorization`. The box's edge device signs an
//! assertion, exchanges it at a TLS responder on the loopback address that stands for the
//! provider's token endpoint and its API (`bramble-provider-standin`, the made-up authority of
//! `components/bramble-http-client/tests/tls` added by `--roots`), and puts the token on in place
//! of the device's own field. Used again without asking; every token revoked at the stand-in, the
//! next post answered by one resend with a new one; the lease removed, refused in words. `show`
//! prints no private key. No eight characters of the key's text or a token are in a line any
//! process printed, or a file of the box but the lease's own. No real provider: loopback only.

mod common;

use std::collections::HashSet;
use std::ffi::OsString;
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bramble_provider_standin::{Endpoint, Issuer, Rule, http_date};
use common::{BOOT, Host, STEP, booted_id, enter, field, fresh, list};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

/// The inside address that stands for the host's loopback.
const INSIDE: &str = bramble_box::HOST_LOOPBACK;
const ISSUER: &str = "https://bramble.invalid/owner/0a0b0c0d";
const ORG: &str = "00000000-0000-4000-8000-000000000000";
const RULE: &str = "fdrl_01standin";
/// What every token the stand-in gives starts with.
const TOKEN: &str = "sk-ant-oat01-standin-";
/// Between the probe's posts: past a minute between the first and the third, so that the token
/// revoked is not one just given.
const EVERY_MS: u64 = 31_000;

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

/// What the responder saw of one request: its request line, its `authorization`, if any.
type Seen = (String, Option<String>);

/// A TLS responder on the loopback address standing for the provider: its token endpoint and its
/// API, by the stand-in.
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
    } else if e.api(now, authorization.as_deref()) == 200 {
        (200, b"{\"content\":\"a made-up answer\"}".to_vec())
    } else {
        (
            401,
            br#"{"type":"error","error":{"type":"authentication_error","message":"invalid bearer token"}}"#.to_vec(),
        )
    };
    let date = http_date(now);
    let fields = [
        ("content-type".to_owned(), b"application/json".to_vec()),
        ("date".to_owned(), date.into_bytes()),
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

    fn with<T>(&self, f: impl FnOnce(&mut Endpoint) -> T) -> T {
        f(self.endpoint.lock().unwrap().as_mut().unwrap())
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

/// `brambled ctl <args>`, run to its end; its exit code.
fn ctl(name: &str, args: &[&str]) -> (Host, Option<i32>) {
    let mut all: Vec<OsString> = vec!["ctl".into()];
    all.extend(args.iter().map(OsString::from));
    let mut tool = Host::spawn(name, &all);
    tool.close_stdin();
    let code = tool.exited(STEP);
    (tool, code)
}

fn post(b: &mut Host, index: usize, within: Duration) -> String {
    let i = index.to_string();
    b.expect(within, "a post", |l| {
        l.starts_with("host p0 probe-post ") && field(l, "index") == Some(i.as_str())
    })
}

/// Every eight consecutive bytes of `secrets`.
fn needles(secrets: &[&str]) -> HashSet<[u8; 8]> {
    secrets
        .iter()
        .flat_map(|s| s.as_bytes().windows(8))
        .map(|w| <[u8; 8]>::try_from(w).unwrap())
        .collect()
}

fn holds(held: &[u8], needles: &HashSet<[u8; 8]>) -> bool {
    held.windows(8)
        .any(|w| needles.contains(&<[u8; 8]>::try_from(w).unwrap()))
}

#[test]
fn the_box_asks_for_its_own_token_and_keeps_it_to_itself() {
    let provider = Provider::start();
    let root = fresh("lease");
    let dir = root.join("box");
    std::fs::create_dir_all(&dir).unwrap();
    let d = dir.to_str().unwrap();
    // The owner's tool: the key made, the ids and the stand-in's token URL set, the issuer's keys.
    let (made, code) = ctl(
        "ctl lease new",
        &[
            d,
            "lease",
            "anthropic",
            "new",
            "federation",
            "--issuer",
            ISSUER,
        ],
    );
    assert_eq!(code, Some(0), "{}", made.tail());
    let token_url = format!("token-url={}", provider.url("/v1/oauth/token"));
    let (set, code) = ctl(
        "ctl lease set",
        &[
            d,
            "lease",
            "anthropic",
            "set",
            &format!("organization={ORG}"),
            &format!("rule={RULE}"),
            &token_url,
        ],
    );
    assert_eq!(code, Some(0), "{}", set.tail());
    assert!(
        set.seen
            .iter()
            .any(|l| l.starts_with("lease anthropic complete")),
        "{}",
        set.tail()
    );
    let (jwks, code) = ctl("ctl jwks", &["jwks", d]);
    assert_eq!(code, Some(0), "{}", jwks.tail());
    let keys = jwks
        .seen
        .iter()
        .find(|l| l.starts_with("[{"))
        .unwrap_or_else(|| panic!("{}", jwks.tail()))
        .clone();
    provider.register(&keys);
    let (shown, code) = ctl("ctl lease show", &[d, "lease", "anthropic", "show"]);
    assert_eq!(code, Some(0), "{}", shown.tail());
    let lease_file = dir.join("leases").join("anthropic");
    let text = std::fs::read_to_string(&lease_file).unwrap();
    let key_text = text
        .lines()
        .find_map(|l| l.strip_prefix("key="))
        .unwrap()
        .to_owned();

    let rule = format!(
        "from={} to={} methods=POST lease=anthropic header=authorization cap=10",
        bramble_box::MEETING_ON_SEGMENT,
        provider.url("/v1/messages")
    );
    let messages = provider.url("/v1/messages");
    let settings = format!(
        "post={messages},{messages},{messages},{messages} \
         field=authorization:device-own every={EVERY_MS}"
    );
    let ca = tls_file("ca.pem");
    let extra = [
        "--way-out",
        "loopback",
        "--roots",
        ca.to_str().unwrap(),
        "--allow",
        &rule,
    ];
    let mut b = Host::start(1, &dir, 0, &[], &extra);
    b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let id = booted_id(&mut b);
    enter(&mut b, &id);
    b.expect(STEP, "the edge device", |l| {
        l.starts_with("host x0 edge-listening")
    });
    for rule in bramble_box::UPLINK_RULES {
        b.expect(STEP, "the uplink's rules", |l| {
            l.starts_with("host r0 uplink-allow-added") && l.contains(rule)
        });
    }
    b.send(&format!("host probe {settings}"));
    b.expect(STEP, "the probe made", |l| {
        l.starts_with("host probe device=p0")
    });
    // The first post: a token asked with the box's assertion, then put on.
    let first = post(&mut b, 0, Duration::from_secs(60));
    assert_eq!(
        field(&first, "status"),
        Some("200"),
        "{first}\n{}",
        b.tail()
    );
    let line = b.expect(STEP, "the node's line", |l| {
        l.starts_with("http-out ") && l.contains("status=200")
    });
    assert_eq!(field(&line, "lease"), Some("anthropic"), "{line}");
    assert_eq!(field(&line, "dropped"), Some("authorization"), "{line}");
    // The second: the same token, nothing asked.
    let second = post(&mut b, 1, Duration::from_secs(45));
    assert_eq!(field(&second, "status"), Some("200"), "{second}");
    assert_eq!(provider.with(|e| e.given()), 1);
    // Every token revoked at the provider: the third is refused there, and sent once more with a
    // new token.
    provider.with(Endpoint::revoke_all);
    let third = post(&mut b, 2, Duration::from_secs(45));
    assert_eq!(
        field(&third, "status"),
        Some("200"),
        "{third}\n{}",
        b.tail()
    );
    assert_eq!(provider.with(|e| e.given()), 2);
    assert!(provider.with(|e| e.history().is_empty()));
    // Removed: refused in words.
    let (removed, code) = ctl("ctl lease remove", &[d, "lease", "anthropic", "--remove"]);
    assert_eq!(code, Some(0), "{}", removed.tail());
    let fourth = post(&mut b, 3, Duration::from_secs(45));
    assert_eq!(field(&fourth, "status"), Some("403"), "{fourth}");
    assert_eq!(
        field(&fourth, "refused"),
        Some("this_box_holds_no_lease_anthropic"),
        "{fourth}"
    );
    b.expect(STEP, "the probe done", |l| {
        l.starts_with("host p0 probe-done")
    });
    assert!(b.stop(STEP));

    // What the provider saw: two exchanges, four posts with a token, one of them revoked; never
    // the device's own.
    let seen = provider.seen();
    let lines: Vec<&str> = seen
        .iter()
        .map(|(l, _)| l.split(' ').take(2).collect::<Vec<_>>().join(" "))
        .map(|l| if l.contains("oauth") { "token" } else { "post" })
        .collect();
    assert_eq!(
        lines,
        ["token", "post", "post", "post", "token", "post"],
        "{seen:?}"
    );
    let tokens: Vec<String> = seen.iter().filter_map(|(_, a)| a.clone()).collect();
    assert!(
        tokens
            .iter()
            .all(|a| a.starts_with(&format!("Bearer {TOKEN}"))),
        "the device's own reached it: {tokens:?}"
    );
    // The search: every line printed, every file of the box but the lease's own. A stand-in's
    // token is its prefix and a counter, so the prefix is what the search looks for: the
    // counter's digits are in any id of zeros.
    let needles = needles(&[key_text.as_str(), TOKEN]);
    assert!(
        holds(text.as_bytes(), &needles),
        "the search finds what is there"
    );
    for p in [&made, &set, &jwks, &shown, &removed, &b] {
        for line in &p.seen {
            assert!(
                !holds(line.as_bytes(), &needles),
                "{} printed a key or a token: {line}",
                p.name
            );
        }
    }
    let mut files = Vec::new();
    list(&root, &mut files);
    for f in &files {
        let held = std::fs::read(f).unwrap();
        assert!(
            !holds(&held, &needles),
            "{} holds a key or a token",
            f.display()
        );
    }
    eprintln!(
        "no key or token in {} files or the lines printed",
        files.len()
    );
}

/// `ctl lease` refuses in words, and leaves what was written.
#[test]
fn the_tool_refuses_in_words() {
    let root = fresh("lease-refused");
    let dir = root.join("box");
    std::fs::create_dir_all(&dir).unwrap();
    let d = dir.to_str().unwrap();
    for (args, words) in [
        (
            vec![d, "lease", "anthropic", "new", "federation"],
            "--issuer: ",
        ),
        (
            vec![
                d,
                "lease",
                "anthropic",
                "new",
                "sign-in",
                "--issuer",
                ISSUER,
            ],
            "sign-in: the kinds this tool makes: federation",
        ),
        (
            vec![d, "lease", "anthropic", "set", "rule=fdrl_x"],
            "this box holds no lease anthropic",
        ),
        (vec!["jwks", d], "no federation lease"),
    ] {
        let (tool, code) = ctl("ctl lease", &args);
        assert_eq!(code, Some(1), "{args:?}: {}", tool.tail());
        assert!(
            tool.seen.iter().any(|l| l.contains(words)),
            "{args:?}: {}",
            tool.tail()
        );
    }
    let (made, code) = ctl(
        "ctl lease new",
        &[
            d,
            "lease",
            "anthropic",
            "new",
            "federation",
            "--issuer",
            ISSUER,
        ],
    );
    assert_eq!(code, Some(0), "{}", made.tail());
    let file = dir.join("leases").join("anthropic");
    let text = std::fs::read(&file).unwrap();
    let (tool, code) = ctl(
        "ctl lease set",
        &[d, "lease", "anthropic", "set", "rule=rule-1"],
    );
    assert_eq!(code, Some(1), "{}", tool.tail());
    assert!(
        tool.seen.iter().any(|l| l.contains("rule: ")),
        "{}",
        tool.tail()
    );
    assert_eq!(std::fs::read(&file).unwrap(), text, "a refused set wrote");
    // On Unix, a box with a lease others can read does not start, naming `chmod 600`.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
        let mut b = Host::start(1, &dir, 0, &[], &[]);
        let code = b.exited(STEP);
        assert_eq!(code, Some(1), "{}", b.tail());
        assert!(
            b.seen
                .iter()
                .any(|l| l.contains("a lease others can read") && l.contains("chmod 600")),
            "{}",
            b.tail()
        );
    }
}
