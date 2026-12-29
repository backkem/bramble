//! A box's workbench (decision 0096, `--workbench`): the general device with the terminal's root
//! filesystem, one box on this machine. Its page opens at the loopback's port by its name, for who shows what the box's key
//! makes and nobody else (decision 0127); another site's page and any other name are refused; what is typed comes
//! back on the screen; pages that come and go give their places back; what it asks of the LAN or the machine is refused in the access core's words and
//! nothing is sent; and killed or stopped, the box comes back with the workbench's home, the second time from one file
//! that is all of the workbench (decision 0119); a workbench that fails leaves the
//! box running and its home on the disk. And devices beside it
//! (section 5, `--beside`): one the workbench asks by its name, which reaches nobody itself and whose
//! files last up to the bound its settings state, and one whose program ends, which stops nothing else; the first
//! again as one file that is installed (decision 0117), which starts again by itself when it computes without end.
//! And an app put on the box from the workbench (decision 0104).

mod common;

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bramble_access::hook::PageKey;

use common::{BOOT, Host, STEP, booted_id, components, enter, field, free_port, fresh, list};

/// What runs: the terminal's shell, its home kept.
const SETTINGS: &str = "bramble-workbench 1\n\
    image rootfs.tar\n\
    hostname bench\n\
    keep /var/me\n\
    env TERM=xterm\n\
    env PATH=/bin\n\
    option --quantum\n\
    option 1000000000000\n\
    option --dns-stub\n\
    option 127.0.0.53\n\
    run /bin/sh\n";

/// The owner's directory: the device, its settings, and the terminal's image as `xtask build` packed
/// it.
fn bench(root: &Path) -> PathBuf {
    device(root, "bench", "workbench.wasm", SETTINGS)
}

/// Such a directory, `name`, its component in the file `component`.
fn device(root: &Path, name: &str, component: &str, settings: &str) -> PathBuf {
    let dir = root.join(name);
    let files = dir.join("files");
    std::fs::create_dir_all(&files).expect("the files' directory");
    let device = components().join("node-bramble-workbench.wasm");
    std::fs::copy(&device, dir.join(component)).expect("`cargo run -p xtask -- build` first");
    let image = components().join("../wasmshim-images/terminal.tar");
    std::fs::copy(&image, files.join("rootfs.tar"))
        .expect("`cargo run -p xtask -- build` first, with the terminal's image");
    std::fs::write(files.join("settings"), settings).expect("the settings");
    dir
}

/// The box, and the port its page is at.
fn start(dir: &Path, bench: &Path, beside: &[&str]) -> (Host, u16) {
    let bench = bench.to_str().expect("a path in UTF-8");
    let mut more = vec!["--localhost", "0", "--way-out", "any", "--workbench", bench];
    more.extend(beside.iter().flat_map(|b| ["--beside", b]));
    let mut host = Host::start(1, dir, free_port(), &[], &more);
    let open = host.expect(BOOT, "the port", |l| {
        l.contains(" uplink-forward-listening ") && l.contains("listen=127.0.0.1:")
    });
    let at: SocketAddr = field(&open, "listen")
        .and_then(|a| a.parse().ok())
        .expect("listen=");
    KEYS.lock().unwrap().insert(at.port(), key(dir).text());
    (host, at.port())
}

/// What opens the workbench of the box at a port.
static KEYS: Mutex<BTreeMap<u16, String>> = Mutex::new(BTreeMap::new());

/// The field that a program of the owner's shows it by, for a request to this host.
fn shows(port: u16, host: &str) -> String {
    match host.starts_with("workbench.localhost:") {
        true => format!("Authorization: Bearer {}\r\n", KEYS.lock().unwrap()[&port]),
        false => String::new(),
    }
}

/// The key of the box in this directory.
fn key(dir: &Path) -> PageKey {
    let text = std::fs::read_to_string(dir.join("workbench-key")).expect("the box's file");
    PageKey::decode(text.lines().next().expect("a line")).expect("a key")
}

fn connect(port: u16) -> TcpStream {
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let s = TcpStream::connect_timeout(&at, STEP).expect("the port is open");
    s.set_read_timeout(Some(STEP)).expect("a timeout");
    s
}

/// One request, its fields after `Host` as given, and what opens the workbench if it is to that: the whole answer.
fn ask(port: u16, method: &str, path: &str, host: &str, more: &str, body: &str) -> String {
    let shows = shows(port, host);
    asks(port, method, path, host, &format!("{shows}{more}"), body)
}

/// The same, showing nothing.
fn asks(port: u16, method: &str, path: &str, host: &str, more: &str, body: &str) -> String {
    let mut s = connect(port);
    let length = body.len();
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\
         Content-Length: {length}\r\n{more}\r\n{body}"
    )
    .expect("asked");
    let mut got = Vec::new();
    let _ = s.read_to_end(&mut got);
    String::from_utf8_lossy(&got).into_owned()
}

/// Types `line`, once the workbench is ready to take it, and waits until the screen says `want`.
fn shell(port: u16, line: &str, want: &str) {
    let host = format!("workbench.localhost:{port}");
    let until = Instant::now() + BOOT;
    loop {
        let typed = ask(port, "POST", "/keys", &host, "", &format!("{line}\n"));
        if typed.starts_with("HTTP/1.1 204") {
            break;
        }
        // The page says that it comes, and asks again by itself.
        assert!(
            typed.contains("\r\nRefresh: ") && Instant::now() < until,
            "{typed}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    let mut screen = connect(port);
    let shows = shows(port, &host);
    write!(
        screen,
        "GET /screen HTTP/1.1\r\nHost: {host}\r\n{shows}\r\n"
    )
    .expect("asked");
    let mut got = Vec::new();
    let mut piece = [0u8; 4096];
    while !String::from_utf8_lossy(&got).contains(want) {
        // A quiet screen is no end of it.
        let n = match screen.read(&mut piece) {
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => usize::MAX,
            n => n.unwrap_or(0),
        };
        if n <= piece.len() {
            got.extend_from_slice(&piece[..n]);
        }
        assert!(
            n > 0 && Instant::now() < until,
            "no {want:?} after {line:?}: {}",
            String::from_utf8_lossy(&got)
        );
    }
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    u64::try_from(now.expect("a clock").as_millis()).expect("a time")
}

/// Nobody else at this machine: every path refused to who shows nothing, a wrong thing, an old one or one that was used; the address that
/// `ctl` prints lets a browser in once, whose cookie opens it from then on, and not for a page of another site. Gives back the cookie.
fn opens_to_its_owner_alone(dir: &Path, port: u16) -> String {
    let here = format!("workbench.localhost:{port}");
    let html = "Accept: text/html\r\n";
    let key = key(dir);
    let every = [
        ("GET", "/"),
        ("GET", "/?view"),
        ("GET", "/screen"),
        ("POST", "/keys"),
        ("POST", "/size"),
        ("GET", "/hears"),
        ("POST", "/hears/1"),
        ("GET", "/apps/lab-board.wasm"),
        ("GET", "/workbench.js"),
        ("PUT", "/anything"),
    ];
    let wrong = [
        String::new(),
        format!("Authorization: Bearer {}\r\n", "0".repeat(64)),
        format!("Cookie: bramble-00000000={}\r\n", "0".repeat(64)),
    ];
    for (method, path) in every {
        for no in &wrong {
            let no = asks(port, method, path, &here, no, "");
            assert!(
                no.starts_with("HTTP/1.1 403") && no.contains("workbench address"),
                "{path}: {no}"
            );
        }
    }
    for old in [now() - 601_000, now() + 60_000] {
        let no = asks(port, "GET", &key.address("/", old), &here, html, "");
        assert!(
            no.starts_with("HTTP/1.1 403") && no.contains("text/html"),
            "{no}"
        );
    }

    let said = Command::new(env!("CARGO_BIN_EXE_brambled"))
        .arg("ctl")
        .arg(dir)
        .args(["workbench", "address"])
        .output()
        .expect("brambled ctl");
    let said = String::from_utf8(said.stdout).expect("text");
    let path = said.trim().strip_prefix(&format!("http://{here}"));
    let path = path.unwrap_or_else(|| panic!("{said}"));
    assert!(!said.contains(&key.text()), "it holds no key");
    let entry = asks(port, "GET", path, &here, html, "");
    assert!(
        entry.starts_with("HTTP/1.1 200") && !entry.contains("workbench.js"),
        "{entry}"
    );
    assert!(entry.contains("\r\nRefresh: 0; url=/\r\n"), "{entry}");
    let cookie = entry.split_once("\r\nSet-Cookie: ").expect("a cookie").1;
    let cookie = cookie.split_once(';').expect("its rules").0.to_owned();
    let again = asks(port, "GET", path, &here, html, "");
    assert!(again.starts_with("HTTP/1.1 403"), "{again}");

    let with = format!("Cookie: other=1; {cookie}\r\n");
    let page = asks(port, "GET", "/", &here, &with, "");
    assert!(
        page.starts_with("HTTP/1.1 200") && page.contains("workbench.js"),
        "{page}"
    );
    let cross = format!("{with}Sec-Fetch-Site: cross-site\r\nSec-Fetch-Mode: no-cors\r\n");
    let no = asks(port, "GET", "/screen", &here, &cross, "");
    assert!(no.starts_with("HTTP/1.1 403"), "{no}");
    cookie
}

#[test]
fn a_workbench_has_a_page_a_way_out_and_a_home_that_lasts() {
    let root = fresh("workbench");
    let (dir, bench) = (root.join("box1"), bench(&root));
    let (mut host, port) = start(&dir, &bench, &[]);
    let id = booted_id(&mut host);
    enter(&mut host, &id);
    // Made beside a box that already answered.
    host.expect(BOOT, "it is made ready", |l| {
        l.starts_with("host making component=workbench ready")
    });

    // The page, by the device's name alone.
    let here = format!("workbench.localhost:{port}");
    let until = Instant::now() + BOOT;
    loop {
        let page = ask(port, "GET", "/", &here, "", "");
        if page.starts_with("HTTP/1.1 200") && page.contains("workbench.js") {
            break;
        }
        assert!(Instant::now() < until, "{page}");
        std::thread::sleep(Duration::from_millis(250));
    }
    let shown = shows(port, &here);
    for (name, status) in [("127.0.0.1", "421"), ("localhost", "404"), ("[::1]", "421")] {
        let no = asks(port, "GET", "/", &format!("{name}:{port}"), &shown, "");
        assert!(
            no.starts_with(&format!("HTTP/1.1 {status}")),
            "{name}: {no}"
        );
    }
    let cookie = opens_to_its_owner_alone(&dir, port);
    for (path, method) in [("/keys", "POST"), ("/screen", "GET")] {
        for other in [
            "Origin: https://elsewhere.example",
            "Sec-Fetch-Site: cross-site",
        ] {
            let no = ask(port, method, path, &here, &format!("{other}\r\n"), "");
            assert!(no.starts_with("HTTP/1.1 403"), "{path} {other}: {no}");
        }
    }
    let no = ask(port, "GET", "/screen", "elsewhere.example", "", "");
    assert!(no.starts_with("HTTP/1.1 421"), "{no}");

    // Typed in two halves, so that the line typed is not taken for what it prints. What it prints may
    // follow the shell's prompt: a line typed before the shell runs is there first.
    shell(port, "echo he''ard", "heard");

    // Pages that come and go while the screen stands still, more than may be open at once: each gives its place back.
    for n in 0..100 {
        let mut screen = connect(port);
        write!(
            screen,
            "GET /screen HTTP/1.1\r\nHost: {here}\r\n{shown}\r\n"
        )
        .expect("asked");
        let mut head = [0; 12];
        screen.read_exact(&mut head).expect("an answer");
        let head = String::from_utf8_lossy(&head);
        assert_eq!(head, "HTTP/1.1 200", "page {n}");
    }
    shell(port, "echo st''ill", "still");

    // The LAN, the machine by its loopback's stand-in and the box's own segment: refused, in words.
    for (to, kind) in [
        ("192.168.77.1", "a private address"),
        ("100.64.0.1", "a shared address"),
        ("198.51.100.1", "a documentation address"),
        ("[fd00::1]", "a unique local address"),
    ] {
        let from = host.mark();
        shell(
            port,
            &format!("curl -gsS http://{to}/; echo tri''ed"),
            "tried",
        );
        let line = host.expect_after(from, STEP, "the refusal", |l| {
            l.starts_with("tunnel-out ") && l.contains("refused=")
        });
        let line = line.replace("\\x20", " ");
        assert!(line.contains(kind), "{to}: {line}");
    }

    // Shut by its owner while it runs, it may connect to nothing, and its page stays; opened, as before; and
    // shut from the start.
    let store = "curl -sS --max-time 9 http://box:8080/_apps; echo ask''ed";
    let say = |host: &mut Host, line: &str, out: &str| {
        let from = host.mark();
        host.send(line);
        host.expect_after(from, STEP, out, |l| {
            l.starts_with("reply command=workbench ") && l.ends_with(out)
        });
    };
    say(&mut host, "workbench", "out=open");
    shell(port, store, "made=0/20");
    say(&mut host, "workbench shut", "out=shut");
    for to in ["http://box:8080/_apps", "http://8.8.8.8/"] {
        let from = host.mark();
        shell(
            port,
            &format!("curl -sS --max-time 9 {to}; echo tri''ed-shut"),
            "tried-shut",
        );
        let line = host.expect_after(from, STEP, "the refusal", |l| {
            l.starts_with("access no point=connect-out ")
        });
        assert!(line.contains("resource=system/"), "{to}: {line}");
    }
    say(&mut host, "workbench open", "out=open");
    shell(port, &format!("clear; {store}"), "made=0/20");

    // Killed once the home was looked at, and back.
    shell(
        port,
        "mkdir -p /var/me; echo ke''pt > /var/me/note; echo do''ne",
        "done",
    );
    std::thread::sleep(Duration::from_secs(5));
    // What opens it is in no line, and in no file but its own.
    let secrets = [
        key(&dir).text(),
        cookie.rsplit('=').next().unwrap().to_owned(),
    ];
    let before = host.mark();
    let mut files = Vec::new();
    list(&root, &mut files);
    for secret in &secrets {
        let said = host.wait_after(0, Duration::ZERO, |l| l.contains(secret));
        assert!(said.is_none(), "of {before} lines one has it");
    }
    for file in files {
        let bytes = std::fs::read(&file).unwrap_or_default();
        let has = |s: &String| bytes.windows(s.len()).any(|w| w == s.as_bytes());
        let its = file.ends_with("workbench-key");
        assert!(its || !secrets.iter().any(has), "{}", file.display());
    }
    let before = key(&dir).address("/", now());
    host.kill();
    let bench = one_file(&root, &bench);
    let (mut host, port) = start(&dir, &bench, &[]);
    host.expect(BOOT, "what the file says of itself", |l| {
        l == "host workbench name=lines version=\"7\""
    });
    shell(port, "cat /var/me/note; echo re''ad", "kept\r\nread");
    // A browser that was let in still is; an address made before the box was there is not good after.
    let here = format!("workbench.localhost:{port}");
    let page = asks(
        port,
        "GET",
        "/",
        &here,
        &format!("Cookie: {cookie}\r\n"),
        "",
    );
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    let no = asks(port, "GET", &before, &here, "", "");
    assert!(no.starts_with("HTTP/1.1 403"), "{no}");

    // Stopped the instant it was written: the stop saves it first.
    let write =
        "head -c 50000000 /dev/zero > /var/me/large; echo la''st > /var/me/late; echo wri''tten";
    shell(port, write, "written");
    let before = host.mark();
    assert!(host.stop(BOOT), "stopped");
    host.expect_after(before, STEP, "the home saved", |l| {
        l.contains(" home-saved")
    });
    let (mut host, port) = start(&dir, &bench, &[]);
    let read = "cat /var/me/late; wc -c /var/me/large; echo re''ad";
    shell(port, read, "last\r\n50000000 /var/me/large\r\nread");
    assert!(host.stop(BOOT), "stopped");
}

/// A workbench the host ends (here for computing past every bound in one go) takes nothing else with
/// it: the box runs on, its node says on the page what happened and that the home is there, a stop does
/// not wait for it, and it is.
#[test]
fn a_workbench_that_fails_leaves_the_box_and_its_home() {
    let root = fresh("workbench-fails");
    let dir = root.join("box1");
    let endless = SETTINGS.replace("run ", "option --quantum\noption 1000000000000\nrun ");
    let endless = device(&root, "endless", "workbench.wasm", &endless);
    let (mut host, port) = start(&dir, &endless, &[]);
    let id = booted_id(&mut host);
    enter(&mut host, &id);
    shell(
        port,
        "mkdir -p /var/me; echo ke''pt > /var/me/note; echo do''ne",
        "done",
    );
    std::thread::sleep(Duration::from_secs(5));

    let here = format!("workbench.localhost:{port}");
    // Taken, or cut off by what it starts: the shell may loop before the device answers.
    let typed = ask(port, "POST", "/keys", &here, "", "while :; do :; done\n");
    let cut = typed.starts_with("HTTP/1.1 504") && typed.contains("still on the box's disk");
    assert!(cut || typed.starts_with("HTTP/1.1 204"), "{typed}");
    host.expect(BOOT, "the workbench's end", |l| {
        l.contains("device-crashed ") && l.starts_with("host w0 ")
    });
    let page = ask(port, "GET", "/", &here, "", "");
    assert!(page.starts_with("HTTP/1.1 502"), "{page}");
    assert!(page.contains("still on the box's disk"), "{page}");
    assert!(host.stop(STEP), "the box ran on, and stops");

    let (mut host, port) = start(&dir, &bench(&root), &[]);
    shell(port, "cat /var/me/note; echo re''ad", "kept\r\nread");
    assert!(host.stop(BOOT), "stopped");
}

/// What the device beside the workbench runs: adds a line and a file larger than what lasts of it, and
/// then answers each connection with its lines, once it has tried to reach what it may not. Asked for `end` it computes
/// without one, and in one go, which the box does not let it.
const LAB: &str = "bramble-workbench 1\n\
    image rootfs.tar\n\
    hostname lab\n\
    keep /var/lab\n\
    keep-most 1\n\
    env PATH=/bin\n\
    option --quantum\n\
    option 1000000000000\n\
    run /bin/sh\n\
    arg -c\n\
    arg ls /var/lab > /was; mkdir -p /var/lab; \
        head -c 2000000 /dev/zero > /var/lab/large; sleep 1; echo star''ted >> /var/lab/lines; \
        exec nc -L -p 8080 /bin/sh -c 'case $(head -n 1) in *end*) while :; do :; done ;; esac; \
        for u in 8.8.8.8 169.254.1.6; do curl -sS -m 9 http://$u/ 2> /dev/null; done; \
        echo HTTP/1.0 200 OK; echo; echo was $(cat /was); cat /var/lab/lines'\n";

#[test]
fn a_device_beside_the_workbench_is_the_workbenchs_alone() {
    let root = fresh("workbench-beside");
    let (dir, bench) = (root.join("box1"), bench(&root));
    let lab = device(&root, "lab", "device.wasm", LAB);
    let short =
        "bramble-workbench 1\nimage rootfs.tar\nrun /bin/sh\narg -c\narg echo no''thing to do\n";
    let short = device(&root, "short", "device.wasm", short);
    let given = |name: &str, dir: &Path| format!("{name}={}", dir.display());
    let (lab, short) = (given("lab", &lab), given("short", &short));

    // Without its port no box starts, and the words say which file is wrong.
    let args = |beside: &str| {
        let args = [
            "--box",
            "1",
            "--dir",
            dir.to_str().expect("a path"),
            "--way-out",
            "any",
            "--localhost",
            "0",
            "--workbench",
            bench.to_str().expect("a path"),
            "--beside",
            beside,
        ];
        args.map(Into::into)
    };
    let mut refused = Host::spawn("refused", &args(&lab));
    refused.expect(STEP, "why it does not start", |l| {
        l.contains("--beside lab=") && l.contains("`port` holds no port's number")
    });
    assert_ne!(refused.exited(STEP), Some(0));
    for name in ["lab", "short"] {
        std::fs::write(root.join(name).join("port"), "8080\n").expect("the port");
    }

    let (mut host, port) = start(&dir, &bench, &[&lab, &short]);
    let from = host.mark();
    let id = booted_id(&mut host);
    enter(&mut host, &id);

    // The workbench asks it by its name; at another port there is nobody to ask.
    let ask = "for i in 1 2 3 4 5 6 7 8 9; do curl -sS -m 9 http://lab:8080/ && break; sleep 1; done; echo as''ked";
    shell(port, ask, "started\r\nasked");
    let before = host.mark();
    shell(port, "curl -sS http://lab/; echo tri''ed", "tried");
    let line = host.expect_after(before, STEP, "the refusal", |l| {
        l.starts_with("tunnel-out ") && l.contains("target=169.254.1.16:80 ")
    });
    assert!(line.contains("a\\x20link-local\\x20address"), "{line}");

    // It reaches nobody itself, and the core says why.
    for (to, kind) in [
        ("8.8.8.8:80", "no grant lets it"),
        ("169.254.1.6:80", "a link-local address"),
    ] {
        let line = host.expect_after(from, STEP, "the refusal", |l| {
            l.starts_with("tunnel-out ")
                && l.contains("device=169.254.1.16 ")
                && l.contains(&format!("target={to} "))
        });
        let line = line.replace("\\x20", " ");
        assert!(
            line.contains("refused=") && line.contains(kind),
            "{to}: {line}"
        );
    }

    // The other's program ended: said with its last words, and nothing else stopped.
    let line = host.expect_after(from, BOOT, "the end of its program", |l| {
        l.contains("workbench-ended ") && l.contains("nothing")
    });
    assert!(line.contains("status 0"), "{line}");

    // Killed once its files were looked at, and back: its small file is there, the large one is not,
    // which is past what its settings let last.
    std::thread::sleep(Duration::from_secs(5));
    host.kill();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |p: &Path| p.metadata().expect("there").permissions().mode() & 0o777;
        let disk = dir.join("beside-lab");
        assert_eq!(mode(&disk), 0o700);
        for file in std::fs::read_dir(&disk).expect("its disk").flatten() {
            assert_eq!(mode(&file.path()) & 0o077, 0, "{:?}", file.path());
        }
    }
    // The same device as one file that says what it is (decision 0117), installed: it needs no flag, finds what it
    // kept, and the workbench knows what it says of itself.
    let ctl = |args: &[&str]| {
        let tool = std::process::Command::new(env!("CARGO_BIN_EXE_brambled"))
            .args(["ctl", dir.to_str().expect("a path"), "devenv"])
            .args(args)
            .output()
            .expect("the tool");
        let said = [tool.stdout, tool.stderr].concat();
        (
            tool.status.success(),
            String::from_utf8_lossy(&said).into_owned(),
        )
    };
    assert!(ctl(&[]).1.contains("none is installed"));
    let file = devenv(&root, &root.join("lab"));
    let (added, said) = ctl(&["add", file.to_str().expect("a path")]);
    assert!(added && said.contains("lab 7: Tries things"), "{said}");
    assert!(said.contains("next start"), "{said}");
    std::fs::remove_file(&file).expect("a copy is kept");
    let wrong = ctl(&[
        "add",
        bench.join("workbench.wasm").to_str().expect("a path"),
    ]);
    assert!(!wrong.0 && wrong.1.contains("no development environment"));

    let (mut host, port) = start(&dir, &bench, &[&short]);
    shell(port, ask, "was lines\r\nstarted\r\nstarted\r\nasked");
    let read = "cat /etc/devenv/lab; echo re''ad";
    shell(port, read, "mark lab.json\r\n");

    // One that computes without end in one go is stopped, whoever waits for it is told, and it is started again by
    // itself, with what it kept once that was looked at.
    std::thread::sleep(Duration::from_secs(5));
    let from = host.mark();
    shell(
        port,
        "curl -sS -m 90 http://lab:8080/end; echo cu''t $?",
        "cut ",
    );
    let again = host.expect_after(from, BOOT, "it starts again", |l| {
        l.starts_with("host ") && l.contains(" starts-again in=1s")
    });
    assert!(!again.starts_with("host w0 "), "{again}");
    shell(port, ask, "started\r\nstarted\r\nstarted\r\nasked");
    assert!(host.stop(STEP), "stopped");

    assert!(ctl(&["remove", "lab"]).0 && !ctl(&["remove", "lab"]).0);
    assert!(ctl(&[]).1.contains("none is installed"));
}

/// The workbench in `from` as one file (decision 0119).
fn one_file(root: &Path, from: &Path) -> PathBuf {
    let says = "bramble-workbench 1\nname lines\nabout A shell\nversion 7\n";
    let says = bramble_devenv::Workbench::parse(says).expect("a description");
    let says = bramble_devenv::workbench_description(&says).expect("its section");
    with_files(root, from, "workbench.wasm", &says)
}

/// The device in `from` as one file, with what it says of itself.
fn devenv(root: &Path, from: &Path) -> PathBuf {
    let says = "bramble-devenv 1\nname lab\nabout Tries things\nversion 7\nat 8080\nmark lab.json\n\
        verb check a\nverb test b\nverb build c\nguide app d\n";
    let says = bramble_devenv::Devenv::parse(says).expect("a description");
    let says = bramble_devenv::description(&says).expect("its section");
    with_files(root, from, "device.wasm", &says)
}

/// `component` in `from`, then the section `says`, then its files.
fn with_files(root: &Path, from: &Path, component: &str, says: &[u8]) -> PathBuf {
    let mut all = std::fs::read(from.join(component)).expect("the component");
    all.extend(says);
    for name in ["rootfs.tar", "settings"] {
        let bytes = std::fs::read(from.join("files").join(name)).expect("a file");
        let head = bramble_devenv::file_head(name, bytes.len() as u64);
        all.extend(head.expect("its section"));
        all.extend(bytes);
    }
    let file = root.join("download.wasm");
    std::fs::write(&file, all).expect("the file");
    file
}

/// `entry` (a file's name and bytes) before what the tar `image` holds.
fn with_file(image: &[u8], (name, bytes): (&str, &[u8])) -> Vec<u8> {
    let mut head = [0u8; 512];
    let mut put =
        |at: usize, text: &str| head[at..at + text.len()].copy_from_slice(text.as_bytes());
    put(0, name);
    for (at, text) in [(100, "0000644"), (108, "0000000"), (116, "0000000")] {
        put(at, text);
    }
    put(124, &format!("{:011o}", bytes.len()));
    put(136, "00000000000");
    put(148, "        ");
    put(156, "0");
    put(257, "ustar\0");
    put(263, "00");
    let sum: u32 = head.iter().map(|b| u32::from(*b)).sum();
    head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    let mut all = [&head[..], bytes].concat();
    all.resize(all.len().next_multiple_of(512), 0);
    all.extend_from_slice(image);
    all
}

/// What the workbench asks to have applied: the app `name` of `image`.
fn asked(name: &str, image: &str) -> String {
    format!(
        r#"{{"apiVersion": "apps/v1", "kind": "Deployment",
"metadata": {{"name": "{name}", "labels": {{"app": "{name}"}}}},
"spec": {{"replicas": 1, "selector": {{"matchLabels": {{"app": "{name}"}}}}, "template": {{
"metadata": {{"labels": {{"app": "{name}"}}}},
"spec": {{"containers": [{{"name": "{name}", "image": "{image}", "ports": [{{"containerPort": 8080}}]}}]}}}}}}}}"#
    )
}

/// The workbench puts an app on its box (decision 0104): the noticeboard as a file on the bench, brought
/// and applied through the node with no key, opened in the machine's browser at its name; a version that
/// cannot start, told why, while the first goes on answering; what is not its own refused; its file
/// taken out by a link, byte for byte (decision 0109); removed.
#[test]
fn an_app_is_deployed_from_the_workbench() {
    let root = fresh("workbench-deploys");
    let (dir, bench) = (root.join("box1"), bench(&root));
    let app = std::fs::read(components().join("node-bramble-app-noticeboard.wasm"))
        .expect("`cargo run -p xtask -- build` first");
    let hash = |bytes: &[u8]| -> String {
        let hash = <sha2::Sha256 as sha2::Digest>::digest(bytes);
        hash.iter().map(|b| format!("{b:02x}")).collect()
    };
    let (good, wrong) = (hash(&app), hash(b"no component"));
    let image = bench.join("files/rootfs.tar");
    let mut tar = std::fs::read(&image).expect("the image");
    for (name, bytes) in [
        ("app.wasm", &app[..]),
        ("wrong.wasm", b"no component"),
        (
            "app.json",
            asked("lab-board", &format!("sha256:{good}")).as_bytes(),
        ),
        (
            "wrong.json",
            asked("lab-board", &format!("sha256:{wrong}")).as_bytes(),
        ),
        (
            "other.json",
            asked("board", &format!("sha256:{good}")).as_bytes(),
        ),
    ] {
        tar = with_file(&tar, (name, bytes));
    }
    std::fs::write(&image, tar).expect("the image");
    let (mut host, port) = start(&dir, &bench, &[]);
    let id = booted_id(&mut host);
    enter(&mut host, &id);

    let put =
        |file: &str, path: &str| format!("curl -sS -T /{file} http://box:8080{path}; echo pu''t");
    let list = "curl -sS http://box:8080/_apps; echo lis''ted";
    shell(port, list, &format!("made=0/20 page-port={port}"));
    // Its hash is stated, as for any body over a chunk.
    let brought = format!(
        "curl -sS -o /dev/null -w 'sta''tus-%{{http_code}}\\n' -H x-amz-content-sha256:{good} \
         -T /app.wasm http://box:8080/_images/{good}"
    );
    shell(port, &brought, "status-200");
    shell(port, &put("app.json", "/_apps/lab-board"), "applied=yes");
    let name = format!("lab-board.localhost:{port}");
    let opens = |within: Duration| {
        let until = Instant::now() + within;
        loop {
            let page = ask(port, "GET", "/", &name, "", "");
            if page.starts_with("HTTP/1.1 200") {
                break;
            }
            assert!(Instant::now() < until, "{page}");
            std::thread::sleep(Duration::from_millis(250));
        }
    };
    opens(BOOT);
    shell(port, list, "name=lab-board ready=1");

    // Its file, by a link on the workbench's own page, for whoever sits at the machine and no page of
    // another site; no app, no file; and nothing else of the box by such a name.
    let bench_name = format!("workbench.localhost:{port}");
    let file = |name: &str, more: &str| {
        let mut s = connect(port);
        write!(
            s,
            "GET /apps/{name} HTTP/1.1\r\nHost: {bench_name}\r\nConnection: close\r\n{}{more}\r\n",
            shows(port, &bench_name)
        )
        .expect("asked");
        let mut got = Vec::new();
        let _ = s.read_to_end(&mut got);
        let head = got
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("a head");
        let body = got.split_off(head + 4);
        (String::from_utf8_lossy(&got).into_owned(), body)
    };
    let (head, body) = file("lab-board.wasm", "");
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    assert!(head.contains("filename=\"lab-board.wasm\""), "{head}");
    assert!(body == app, "{} bytes of {}", body.len(), app.len());
    let elsewhere = "Origin: http://example.com\r\nSec-Fetch-Site: cross-site\r\n";
    for (name, more, status) in [
        ("lab-board.wasm", elsewhere, "403"),
        ("lab-none.wasm", "", "404"),
        ("../settings.wasm", "", "404"),
    ] {
        let (head, _) = file(name, more);
        assert!(
            head.starts_with(&format!("HTTP/1.1 {status}")),
            "{name}: {head}"
        );
    }

    // A version that is no component: why is told, and the one before it answers.
    shell(
        port,
        &put("wrong.wasm", &format!("/_images/{wrong}")),
        "put",
    );
    shell(port, &put("wrong.json", "/_apps/lab-board"), "applied=yes");
    let status = "for i in 1 2 3 4 5 6 7 8 9; do curl -sS http://box:8080/_apps/lab-board | \
         grep -o cannot-run=y.s && break; sleep 3; done; curl -sS http://box:8080/_apps/lab-board; echo sa''id";
    shell(port, status, "why=image-refused:");
    opens(STEP);

    // Not its own, nor anything else of the store; and nobody else is let in where it is.
    shell(
        port,
        &put("other.json", "/_apps/board"),
        "starts\\x20with\\x20lab-",
    );
    shell(port, &put("app.json", "/photos/a"), "by its grant alone");
    let from = host.mark();
    shell(
        port,
        "curl -sS -X DELETE http://box:8080/_apps/lab-board; echo go''ne",
        "deleted=yes",
    );
    host.expect_after(from, STEP, "its end", |l| {
        l.starts_with("app-withdraw ") && l.contains("lab-board")
    });
    assert!(host.stop(STEP), "stopped");
}
