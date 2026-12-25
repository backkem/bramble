//! A box joins by a code (decision 0090): the join room between `brambled` processes, at the
//! relay of the checks that meet (`tests/meet.rs`: the signaller's own relay core over TLS on the
//! loopback address). The keeper is a box of the owner's key standing for the tab: this check
//! writes the room's keys on its meeting disk as the page does on its box's (`keep <owner key>`,
//! `join-answer`, `end`) and reads its `join-said`, the owner's answers made here as the page's
//! owner makes them (`bramble_owner::admission_text`). The phones are boxes with no key, started
//! with `--meet` at the same relay, joined by `brambled ctl <dir> join -`, the code on standard
//! input.
//!
//! Added: a phone whose name is another code's words (`check 7K2M 0QXR`), the keeper asked with
//! the short code alone and nothing of the name before the yes, the phone shown the same short
//! code, entered into the owner's mesh, its root written and linked. Refused, each in words: the
//! same box again, in a mesh already (before anything is sent); the used code; a code whose room
//! was closed; a No; an answer made with another owner's key (the core's comparison of the code's
//! tag: nothing entered, no root on disk); two phones at one code (at most one question). No code,
//! root or owner secret in a line; no code or secret in a file, the root in the roots alone.
//! Loopback only.

mod common;
mod relay;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{BOOT, Host, STEP, booted_id, fresh};
use relay::{Relay, tls_file};

/// How long a meeting may take once both sides hold their roots.
const MEET: Duration = Duration::from_secs(90);
/// How long a phone takes to say it found nobody: its 45 s, a 60 s bound and a margin.
const NOBODY: Duration = Duration::from_secs(100);
/// The phone's name: another code's words, which the keeper must not show before the yes.
const NAME: &str = "check 7K2M 0QXR";
/// The words of a No, as the phone says them.
const SAID_NO: &str = "the owner said no";

/// A box that meets at `relay`, its files in `dir`.
fn meeting_box(dir: &Path, relay: &str) -> Host {
    let ca = tls_file("ca.pem");
    Host::start(
        1,
        dir,
        0,
        &[],
        &[
            "--meet",
            relay,
            "--way-out",
            "loopback",
            "--roots",
            ca.to_str().unwrap(),
            "--discovery",
            "off",
        ],
    )
}

/// The keeper: a box of the owner's key, its meeting disk written and read as the page does.
struct Keeper {
    host: Host,
    disk: PathBuf,
    owner_hex: String,
}

impl Keeper {
    /// The room's lines so far.
    fn said(&self) -> String {
        std::fs::read_to_string(self.disk.join("join-said")).unwrap_or_default()
    }

    /// Puts a key on the meeting disk whole.
    fn put(&self, key: &str, text: &str) {
        let tmp = self.disk.join(format!("{key}.check"));
        std::fs::write(&tmp, text).unwrap();
        std::fs::rename(&tmp, self.disk.join(key)).unwrap();
    }

    /// Waits for a line of the room that `want` takes.
    fn wait(&mut self, within: Duration, what: &str, want: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + within;
        loop {
            self.host.mark();
            if let Some(l) = self.said().lines().find(|l| want(l)) {
                return l.to_owned();
            }
            assert!(
                Instant::now() < deadline,
                "the keeper's room said no `{what}` within {within:?}: {:?}\n{}",
                self.said(),
                self.host.tail()
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// Keeps a new room: its code's text.
    fn keep(&mut self) -> String {
        // The last room's lines away first, as the device removes them, so that its `code` is
        // not read for the new one's.
        let _ = std::fs::remove_file(self.disk.join("join-said"));
        self.put("join", &format!("keep {}\n", self.owner_hex));
        let line = self.wait(STEP, "code", |l| l.starts_with("code "));
        line.trim_start_matches("code ").to_owned()
    }

    /// The question, once asked: its short code and the node that asks.
    fn asked(&mut self, within: Duration) -> (String, String) {
        let line = self.wait(within, "asks", |l| l.starts_with("asks "));
        let (sas, node) = line
            .trim_start_matches("asks ")
            .split_once(" node=")
            .unwrap_or_else(|| panic!("{line}"));
        (sas.to_owned(), node.to_owned())
    }

    /// Waits for the room's end: its words.
    fn ended(&mut self, within: Duration) -> String {
        let line = self.wait(within, "ended", |l| l.starts_with("ended "));
        line.trim_start_matches("ended ").to_owned()
    }
}

/// `brambled ctl <dir> join - --name <name>`, the code on standard input.
fn join(dir: &Path, code: &str, name: &str) -> Host {
    let mut tool = Host::spawn(
        "ctl join",
        &[
            OsString::from("ctl"),
            dir.into(),
            "join".into(),
            "-".into(),
            "--name".into(),
            name.into(),
        ],
    );
    tool.send(code);
    tool.close_stdin();
    tool
}

/// Waits for the tool to end refused: its words.
fn refused(tool: &mut Host, within: Duration) -> String {
    let code = tool.exited(within);
    assert!(
        matches!(code, Some(c) if c != 0),
        "{code:?}\n{}",
        tool.tail()
    );
    tool.seen
        .iter()
        .find_map(|l| l.strip_prefix("stderr brambled: "))
        .unwrap_or_else(|| panic!("no words\n{}", tool.tail()))
        .to_owned()
}

/// The short code the tool shows.
fn check_shown(tool: &mut Host) -> String {
    let line = tool.expect(MEET, "the short code", |l| {
        l.starts_with("check that the other screen shows ")
    });
    line.trim_start_matches("check that the other screen shows ")
        .to_owned()
}

/// The meeting device's lines and the HTTP edge's of a box, for a failure.
fn meeting_lines(h: &Host) -> String {
    h.seen
        .iter()
        .filter(|l| !l.starts_with("health "))
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> [u8; 32] {
    std::array::from_fn(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
}

/// A key file of the made-up `bytes`: the secret and its text.
fn key_file(path: &Path, bytes: [u8; 32]) -> (bramble_owner::OwnerSecret, String) {
    let secret = bramble_owner::OwnerSecret::from_bytes(&bytes);
    let text = bramble_owner::encode(&secret);
    common::write_key(path, &format!("{text}\n"));
    (secret, text)
}

/// Every file under `dir` that holds `needle`.
fn files_holding(dir: &Path, needle: &str) -> Vec<PathBuf> {
    let mut all = Vec::new();
    common::list(dir, &mut all);
    all.into_iter()
        .filter(|f| {
            std::fs::read(f)
                .map(|b| String::from_utf8_lossy(&b).contains(needle))
                .unwrap_or(false)
        })
        .collect()
}

#[test]
fn a_box_joins_by_a_code_and_each_refusal_is_said_in_words() {
    let root = fresh("join");
    let relay = Relay::start();
    let url = format!("https://{}:{}", bramble_box::HOST_LOOPBACK, relay.port);
    let key = root.join("owner.key");
    let (owner, owner_text) = key_file(
        &key,
        std::array::from_fn(|i| (i as u8).wrapping_mul(31) ^ 0x3c),
    );
    let (other, other_text) = key_file(
        &root.join("other.key"),
        std::array::from_fn(|i| (i as u8).wrapping_mul(57) ^ 0xc3),
    );
    let dir = |n: &str| root.join(n);

    // The keeper, entered by the owner's tool, and four phones with no key.
    let mut k = meeting_box(&dir("k"), &url);
    let mut p = meeting_box(&dir("p"), &url);
    let mut u = meeting_box(&dir("u"), &url);
    let mut v = meeting_box(&dir("v"), &url);
    let mut n = meeting_box(&dir("n"), &url);
    for h in [&mut k, &mut p, &mut u, &mut v, &mut n] {
        h.expect(BOOT, "host ready", |l| l.starts_with("host ready"));
    }
    let id_p = booted_id(&mut p);
    let id_u = booted_id(&mut u);
    let id_n = booted_id(&mut n);
    let mut tool = Host::spawn(
        "ctl enter",
        &[
            OsString::from("ctl"),
            dir("k").into(),
            "enter".into(),
            key.clone().into(),
        ],
    );
    assert_eq!(tool.exited(STEP), Some(0), "{}", tool.tail());
    k.expect(MEET, "at the door", |l| {
        l.starts_with("host m0 meeting-say words=at the door as")
    });
    let root_text = std::fs::read_to_string(dir("k").join("meeting/signaller-root")).unwrap();
    let mut k = Keeper {
        host: k,
        disk: dir("k").join("meeting"),
        owner_hex: hex(owner.owner_key().as_bytes()),
    };
    let mesh = hex(bramble_owner::mesh(&owner).as_bytes());
    let mut codes = Vec::new();

    // 1. Added: the question holds the short code alone, the one the phone shows; nothing of the
    // name before the yes.
    let code = k.keep();
    codes.push(code.clone());
    let mut tool = join(&dir("p"), &code, NAME);
    let deadline = Instant::now() + MEET;
    while !k.said().contains("\nasks ") {
        k.host.mark();
        p.mark();
        if tool.exited(Duration::ZERO).is_some() || Instant::now() > deadline {
            panic!(
                "no question: {:?}\n--- keeper\n{}\n--- phone\n{}\n--- tool\n{}",
                k.said(),
                meeting_lines(&k.host),
                meeting_lines(&p),
                tool.tail()
            );
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let (sas, node) = k.asked(STEP);
    assert_eq!(node, id_p);
    assert_eq!(check_shown(&mut tool), sas);
    assert!(sas.len() == 9 && sas.as_bytes()[4] == b' ', "{sas}");
    assert!(!k.said().contains("7K2M"), "{}", k.said());
    let admission = bramble_owner::admission_text(&owner, unhex(&node)).unwrap();
    k.put("join-answer", &format!("yes {admission}\n"));
    assert_eq!(tool.exited(MEET), Some(0), "{}", tool.tail());
    assert!(
        tool.seen
            .iter()
            .any(|l| l.starts_with("reply command=enter") && l.contains(&mesh)),
        "{}",
        tool.tail()
    );
    assert!(
        tool.seen.iter().any(|l| l.starts_with("added: ")),
        "{}",
        tool.tail()
    );
    k.wait(STEP, "added", |l| l == format!("added {NAME}"));
    assert_eq!(
        std::fs::read_to_string(dir("p").join("meeting/signaller-root")).unwrap(),
        root_text
    );
    p.expect(MEET, "linked", |l| {
        l.starts_with("host m0 meeting-say words=door ") && !l.ends_with("links=none")
    });

    // The name typed at the join is the box's own statement now, read by the box that asked.
    let named = format!("named node={id_p} name=check%207K2M%200QXR");
    k.host.expect(MEET, "the phone's name", |l| l == named);

    // 2. The same box again: in a mesh, refused before anything is sent.
    let mut again = join(&dir("p"), &code, NAME);
    assert_eq!(
        refused(&mut again, STEP),
        format!(
            "this box is in mesh {} already: a code is for a box in no mesh",
            &mesh[..16]
        )
    );

    // 3. The used code (box u) and a room closed before it was called (box v): each phone waits
    // out its time while the rooms below go on, and says that nobody keeps the room.
    k.ended(STEP);
    let closed_code = k.keep();
    codes.push(closed_code.clone());
    k.put("join", "end\n");
    assert_eq!(k.ended(STEP), "the room was closed: nothing was sent");
    let mut used = join(&dir("u"), &code, "u");
    let mut closed = join(&dir("v"), &closed_code, "v");

    // 4. A No (box n) at a new room.
    let code = k.keep();
    codes.push(code.clone());
    let mut no = join(&dir("n"), &code, "n");
    let (_, node) = k.asked(MEET);
    assert_eq!(node, id_n);
    k.put("join-answer", "no\n");
    assert_eq!(refused(&mut no, MEET), SAID_NO);
    k.wait(STEP, "declined", |l| l == "declined");
    k.ended(MEET);

    // 5. An answer of another owner's key (box n): the tag refuses it, nothing entered, no root.
    let code = k.keep();
    codes.push(code.clone());
    let mut stranger = join(&dir("n"), &code, "n");
    let (_, node) = k.asked(MEET);
    assert_eq!(node, id_n);
    let admission = bramble_owner::admission_text(&other, unhex(&node)).unwrap();
    k.put("join-answer", &format!("yes {admission}\n"));
    assert_eq!(
        refused(&mut stranger, MEET),
        "the answer admits this box into a mesh of another owner: refused, nothing kept"
    );
    assert!(!dir("n").join("meeting/signaller-root").exists());
    assert!(
        !stranger
            .seen
            .iter()
            .any(|l| l.starts_with("reply command=enter"))
    );
    k.ended(MEET);
    for tool in [&mut used, &mut closed] {
        let words = refused(tool, NOBODY);
        assert!(words.starts_with("nobody keeps this room"), "{words}");
    }

    // 6. Two phones at one code: at most one question, answered No; each phone refused in words.
    let code = k.keep();
    codes.push(code.clone());
    let mut one = join(&dir("u"), &code, "u");
    let mut two = join(&dir("n"), &code, "n");
    let deadline = Instant::now() + MEET;
    let asked = loop {
        k.host.mark();
        let said = k.said();
        if let Some(l) = said.lines().find(|l| l.starts_with("asks ")) {
            break Some(l.to_owned());
        }
        if said.lines().any(|l| l.starts_with("ended ")) {
            break None;
        }
        assert!(Instant::now() < deadline, "{said}");
        std::thread::sleep(Duration::from_millis(200));
    };
    if asked.is_some() {
        k.put("join-answer", "no\n");
    }
    let words = [refused(&mut one, NOBODY), refused(&mut two, NOBODY)];
    let said = k.said();
    assert!(
        said.lines().filter(|l| l.starts_with("asks ")).count() <= 1,
        "{said}"
    );
    if let Some(line) = &asked {
        let node = line.split_once(" node=").unwrap().1;
        assert!(node == id_u || node == id_n, "{line}");
        assert_eq!(
            words.iter().filter(|w| *w == SAID_NO).count(),
            1,
            "{words:?}"
        );
    }
    for w in &words {
        assert!(
            // A phone the relay answered and no link reached cannot tell a second phone from a
            // network in the way: it says what to try (decision 0090, "Answered, and no link").
            w == SAID_NO
                || w.contains("ask for a new code")
                || w.contains("then make a new code")
                || w.starts_with("nobody keeps"),
            "{words:?}\n{said}"
        );
    }
    eprintln!("two phones at one code: {asked:?}; {words:?}");
    for d in ["u", "n"] {
        assert!(!dir(d).join("meeting/signaller-root").exists());
    }

    // 7. Nothing of a code, the root or a secret in a line; no code or secret in a file; the root
    // in the roots alone.
    let tools = [tool, again, used, no, closed, stranger, one, two];
    let mut hosts = vec![k.host, p, u, v, n];
    for h in hosts.iter_mut() {
        h.mark();
    }
    let body = |c: &str| c.trim_start_matches(bramble_owner::JOIN_PREFIX)[8..40].to_owned();
    let code_needles: Vec<String> = codes.iter().map(|c| body(c)).collect();
    let root_needle = root_text.trim()[24..56].to_owned();
    let secret_needles = [owner_text[20..52].to_owned(), other_text[20..52].to_owned()];
    let all: Vec<&String> = code_needles
        .iter()
        .chain(&secret_needles)
        .chain([&root_needle])
        .collect();
    // The relay was the rooms' way (rings, sessions as WebSockets), and saw none of them in a path.
    let seen = relay.lines();
    assert!(
        seen.iter()
            .any(|l| l.starts_with("socket ") && l.ends_with(" 101")),
        "{seen:?}"
    );
    for needle in &all {
        assert!(
            !seen.iter().any(|l| l.contains(needle.as_str())),
            "{seen:?}"
        );
    }
    for h in hosts.iter().chain(&tools) {
        for needle in &all {
            assert!(
                !h.seen.iter().any(|l| l.contains(needle.as_str())),
                "{} printed a code, the root or a secret",
                h.name
            );
        }
    }
    for d in ["p", "u", "v", "n"] {
        for needle in &code_needles {
            assert_eq!(files_holding(&dir(d), needle), Vec::<PathBuf>::new());
        }
    }
    for d in ["k", "p", "u", "v", "n"] {
        for needle in &secret_needles {
            assert_eq!(files_holding(&dir(d), needle), Vec::<PathBuf>::new());
        }
    }
    let roots: Vec<PathBuf> = ["k", "p", "u", "v", "n"]
        .iter()
        .flat_map(|d| files_holding(&dir(d), &root_needle))
        .collect();
    assert_eq!(
        roots,
        vec![
            dir("k").join("meeting/signaller-root"),
            dir("p").join("meeting/signaller-root")
        ]
    );
    for h in &mut hosts {
        assert!(h.stop(STEP));
    }
}
