//! One key at a box's way out (decision 0074): the owner puts a made-up key with `brambled ctl
//! <dir> secret`, from a file and from standard input, and allows a device one request with
//! `--allow`; the box's node asks its edge device to put the key on, the edge device reads it from
//! its disk `secrets` and sends the request through `bramble-http-client` to a TLS responder on the
//! loopback address that stands for the provider (the made-up authority of
//! `components/bramble-http-client/tests/tls`, added by `--roots`). The device (`host probe`, at
//! the meeting device's address) sends its own `x-api-key`, which the node drops; the responder
//! gets the box's key alone. A key changed while the box runs is on the next request, with no
//! restart; a removed one is refused in words; the fourth request in the hour is over the cap; a
//! path the rule does not name never leaves. Under `--way-out none` the device is told `502`. On
//! Unix, a key file others can read is refused, and so is a box started with a secret others can
//! read, each naming the file and `chmod 600`. No eight characters of a key are in a line any
//! process printed, a file of the box but the secret's own, what the compile cache gained, or the
//! box's command line and environment. No real provider and no real key: loopback only.

mod common;

use std::collections::HashSet;
use std::ffi::OsString;
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use common::{BOOT, Host, STEP, booted_id, enter, field, fresh, list, write_key};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

/// The made-up keys: no provider's, in no other file.
const FIRST: &str = "mu-4b8e2d7a1c9f30655e7d1b0c";
const SECOND: &str = "mu-c3a90f6e2b5d18477a0e9f2d";

/// The inside address that stands for the host's loopback.
const INSIDE: &str = bramble_box::HOST_LOOPBACK;

/// How long the probe waits between its posts, so that the check can change the key between them.
const EVERY_MS: u64 = 8_000;

fn tls_file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../components/bramble-http-client/tests/tls")
        .join(name)
}

/// A TLS responder on the loopback address standing for the provider: `200` and `ok` to every
/// request; keeps each request's head.
struct Provider {
    port: u16,
    heads: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

fn serve(conn: &mut StreamOwned<ServerConnection, TcpStream>, heads: &Mutex<Vec<String>>) {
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
    heads
        .lock()
        .unwrap()
        .push(String::from_utf8_lossy(&buf[..used]).into_owned());
    let _ = conn.write_all(&bramble_http_wire::answer_head(200, &[], 2));
    let _ = conn.write_all(b"ok");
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
        let heads = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (seen, stopping) = (heads.clone(), stop.clone());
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
        Provider {
            port,
            heads,
            stop,
            thread: Some(thread),
        }
    }

    fn heads(&self) -> Vec<String> {
        self.heads.lock().unwrap().clone()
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

/// The value of field `name` in a request's head, if there is one.
fn header<'a>(head: &'a str, name: &str) -> Vec<&'a str> {
    head.lines()
        .skip(1)
        .filter_map(|l| l.split_once(':'))
        .filter(|(k, _)| k.trim().eq_ignore_ascii_case(name))
        .map(|(_, v)| v.trim())
        .collect()
}

/// The owner's rule: the probe's posts to the responder's `/v1/messages`, the key `provider` in
/// `x-api-key`, three an hour.
fn allow(provider: &Provider) -> String {
    format!(
        "from={} to={} methods=POST secret=provider header=x-api-key cap=3",
        bramble_box::MEETING_ON_SEGMENT,
        provider.url("/v1/messages")
    )
}

/// `brambled ctl <dir> secret <name> <from>`, with `input` on its standard input if given, run
/// to its end; its exit code.
fn secret(dir: &Path, name: &str, from: &str, input: Option<&str>) -> (Host, Option<i32>) {
    let args: Vec<OsString> = vec![
        "ctl".into(),
        dir.into(),
        "secret".into(),
        name.into(),
        from.into(),
    ];
    let mut tool = Host::spawn(&format!("ctl secret {from}"), &args);
    if let Some(input) = input {
        tool.send(input);
    }
    tool.close_stdin();
    let code = tool.exited(STEP);
    (tool, code)
}

/// A box with `extra` arguments, entered by the owner's admission, its edge device and uplink up, its probe made with
/// `settings`.
fn probe(dir: &Path, extra: &[&str], settings: &str) -> Host {
    let mut b = Host::start(1, dir, 0, &[], extra);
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
    b
}

fn post(b: &mut Host, index: usize, within: Duration) -> String {
    let i = index.to_string();
    b.expect(within, "a post", |l| {
        l.starts_with("host p0 probe-post ") && field(l, "index") == Some(i.as_str())
    })
}

/// Every eight consecutive bytes of the keys, as text and in hex.
fn needles() -> HashSet<[u8; 8]> {
    let mut all = HashSet::new();
    for key in [FIRST, SECOND] {
        let hex: String = key.bytes().map(|b| format!("{b:02x}")).collect();
        for form in [key.to_owned(), hex.clone(), hex.to_uppercase()] {
            for w in form.as_bytes().windows(8) {
                all.insert(<[u8; 8]>::try_from(w).unwrap());
            }
        }
    }
    all
}

fn holds(held: &[u8], needles: &HashSet<[u8; 8]>) -> bool {
    held.windows(8)
        .any(|w| needles.contains(&<[u8; 8]>::try_from(w).unwrap()))
}

/// On Linux, the box's command line and environment as the system holds them; elsewhere the
/// arguments the check gave it (the environment it inherits holds no key either way).
fn process_text(b: &Host, args: &[&str]) -> Vec<u8> {
    let mut text = args.join(" ").into_bytes();
    #[cfg(target_os = "linux")]
    for part in ["cmdline", "environ"] {
        let read = std::fs::read(format!("/proc/{}/{part}", b.pid()));
        text.extend(read.unwrap_or_else(|e| panic!("/proc/{}/{part}: {e}", b.pid())));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = b;
    for (k, v) in std::env::vars_os() {
        text.extend(k.as_encoded_bytes());
        text.extend(v.as_encoded_bytes());
    }
    text
}

#[test]
fn the_box_puts_its_key_on_what_the_owner_allows_and_says_it_nowhere() {
    let began = SystemTime::now();
    let provider = Provider::start();
    let root = fresh("one-key");
    let dir = root.join("box");
    std::fs::create_dir_all(&dir).unwrap();
    // The first key from a file only its owner reads.
    let file = root.join("provider-key");
    write_key(&file, &format!("{FIRST}\n"));
    let (written, code) = secret(&dir, "provider", file.to_str().unwrap(), None);
    assert_eq!(code, Some(0), "{}", written.tail());
    assert!(
        written
            .seen
            .iter()
            .any(|l| l.starts_with("secret provider written to ")),
        "{}",
        written.tail()
    );
    std::fs::remove_file(&file).unwrap();
    let rule = allow(&provider);
    let ca = tls_file("ca.pem");
    let messages = provider.url("/v1/messages");
    let settings = format!(
        "get={} post={messages},{messages},{messages},{messages} field=x-api-key:device-own \
         every={EVERY_MS}",
        provider.url("/v1/other"),
    );
    let extra = [
        "--way-out",
        "loopback",
        "--roots",
        ca.to_str().unwrap(),
        "--allow",
        &rule,
    ];
    let mut b = probe(&dir, &extra, &settings);
    let process = process_text(&b, &extra);
    // A path the rule does not name: refused by the node, never sent.
    let other = b.expect(STEP, "the get", |l| l.starts_with("host p0 probe-get "));
    assert_eq!(
        field(&other, "status"),
        Some("403"),
        "{other}\n{}",
        b.tail()
    );
    // The first post: the first key on, the device's own dropped.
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
    assert_eq!(field(&line, "secret"), Some("provider"), "{line}");
    assert_eq!(field(&line, "dropped"), Some("x-api-key"), "{line}");
    // The key changed while the box runs, from standard input: on the next request.
    let (changed, code) = secret(&dir, "provider", "-", Some(SECOND));
    assert_eq!(code, Some(0), "{}", changed.tail());
    let second = post(&mut b, 1, Duration::from_secs(30));
    assert_eq!(
        field(&second, "status"),
        Some("200"),
        "{second}\n{}",
        b.tail()
    );
    // Removed: refused in words.
    let (removed, code) = secret(&dir, "provider", "--remove", None);
    assert_eq!(code, Some(0), "{}", removed.tail());
    assert!(
        removed
            .seen
            .iter()
            .any(|l| l.starts_with("secret provider removed")),
        "{}",
        removed.tail()
    );
    let third = post(&mut b, 2, Duration::from_secs(30));
    assert_eq!(field(&third, "status"), Some("403"), "{third}");
    assert_eq!(
        field(&third, "refused"),
        Some("this_box_holds_no_secret_provider"),
        "{third}"
    );
    let (again, code) = secret(&dir, "provider", "--remove", None);
    assert_eq!(code, Some(1), "{}", again.tail());
    assert!(
        again
            .seen
            .iter()
            .any(|l| l.contains("this box holds no secret provider")),
        "{}",
        again.tail()
    );
    // The fourth in the hour: over the cap, with when to try again.
    let fourth = post(&mut b, 3, Duration::from_secs(30));
    assert_eq!(field(&fourth, "status"), Some("429"), "{fourth}");
    assert_eq!(
        field(&fourth, "refused"),
        Some("over_the_cap_of_3_an_hour"),
        "{fourth}"
    );
    b.expect(STEP, "the probe done", |l| {
        l.starts_with("host p0 probe-done")
    });
    // What the provider got: two posts, each with the key of its time, never the device's.
    let heads = provider.heads();
    assert_eq!(heads.len(), 2, "{heads:?}");
    for (head, key) in heads.iter().zip([FIRST, SECOND]) {
        assert!(
            head.starts_with("POST /v1/messages HTTP/1.1"),
            "{}",
            head.lines().next().unwrap_or_default()
        );
        assert_eq!(header(head, "x-api-key"), [key], "the key of its time");
        assert!(!head.contains("device-own"), "the device's own reached it");
    }
    assert!(b.stop(STEP));

    // The search: every line printed, every file but the secret's, the compile cache's new files,
    // the box's command line and environment.
    let needles = needles();
    assert!(
        holds(FIRST.as_bytes(), &needles) && holds(heads[1].as_bytes(), &needles),
        "the search finds what is there"
    );
    let mut lines = 0;
    for p in [&written, &changed, &removed, &again, &b] {
        for line in &p.seen {
            assert!(
                !holds(line.as_bytes(), &needles),
                "{} printed a key: {line}",
                p.name
            );
            lines += 1;
        }
    }
    let mut files = Vec::new();
    list(&root, &mut files);
    let cache = PathBuf::from(common::compile_cache());
    let mut cached = Vec::new();
    if cache.is_dir() {
        list(&cache, &mut cached);
    }
    files.extend(cached.into_iter().filter(|f| {
        std::fs::metadata(f)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t >= began)
    }));
    for f in &files {
        let held = std::fs::read(f).unwrap();
        assert!(!holds(&held, &needles), "{} holds a key", f.display());
    }
    assert!(
        !holds(&process, &needles),
        "the box's command line or environment holds a key"
    );
    eprintln!(
        "no key in {lines} lines printed, {} files, or the box's command line and environment",
        files.len()
    );
}

#[test]
fn under_way_out_none_the_device_is_told_502() {
    let provider = Provider::start();
    let root = fresh("one-key-none");
    let dir = root.join("box");
    std::fs::create_dir_all(&dir).unwrap();
    let (written, code) = secret(&dir, "provider", "-", Some(FIRST));
    assert_eq!(code, Some(0), "{}", written.tail());
    let rule = allow(&provider);
    let ca = tls_file("ca.pem");
    let mut b = probe(
        &dir,
        &[
            "--way-out",
            "none",
            "--roots",
            ca.to_str().unwrap(),
            "--allow",
            &rule,
        ],
        &format!("post={}", provider.url("/v1/messages")),
    );
    let got = post(&mut b, 0, Duration::from_secs(60));
    assert_eq!(field(&got, "status"), Some("502"), "{got}\n{}", b.tail());
    let refused = b.expect(STEP, "the uplink's refusal", |l| {
        l.starts_with("host r0 uplink-refused")
    });
    assert_eq!(field(&refused, "reason"), Some("host-denied"), "{refused}");
    assert!(provider.heads().is_empty(), "nothing reached the host");
    assert!(b.stop(STEP));
}

#[test]
fn an_allow_that_is_no_rule_is_refused_naming_its_field() {
    let dir = fresh("one-key-allow").join("box");
    let mut b = Host::start(
        1,
        &dir,
        0,
        &[],
        &[
            "--allow",
            "from=169.254.1.2 to=https://provider.example/v1/messages secret=provider \
             header=x-api-key cap=3",
        ],
    );
    assert_eq!(b.exited(BOOT), Some(1), "{}", b.tail());
    assert!(
        b.seen
            .iter()
            .any(|l| l.starts_with("stderr brambled: --allow") && l.contains("methods")),
        "{}",
        b.tail()
    );
}

#[cfg(unix)]
#[test]
fn a_key_others_can_read_is_refused_in_words() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = fresh("one-key-mode");
    let dir = root.join("box");
    std::fs::create_dir_all(&dir).unwrap();
    // A key file others can read: not taken.
    let file = root.join("provider-key");
    std::fs::write(&file, format!("{FIRST}\n")).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    let shown = file.display().to_string();
    let (tool, code) = secret(&dir, "provider", &shown, None);
    assert_eq!(code, Some(1), "{}", tool.tail());
    assert!(
        tool.seen
            .iter()
            .any(|l| l.contains("readable by others") && l.contains(&format!("chmod 600 {shown}"))),
        "{}",
        tool.tail()
    );
    assert!(!dir.join("secrets").join("provider").exists());
    // A secret in the box's directory others can read: the box does not start.
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    let (tool, code) = secret(&dir, "provider", &shown, None);
    assert_eq!(code, Some(0), "{}", tool.tail());
    let held = dir.join("secrets").join("provider");
    assert_eq!(
        std::fs::metadata(&held).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        std::fs::metadata(dir.join("secrets"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    std::fs::set_permissions(&held, std::fs::Permissions::from_mode(0o640)).unwrap();
    let mut b = Host::start(1, &dir, 0, &[], &[]);
    assert_eq!(b.exited(BOOT), Some(1), "{}", b.tail());
    let at = held.display().to_string();
    assert!(
        b.seen
            .iter()
            .any(|l| l.contains("a secret others can read")
                && l.contains(&format!("chmod 600 {at}"))),
        "{}",
        b.tail()
    );
}
