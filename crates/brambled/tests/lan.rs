//! Found on the LAN (decision 0054): three `brambled` processes on this machine, none given
//! another's address. Their hosts find each other by the hello on a multicast group on the
//! loopback interface, and their nodes find each other by mDNS over the tunnels. One box is entered
//! by the owner's admission, one stays in no mesh (`unclaimed`, in mDNS's word); a new box hears
//! both, the first with its mesh, dials neither,
//! and then joins the mesh with an invite and nothing else.

mod common;

use common::{BOOT, Host, STEP, booted_id, enter, field, free_port, fresh};

/// Starts box `n` with the hello on `port` (a port of this check's own, so that checks that run
/// at once do not meet) and no peer.
fn start(n: u8, dir: &std::path::Path, port: u16) -> Host {
    let hello = port.to_string();
    Host::start(n, dir, 0, &[], &["--hello", &hello])
}

#[test]
fn a_new_box_finds_an_unclaimed_box_and_a_mesh_and_joins_it() {
    let dir = fresh("lan");
    let port = free_port();

    let mut founder = start(1, &dir.join("one"), port);
    let mut unclaimed = start(2, &dir.join("two"), port);
    for b in [&mut founder, &mut unclaimed] {
        let ready = b.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
        assert!(
            field(&ready, "hello") == Some(&format!("127.0.0.1:{port}")),
            "{ready}"
        );
    }
    let one = booted_id(&mut founder);
    let two = booted_id(&mut unclaimed);
    let mesh = enter(&mut founder, &one);

    // The new box: its host hears the two others' hellos, its node hears the two boxes.
    let mut new = start(3, &dir.join("three"), port);
    new.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    let ready = std::time::Instant::now();
    let three = booted_id(&mut new);
    let heard = |node: &str, says: &str| {
        let (node, says) = (node.to_owned(), says.to_owned());
        move |l: &str| {
            l.starts_with("lan-found ")
                && field(l, "node") == Some(node.as_str())
                && field(l, "mesh") == Some(says.as_str())
        }
    };
    let found_mesh = new.expect(STEP, "the mesh heard", heard(&one, &mesh));
    assert_eq!(field(&found_mesh, "address"), Some("203.0.113.1:7000"));
    let found_unclaimed = new.expect(STEP, "the unclaimed box heard", heard(&two, "unclaimed"));
    eprintln!(
        "the new box heard both boxes {} ms after its host was ready",
        ready.elapsed().as_millis()
    );
    assert_eq!(field(&found_unclaimed, "address"), Some("203.0.113.2:7000"));
    let peers = new
        .seen
        .iter()
        .filter(|l| l.starts_with("host peer-heard "))
        .count();
    assert_eq!(peers, 2, "two hosts heard:\n{}", new.tail());
    // Shown, never dialed: the new box joins nothing yet.
    assert!(
        !new.seen.iter().any(|l| l.starts_with("link-up ")),
        "the new box linked before it was asked to join:\n{}",
        new.tail()
    );

    // The owner carries an invite, and nothing else.
    let from = founder.mark();
    founder.send("invite");
    let invite = founder.expect_after(from, STEP, "an invite", |l| {
        l.starts_with("reply command=invite") && field(l, "invite").is_some()
    });
    let invite = field(&invite, "invite").expect("invite=").to_owned();
    let asked = std::time::Instant::now();
    new.send(&format!("join {invite}"));
    let joined = new.expect(STEP, "joined", |l| l.starts_with("joined "));
    assert_eq!(field(&joined, "mesh"), Some(mesh.as_str()), "{joined}");
    eprintln!(
        "it joined {} ms after its join",
        asked.elapsed().as_millis()
    );
    founder.expect(STEP, "the new member", |l| {
        l.starts_with("member-added ") && field(l, "node") == Some(three.as_str())
    });

    // The unclaimed box heard the mesh too, and linked with nobody.
    unclaimed.expect(STEP, "the mesh heard", heard(&one, &mesh));
    unclaimed.mark();
    assert!(
        !unclaimed.seen.iter().any(|l| l.starts_with("link-up ")),
        "the unclaimed box linked:\n{}",
        unclaimed.tail()
    );
    for b in [&mut founder, &mut unclaimed, &mut new] {
        assert!(b.stop(STEP), "{} stops when told", b.name);
    }
}

/// The CPU time `pid` has used, in ms, as the operating system counts it (Windows: PowerShell's
/// `Get-Process`, whose resolution is 15.6 ms; elsewhere `ps`).
fn cpu_ms(pid: u32) -> f64 {
    let out = if cfg!(windows) {
        std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!("(Get-Process -Id {pid}).TotalProcessorTime.TotalMilliseconds"),
            ])
            .output()
    } else {
        std::process::Command::new("ps")
            .args(["-o", "time=", "-p", &pid.to_string()])
            .output()
    }
    .expect("asking for a process's CPU time");
    let text = String::from_utf8_lossy(&out.stdout)
        .trim()
        .replace(',', ".");
    if cfg!(windows) {
        return text.parse().expect("milliseconds");
    }
    // [[dd-]hh:]mm:ss
    text.split([':', '-']).fold(0.0, |acc, part| {
        acc * 60.0 + part.parse::<f64>().unwrap_or(0.0)
    }) * 1000.0
}

/// Two boxes, one entered by the owner's admission and the other joined, then at rest for a minute: each process's CPU
/// time and the host's counts, printed. `found`: by the hello and mDNS; otherwise each given the
/// other (`--peer`, `--dial`), with the hello and discovery off, as decision 0053's boxes.
fn at_rest(found: bool) {
    let dir = fresh(if found {
        "lan-rest-found"
    } else {
        "lan-rest-given"
    });
    let hello = free_port().to_string();
    let ports = [free_port(), free_port()];
    let spawn = |n: u8| {
        let i = usize::from(n) - 1;
        let other = 3 - n;
        let args: Vec<String> = if found {
            vec!["--hello".into(), hello.clone()]
        } else {
            vec![
                "--discovery".into(),
                "off".into(),
                "--dial".into(),
                format!("203.0.113.{other}:7000"),
            ]
        };
        let peers: Vec<u16> = if found { vec![] } else { vec![ports[1 - i]] };
        let listen = if found { 0 } else { ports[i] };
        let extra: Vec<&str> = args.iter().map(String::as_str).collect();
        Host::start(n, &dir.join(n.to_string()), listen, &peers, &extra)
    };
    let mut a = spawn(1);
    let mut b = spawn(2);
    for h in [&mut a, &mut b] {
        h.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    }
    let id = booted_id(&mut a);
    booted_id(&mut b);
    enter(&mut a, &id);
    a.send("invite");
    let invite = a.expect(STEP, "an invite", |l| {
        l.starts_with("reply command=invite") && field(l, "invite").is_some()
    });
    b.send(&format!(
        "join {}",
        field(&invite, "invite").expect("invite=")
    ));
    b.expect(STEP, "joined", |l| l.starts_with("joined "));
    std::thread::sleep(std::time::Duration::from_secs(5));
    let rest = std::time::Duration::from_secs(60);
    let stats = |hosts: [&mut Host; 2]| -> Vec<String> {
        hosts
            .into_iter()
            .map(|h| {
                let from = h.mark();
                h.send("host stats");
                h.expect_after(from, STEP, "stats", |l| l.starts_with("host stats "))
            })
            .collect()
    };
    let before: Vec<f64> = [&a, &b].iter().map(|h| cpu_ms(h.pid())).collect();
    let first = stats([&mut a, &mut b]);
    std::thread::sleep(rest);
    let after: Vec<f64> = [&a, &b].iter().map(|h| cpu_ms(h.pid())).collect();
    let last = stats([&mut a, &mut b]);
    for i in 0..2 {
        let ms = after[i] - before[i];
        let count = |line: &str, key: &str| -> u64 {
            field(line, key).and_then(|v| v.parse().ok()).unwrap_or(0)
        };
        let delta = |key: &str| count(&last[i], key) - count(&first[i], key);
        eprintln!(
            "{} box {}: {ms:.0} ms of CPU in {} s ({:.2} % of a core); steps {}, frames in {}, \
             frames out {}",
            if found { "found" } else { "given" },
            i + 1,
            rest.as_secs(),
            ms / rest.as_secs_f64() / 10.0,
            delta("steps"),
            delta("frames-in"),
            delta("frames-out"),
        );
    }
    for h in [&mut a, &mut b] {
        assert!(h.stop(STEP), "{} stops when told", h.name);
    }
}

/// A measure, not a check: two boxes at rest for a minute, found by the hello and mDNS, then
/// given each other's addresses with discovery off (decision 0054, beside 0051's figures). Run
/// with `--release --ignored --nocapture`.
#[test]
#[ignore = "a measure, not a check: about 2.5 min"]
fn measure_at_rest() {
    at_rest(true);
    at_rest(false);
}

/// Decision 0089: the boxes' LAN moved out of a home's ranges; an old `--dial` is refused naming the
/// new form, and nothing starts.
#[test]
fn a_dial_of_the_old_lan_is_refused_naming_the_new() {
    let dir = fresh("dial-old").join("box");
    let mut b = Host::start(1, &dir, 0, &[], &["--dial", "10.0.0.2:7000"]);
    assert_eq!(b.exited(BOOT), Some(1), "{}", b.tail());
    assert!(
        b.seen
            .iter()
            .any(|l| l.starts_with("stderr brambled: --dial 10.0.0.2:7000")
                && l.contains("--dial 203.0.113.2:7000")),
        "{}",
        b.tail()
    );
    assert!(!dir.join("state").exists(), "nothing made");
}
