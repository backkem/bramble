//! Two boxes of one owner's, each as the app runs it, in real time and on the loopback address alone, at the relay of
//! `brambled`'s checks: one begins a mesh, names itself and opens its noticeboard; it lets the other in by a code, once
//! the owner said no and once yes; a note goes across; the other, which has no key, says so, leaves the mesh and comes
//! into it again by a copy of the key. No key, root or code is in a line of either, and none in a file but its own.
//!
//! And one that is given a workbench, here a plain shell in one file: what it may reach, though the box itself reaches
//! more; another file in its place, and what was worked on found by it, also in another mesh.
//!
//! Needs `cargo run -p xtask -- build` in the tree's root, with the terminal's image (`BRAMBLE_COMPONENTS` names another directory).

#[path = "../../../crates/brambled/tests/relay/mod.rs"]
#[allow(dead_code)]
mod relay;
mod shell;

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bramble_native_host::{Compiler, Machine};
use home::{Home, Next, Node, Place, Reach, Workbench};
use screens::{Health, Here, Instead, Invites, Key, Made, Runs, Standing, State, Step};

/// How long a box may take to be there, its components compiled.
const BOOT: Duration = Duration::from_secs(180);
/// How long two may take to meet.
const MEET: Duration = Duration::from_secs(90);
/// How long an app may take to be there.
const APP: Duration = Duration::from_secs(60);

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn components() -> PathBuf {
    std::env::var_os("BRAMBLE_COMPONENTS")
        .map_or_else(|| root().join("target/components"), PathBuf::from)
}

/// The files of the box alone, without one of an app: what a program has built in.
fn alone(to: &Path) -> PathBuf {
    let to = to.join("components");
    std::fs::create_dir_all(&to).unwrap();
    for file in [
        "switch",
        "node-bramble-node",
        "router",
        "router-uplink",
        "node-bramble-meeting-box",
        "node-bramble-http-edge-client",
        "node-bramble-client",
    ] {
        let file = format!("{file}.wasm");
        std::fs::copy(components().join(&file), to.join(&file)).unwrap();
    }
    to
}

/// The noticeboard's file.
fn noticeboard() -> Vec<u8> {
    std::fs::read(components().join("node-bramble-app-noticeboard.wasm")).unwrap()
}

/// The same app as a page of an earlier day applies it, by a name that a box has a file for, or has not.
const BY_NAME: &str = "app-apply {%22apiVersion%22:%22apps/v1%22,%22kind%22:%22Deployment%22,\
    %22metadata%22:{%22name%22:%22board%22,%22labels%22:{%22app%22:%22board%22}},\
    %22spec%22:{%22replicas%22:1,%22selector%22:{%22matchLabels%22:{%22app%22:%22board%22}},\
    %22template%22:{%22metadata%22:{%22labels%22:{%22app%22:%22board%22}},\
    %22spec%22:{%22containers%22:[{%22name%22:%22board%22,%22image%22:%22board:1%22,\
    %22ports%22:[{%22containerPort%22:8080}]}]}}}}";

struct One {
    home: Arc<Home>,
    files: PathBuf,
    lines: Arc<Mutex<Vec<String>>>,
}

impl One {
    /// A box with nothing of its own yet.
    fn new(name: &str, relay: &relay::Relay) -> Self {
        Self::made(name, relay, root().join("target/compile-cache"))
    }

    /// The same, whose machine code is kept in `compiled`.
    fn made(name: &str, relay: &relay::Relay, compiled: PathBuf) -> Self {
        let files = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("home-{name}"));
        let _ = std::fs::remove_dir_all(&files);
        let lines = Arc::new(Mutex::new(Vec::new()));
        let log = {
            let lines = Arc::clone(&lines);
            move |line: &str| lines.lock().unwrap().push(line.to_owned())
        };
        let node = Node::new(Here::Computer, Box::new(|| {}), Box::new(log));
        let ca = std::fs::read_to_string(relay::tls_file("ca.pem")).unwrap();
        let place = Place {
            here: Here::Computer,
            dir: files.join("box"),
            components: alone(&files),
            built: &[],
            machine: Arc::new(move || {
                Arc::new(Compiler::open(Some(compiled.clone()))) as Arc<dyn Machine>
            }),
            engine: None,
            port: 0,
            name: None,
            low_power: false,
            reach: Reach {
                grant: "loopback".into(),
                roots: Some(ca),
                stun: None,
            },
            zone: Some("Asia/Tokyo".into()),
            workbench: None,
        };
        let at = format!("https://{}:{}", bramble_box::HOST_LOOPBACK, relay.port);
        let home = Home::new(Arc::new(node), place, files.clone(), name.into(), Some(at));
        home.start();
        Self { home, files, lines }
    }

    fn state(&self) -> State {
        self.home.state(false, false, 0)
    }

    /// Waits until the state has this in it.
    fn waits<T>(&self, within: Duration, what: &str, has: impl Fn(&State) -> Option<T>) -> T {
        let until = Instant::now() + within;
        loop {
            let state = self.state();
            if let Some(has) = has(&state) {
                return has;
            }
            assert!(
                Instant::now() < until,
                "no {what}: {:?}, {:?}, {:?}\n{}",
                state.mesh,
                state.runs,
                state.apps,
                self.last()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn last(&self) -> String {
        let lines = self.lines.lock().unwrap();
        lines[lines.len().saturating_sub(40)..].join("\n")
    }

    /// The mesh it is in.
    fn within(&self) -> Arc<str> {
        self.waits(MEET, "mesh", |state| match (&state.mesh, &state.runs) {
            (Standing::In(mesh), Runs::Running) => Some(mesh.clone()),
            (Standing::Refused(why), _) => panic!("refused: {why}"),
            _ => None,
        })
    }

    fn code(&self) -> String {
        self.waits(MEET, "code", |state| match &state.invites {
            Invites::Code(code) => Some(code.to_string()),
            Invites::Failed(why) => panic!("no code: {why}"),
            _ => None,
        })
    }

    /// The address of the noticeboard, once it answers here.
    fn board(&self) -> String {
        self.waits(APP, "noticeboard", |state| {
            state
                .apps
                .as_ref()?
                .iter()
                .find(|app| &*app.name == "noticeboard")
                .cloned()
        });
        let (tell, told) = channel();
        self.home
            .browses("noticeboard".into(), move |page| tell.send(page).unwrap());
        let page = told.recv_timeout(APP);
        page.unwrap_or_else(|_| panic!("not opened: {:?}\n{}", self.state().unopened, self.last()))
    }
}

impl Drop for One {
    fn drop(&mut self) {
        self.home.stops();
    }
}

/// A request of this machine's browser.
fn ask(page: &str, method: &str, path: &str, body: &str) -> String {
    asks(page, method, path, "", body)
}

/// The same with these fields.
fn asks(page: &str, method: &str, path: &str, more: &str, body: &str) -> String {
    let at = page.trim_start_matches("http://").trim_end_matches('/');
    let port = at.rsplit(':').next().unwrap();
    let mut to = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
    to.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let long = body.len();
    let kind = "content-type: text/plain";
    write!(
        to,
        "{method} {path} HTTP/1.1\r\nhost: {at}\r\n{kind}\r\ncontent-length: {long}\r\nconnection: close\r\n{more}\r\n{body}"
    )
    .unwrap();
    let mut answer = Vec::new();
    let _ = to.read_to_end(&mut answer);
    String::from_utf8_lossy(&answer).into_owned()
}

/// The files under `dir` with this in them.
fn with(dir: &Path, text: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(with(&path, text));
        } else if std::fs::read(&path).is_ok_and(|bytes| {
            bytes
                .windows(text.len())
                .any(|part| part == text.as_bytes())
        }) {
            found.push(path);
        }
    }
    found
}

/// Whether each of these is well in its mesh.
fn all_up(state: &State, many: usize) -> Option<()> {
    let up = |state: &State| {
        let well = state.members.iter().filter(|m| m.health == Health::Up);
        well.count()
    };
    (state.members.len() == many && up(state) == many).then_some(())
}

#[test]
fn a_mesh_is_begun_and_another_box_let_in_by_a_code_and_by_the_key() {
    let relay = relay::Relay::start();
    let one = One::new("Study", &relay);
    let two = One::new("Kitchen", &relay);
    for one in [&one, &two] {
        one.waits(BOOT, "box", |state| {
            (state.runs == Runs::Running && state.mesh == Standing::Out).then_some(())
        });
    }

    // A mesh of its own, in which there is nothing yet, and a name.
    let early = one.home.adds_app("noticeboard", noticeboard()).unwrap_err();
    assert!(early.contains("there is none here yet"), "{early}");
    one.home.begins_mesh();
    let mesh = one.within();
    assert_eq!(one.state().key, Key::Kept);
    one.home.renames("Desk").unwrap();
    one.waits(APP, "name", |state| {
        (state.name.as_deref() == Some("Desk")).then_some(())
    });
    one.waits(APP, "word of no app", |state| {
        state.apps.as_ref()?.is_empty().then_some(())
    });
    // An app that this box has no file of: it says so, and goes on.
    assert!(one.home.node().line(BY_NAME));
    let why = one.waits(APP, "reason", |state| {
        state.apps.as_ref()?.first()?.why.clone()
    });
    assert_eq!(
        &*why,
        "it no longer comes with Bramble. Add it from its file"
    );
    one.home.removes_app("board".into()).unwrap();
    one.waits(APP, "end of it", |state| {
        state.apps.as_ref()?.is_empty().then_some(())
    });
    // From its file.
    one.home.adds_app("noticeboard", noticeboard()).unwrap();
    let page = one.board();
    assert!(page.starts_with("http://noticeboard.localhost:"), "{page}");

    // The owner says no, and then yes to another code.
    let mut codes = Vec::new();
    for yes in [false, true] {
        one.home.invites(None);
        let code = one.code();
        two.home.enters(format!(" {code}\n"));
        codes.push(code);
        let asks = one.waits(MEET, "question", |state| match &state.invites {
            Invites::Asks(shows) => Some(shows.clone()),
            Invites::Failed(why) => panic!("failed: {why}"),
            _ => None,
        });
        let checks = two.waits(MEET, "check", |state| match &state.mesh {
            Standing::Joining(Step::Check(shows)) => Some(shows.clone()),
            Standing::Refused(why) => panic!("refused: {why}"),
            _ => None,
        });
        assert_eq!(asks, checks);
        one.home.node().admits(yes);
        if !yes {
            let why = two.waits(MEET, "no", |state| match &state.mesh {
                Standing::Refused(why) => Some(why.clone()),
                _ => None,
            });
            assert_eq!(&*why, "The owner said no.");
        }
        one.waits(MEET, "end of the code", |state| {
            (state.invites == Invites::No).then_some(())
        });
    }
    assert_eq!(two.within(), mesh);
    assert_eq!(two.state().key, Key::Unknown);
    for one in [&one, &two] {
        one.waits(MEET, "two boxes", |state| all_up(state, 2));
    }
    two.waits(MEET, "other's name", |state| {
        let mut names = state.members.iter().filter_map(|m| m.name.as_deref());
        names.any(|name| name == "Desk").then_some(())
    });

    // A note goes across.
    let put = ask(
        &page,
        "PUT",
        &format!("/notes/{:032x}", 7),
        "a note from the desk",
    );
    assert!(put.starts_with("HTTP/1.1 201"), "{put}");
    let there = two.board();
    let until = Instant::now() + APP;
    while !ask(&there, "GET", "/notes", "").contains("a note from the desk") {
        assert!(
            Instant::now() < until,
            "the note is not there: {}",
            ask(&there, "GET", "/notes", "")
        );
        std::thread::sleep(Duration::from_millis(200));
    }

    // Taken out by who has the key, and added again: what it kept is there.
    let why = two.home.removes_app("noticeboard".into()).unwrap_err();
    assert!(why.contains("where your mesh was started"), "{why}");
    one.home.removes_app("noticeboard".into()).unwrap();
    for one in [&one, &two] {
        one.waits(APP, "end of the app", |state| {
            state.apps.as_ref()?.is_empty().then_some(())
        });
    }
    one.home.adds_app("noticeboard", noticeboard()).unwrap();
    let page = two.board();
    let notes = ask(&page, "GET", "/notes", "");
    assert!(notes.contains("a note from the desk"), "{notes}");

    // Without the key it lets nobody in; it leaves, and comes again by a copy of it.
    two.home.invites(None);
    two.waits(APP, "word of the key", |state| {
        (state.invites == Invites::NoKey).then_some(())
    });
    let id = two.state().id;
    two.home.leaves_mesh();
    two.waits(BOOT, "new box", |state| {
        let out = state.runs == Runs::Running && state.mesh == Standing::Out;
        (out && state.id.is_some() && state.id != id).then_some(())
    });
    let copy = one.files.join("copy.key");
    one.home.saves_key(&copy).unwrap();
    two.home.enters_by_key(copy.clone());
    assert_eq!(two.within(), mesh);
    two.waits(MEET, "each other again", |state| {
        let up = state.members.iter().filter(|m| m.health == Health::Up);
        (up.count() == 2).then_some(())
    });
    two.home.invites(Some(copy.clone()));
    codes.push(two.code());
    two.home.node().ends_invite();

    // Nothing of what is secret is said, or kept where it does not belong.
    let key = std::fs::read_to_string(&copy).unwrap().trim().to_owned();
    std::fs::remove_file(&copy).unwrap();
    let root = std::fs::read_to_string(one.files.join("box/meeting/signaller-root")).unwrap();
    for secret in codes.iter().map(String::as_str).chain([&*key, root.trim()]) {
        assert!(secret.len() > 20);
        for one in [&one, &two] {
            let lines = one.lines.lock().unwrap();
            assert!(
                !lines.iter().any(|line| line.contains(secret)),
                "a secret is in a line"
            );
        }
    }
    std::thread::sleep(Duration::from_secs(1));
    for code in &codes {
        assert!(with(&one.files, code).is_empty() && with(&two.files, code).is_empty());
    }
    assert_eq!(with(&one.files, &key).len(), 1);
    assert!(with(&two.files, &key).is_empty());
}

/// The terminal's shell as a workbench in one file, of this version.
fn shell_file(to: &Path, version: u32) -> PathBuf {
    shell::file(&components(), to, version)
}

impl One {
    fn workbench(&self) -> Workbench {
        self.home.node().shown().workbench
    }

    /// Waits until the box runs with another workbench, or with none, and what it says of it.
    fn again(&self) -> Workbench {
        self.waits(BOOT, "box with it", |state| {
            let shown = self.home.node().shown();
            let goes_on = matches!(shown.workbench, Workbench::Changes | Workbench::Comes(..));
            let settled = !goes_on && !matches!(shown.next, Some(Next::Comes(..)));
            (state.runs == Runs::Running && settled).then_some(())
        });
        self.workbench()
    }

    /// How many of its lines begin so.
    fn count(&self, begins: &str) -> usize {
        let lines = self.lines.lock().unwrap();
        lines.iter().filter(|line| line.starts_with(begins)).count()
    }

    /// What its workbench is shown by its own terminal, and opens to alone (decision 0127).
    fn shows(&self) -> String {
        let terminal = self.home.terminal();
        terminal.map_or_else(String::new, |(_, _, key)| {
            format!("authorization: Bearer {key}\r\n")
        })
    }

    /// Types this line at the workbench, as a program on this machine, and waits until its screen says `want`.
    fn types(&self, line: &str, want: &str) {
        let until = Instant::now() + BOOT;
        let mut last = String::new();
        // A line typed before the shell reads is taken, and one before the device answers is not.
        while Instant::now() < until {
            let at = self.home.node().shown().browser_at();
            let page = at.map(|at| format!("http://workbench.localhost:{}/", at.port()));
            let typed = page.as_ref().map(|page| {
                last = asks(page, "POST", "/keys", &self.shows(), &format!("{line}\n"));
                last.starts_with("HTTP/1.1 204")
            });
            if typed != Some(true) {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
            let mut screen = TcpStream::connect(at.unwrap()).unwrap();
            screen
                .set_read_timeout(Some(Duration::from_millis(500)))
                .unwrap();
            let host = page.unwrap();
            let host = host.trim_start_matches("http://").trim_end_matches('/');
            let shows = self.shows();
            write!(
                screen,
                "GET /screen HTTP/1.1\r\nhost: {host}\r\n{shows}\r\n"
            )
            .unwrap();
            let (mut got, mut piece) = (Vec::new(), [0; 4096]);
            while Instant::now() < until {
                match screen.read(&mut piece) {
                    Ok(0) => break,
                    Ok(n) => got.extend_from_slice(&piece[..n]),
                    // A quiet screen is no end of it.
                    Err(_) => {}
                }
                if String::from_utf8_lossy(&got).contains(want) {
                    return;
                }
            }
            last = String::from_utf8_lossy(&got).into_owned();
            break;
        }
        panic!("no {want:?} after {line:?}: {last}\n{}", self.last());
    }
}

#[test]
fn a_workbench_is_given_changed_and_taken_away() {
    let relay = relay::Relay::start();
    let one = One::new("Bench", &relay);
    one.waits(BOOT, "box", |state| {
        (state.runs == Runs::Running && state.mesh == Standing::Out).then_some(())
    });
    one.home.begins_mesh();
    one.within();
    assert_eq!(one.workbench(), Workbench::No);
    let version = |bench: &Workbench| match bench {
        Workbench::Here(says) => format!("{} {}", says.name, says.version),
        other => format!("{other:?}"),
    };

    // What is no workbench is told, and the box runs on.
    let no = components().join("node-bramble-workbench.wasm");
    let why = one.home.works_at(Some(no)).unwrap_err();
    assert!(
        why.contains("no workbench") && !why.contains(".wasm"),
        "{why}"
    );

    // One is given: made ready while the box runs, and there once it has started again with it. The box is still about its new
    // mesh and starts again for that; it is never started twice with it.
    let first = shell_file(&one.files, 7);
    one.home.works_at(Some(first.clone())).unwrap();
    assert_eq!(version(&one.again()), "lines 7");
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(one.count("host workbench name=lines "), 1, "{}", one.last());
    assert_eq!(version(&one.again()), "lines 7");
    one.types(
        "mkdir -p /var/me; echo ke''pt > /var/me/note; echo do''ne",
        "done",
    );

    // Its clock is of the zone that the program was given.
    one.types("echo zo''ne $TZ", "zone Asia/Tokyo");

    // The box reaches this machine, where its relay is; the workbench does not, nor the home's network. Its grant is the
    // usual one, so it may ask the mesh for its apps.
    for (to, kind) in [
        (
            bramble_box::HOST_LOOPBACK.to_string(),
            "a documentation address",
        ),
        ("192.168.77.1".to_owned(), "a private address"),
    ] {
        let to = format!("{to}:{}", relay.port);
        one.types(
            &format!("curl -gsS http://{to}/; echo tri''ed-{}", kind.len()),
            &format!("tried-{}", kind.len()),
        );
        one.waits(APP, &format!("refusal of {to}"), |_| {
            let lines = one.lines.lock().unwrap();
            let said = lines.iter().map(|line| line.replace("\\x20", " "));
            let mut refused = said.filter(|line| line.contains(" refused=") && line.contains(kind));
            refused.next()
        });
    }
    one.types(
        "curl -sS --max-time 9 http://box:8080/_apps; echo ask''ed",
        "made=0/20",
    );
    // A home is looked at every second.
    std::thread::sleep(Duration::from_secs(5));

    // Another version, in a file of its own. One whose code is none is said, and the box stays with what it has; so it does
    // when it is given that again.
    let next = || one.home.node().shown().next;
    let second = shell_file(&one.files, 8);
    let mut broken = std::fs::read(&second).unwrap();
    broken[12..40].fill(0xff);
    let bad = one.files.join("broken.wasm");
    std::fs::write(&bad, broken).unwrap();
    one.home.works_at(Some(bad)).unwrap();
    assert!(matches!(next(), Some(Next::Comes(..) | Next::Fails(_))));
    assert_eq!(version(&one.again()), "lines 7");
    assert!(matches!(next(), Some(Next::Fails(_))), "{:?}", next());
    one.waits(BOOT, "word of it", |_| {
        (one.count("told: the workbench not changed: ") == 1).then_some(())
    });
    one.home.works_at(Some(second.clone())).unwrap();
    one.home.works_at(Some(first)).unwrap();
    assert_eq!((version(&one.again()), next()), ("lines 7".into(), None));
    assert_eq!(one.count("host workbench name=lines "), 1, "{}", one.last());
    one.home.works_at(Some(second.clone())).unwrap();
    assert_eq!(version(&one.again()), "lines 8");
    one.types("cat /var/me/note; echo re''ad", "kept\r\nread");

    // Its file is gone when the box starts next, as its owner leaves the mesh: the box is there, without it.
    let away = one.files.join("away.wasm");
    let id = one.state().id;
    one.home.node().stop();
    assert!(one.home.node().ends_within(BOOT));
    std::fs::rename(&second, &away).unwrap();
    one.home.start();
    one.within();
    assert!(
        matches!(one.workbench(), Workbench::Fails(_)),
        "{:?}",
        one.workbench()
    );
    one.home.leaves_mesh();
    one.waits(BOOT, "new box", |state| {
        let out = state.runs == Runs::Running && state.mesh == Standing::Out;
        (out && state.id.is_some() && state.id != id).then_some(())
    });

    // Given to a box in no mesh, it has no page; in its next mesh it has, and what was worked on is there.
    one.home.works_at(Some(away)).unwrap();
    assert_eq!(version(&one.again()), "lines 8");
    let at = one.waits(APP, "port", |_| one.home.node().shown().browser_at());
    let page = format!("http://workbench.localhost:{}/", at.port());
    let no = asks(&page, "GET", "/screen", &one.shows(), "");
    assert!(!no.starts_with("HTTP/1.1 200"), "{no}");
    let meshes = one.count("told: in the mesh");
    one.home.begins_mesh();
    one.waits(MEET, "another mesh", |state| {
        (state.runs == Runs::Running && one.count("told: in the mesh") > meshes).then_some(())
    });
    one.types("cat /var/me/note; echo re''ad", "kept\r\nread");
    // Another program of this device has nothing to show there.
    let at = one.home.node().shown().browser_at().unwrap();
    let page = format!("http://workbench.localhost:{}/", at.port());
    assert!(ask(&page, "GET", "/screen", "").starts_with("HTTP/1.1 403"));

    // Taken away, it stays; then deleted, nothing of it is left, and the box runs on.
    assert_eq!((one.state().worked, one.state().left), (true, false));
    one.home.works_at(None).unwrap();
    assert_eq!(one.again(), Workbench::No);
    assert_eq!((one.state().worked, one.state().left), (true, true));
    let starts = one.count("host ready ");
    one.home.deletes_work().unwrap();
    assert_eq!((one.state().worked, one.state().left), (false, false));
    assert_eq!(
        (one.workbench(), one.state().runs),
        (Workbench::No, Runs::Running)
    );
    assert_eq!(one.count("host ready "), starts);
    let left = one.files.join("box");
    assert!(!one.home.has_work() && !left.join("delete-the-work").exists());
}

/// A development environment for a workbench is a file that is known by what it says: its owner is asked, it is installed
/// and there once the box has started anew, whose workbench reaches it by its name; another version takes its place, and it
/// goes when its owner says so. A file that is refused leaves nothing behind and stops nothing.
#[test]
fn a_workbench_is_given_an_environment() {
    let relay = relay::Relay::start();
    let one = One::new("Lab", &relay);
    one.waits(BOOT, "box", |state| {
        (state.runs == Runs::Running && state.mesh == Standing::Out).then_some(())
    });
    one.home.begins_mesh();
    one.within();
    let [first, second] = [1, 2].map(|version| shell::devenv(&components(), &one.files, version));
    let bench = shell_file(&one.files, 7);
    let find = |file: &Path| home::devenv::find(file);
    assert!(find(&bench).unwrap().is_none());
    assert!(
        find(&components().join("node-bramble-node.wasm"))
            .unwrap()
            .is_none()
    );
    let new = find(&first).unwrap().expect("an environment");
    let room = |memory, disk| home::devenv::Free { memory, disk };
    let much = room(Some(1 << 40), Some(1 << 40));

    // Without a workbench it would be there for nobody; and none is spoken of.
    let why = one.home.asks_devenv(&new, much).unwrap_err();
    assert!(why.contains("for a workbench"), "{why}");
    assert!(one.state().devenvs.is_none());

    // It comes while the first workbench is made ready: the box starts once, with both. Its file, which was the box's to
    // have, is moved.
    let starts = one.count("host ready ");
    one.home.works_at(Some(bench)).unwrap();
    let asks = one.home.asks_devenv(&new, much).unwrap();
    let Instead::Devenv(arrives) = &asks.instead else {
        panic!("{asks:?}")
    };
    assert!(
        !arrives.again && !arrives.anew && arrives.tight.is_none(),
        "{arrives:?}"
    );
    one.home.adds_devenv(first.clone(), true);
    let made = |want: &str| {
        one.waits(BOOT, &format!("environment {want}"), |state| {
            let devenv = state.devenvs.as_ref()?.first()?;
            let here = devenv.made == Made::Here && *devenv.version == *want;
            here.then_some(())
        });
    };
    made("1");
    assert!(!first.exists(), "it was moved");
    assert_eq!(one.count("host ready "), starts + 1, "{}", one.last());
    let asked = |version: u32| {
        let ask = "until curl -sS -m 9 http://lab:8080/; do sleep 1; done";
        one.types(ask, &format!("lab {version} here"));
    };
    asked(1);
    one.types(
        "mkdir -p /var/me; echo ke''pt > /var/me/note; echo do''ne",
        "done",
    );

    // Another version of it: what is asked says that the workbench starts anew, and that there is little room. The file
    // of somebody else's is copied.
    let new = find(&second).unwrap().expect("an environment");
    let asks = one
        .home
        .asks_devenv(&new, room(Some(1 << 20), Some(1 << 20)));
    let asks = asks.unwrap();
    let Instead::Devenv(arrives) = &asks.instead else {
        panic!("{asks:?}")
    };
    assert!(
        arrives.again && arrives.anew && arrives.tight.is_some(),
        "{arrives:?}"
    );
    one.home.adds_devenv(second.clone(), false);
    made("2");
    assert!(second.exists(), "it was copied");
    asked(2);
    one.types("cat /var/me/note; echo re''ad", "kept\r\nread");

    // One that was cut short on its way is refused, is gone, and stops nothing.
    let starts = one.count("host ready ");
    let cut = one.files.join("cut.wasm");
    let bytes = std::fs::read(&second).unwrap();
    std::fs::write(&cut, &bytes[..bytes.len() - 9]).unwrap();
    assert!(find(&cut).is_err());
    one.home.adds_devenv(cut.clone(), true);
    let why = one.waits(APP, "why", |state| state.unopened.clone());
    assert!(
        why.starts_with("The development environment was not added"),
        "{why}"
    );
    assert!(!cut.exists());
    let folder = one.files.join("box").join("devenvs");
    let there = || {
        let files = std::fs::read_dir(&folder).into_iter().flatten().flatten();
        files.map(|file| file.file_name()).collect::<Vec<_>>()
    };
    assert_eq!(there(), ["lab.wasm"]);
    made("2");

    // Removed, the box starts anew without it, and what was worked on is there.
    assert_eq!(one.count("host ready "), starts);
    one.home.removes_devenv("lab".into());
    one.waits(BOOT, "box without it", |state| {
        let none = state.devenvs.as_ref().is_some_and(Vec::is_empty);
        (none && one.count("host ready ") > starts && one.again() != Workbench::No).then_some(())
    });
    one.types("curl -sS -m 9 http://lab:8080/ || echo no''body", "nobody");
    one.types("cat /var/me/note; echo re''ad", "kept\r\nread");

    // It goes with what was worked on, and stays when the workbench alone goes.
    one.home.adds_devenv(second, false);
    made("2");
    one.home.works_at(None).unwrap();
    assert_eq!(one.again(), Workbench::No);
    assert_eq!(there(), ["lab.wasm"]);
    one.home.deletes_work().unwrap();
    assert!(there().is_empty());
}

/// One as large as a real one, its code in many pieces: it is taken at once, seen on its way while the box answers, and goes
/// on from where it was when the box was stopped in the middle. By hand: `PIECES` is the workbench's device with its code in
/// pieces, all in one file.
#[test]
#[ignore = "needs the device in pieces; prints its measures"]
fn a_large_environment_is_made_ready_by_and_by() {
    let device = PathBuf::from(std::env::var_os("PIECES").expect("PIECES"));
    let relay = relay::Relay::start();
    let cache = Path::new(env!("CARGO_TARGET_TMPDIR")).join("compiled-anew");
    let _ = std::fs::remove_dir_all(&cache);
    let one = One::made("Large", &relay, cache);
    one.home.works_at(Some(shell_file(&one.files, 7))).unwrap();
    one.home.begins_mesh();
    one.within();
    one.again();
    let file = shell::large_devenv(&components(), &device, &one.files, 132 << 20);
    let mb = || bramble_native_host::free::taken().unwrap_or(0) / 1_000_000;
    let (began, before) = (Instant::now(), mb());
    let ms = |since: Instant| since.elapsed().as_millis();
    let new = home::devenv::find(&file).unwrap().expect("an environment");
    println!("found after {} ms", ms(began));
    let room = bramble_native_host::free::at(&one.files);
    println!(
        "room {room:?}: {:?}",
        one.home.asks_devenv(&new, room).unwrap()
    );
    let asked = Instant::now();
    one.home.adds_devenv(file, true);
    println!("the call took {} us", asked.elapsed().as_micros());

    // What it says of itself, until `until`: each step once, with how long an answer took at most.
    let watch = |until: &dyn Fn(&Made) -> bool| {
        let (mut last, mut slowest, mut most) = (None, Duration::ZERO, 0);
        loop {
            let asked = Instant::now();
            let state = one.state();
            slowest = slowest.max(asked.elapsed());
            most = most.max(mb());
            let made = state
                .devenvs
                .and_then(|all| all.first().map(|of| of.made.clone()));
            if let Some(made) = made.filter(|made| Some(made) != last.as_ref()) {
                println!("{} ms: {made:?}", ms(began));
                assert!(!matches!(made, Made::Failed(_)), "{made:?}");
                last = Some(made.clone());
                if until(&made) {
                    println!(
                        "an answer took {slowest:?} at most; memory {before} MB before, {most} MB at most"
                    );
                    return made;
                }
            }
            assert!(began.elapsed() < BOOT, "{}", one.last());
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let Made::Comes(done, all) =
        watch(&|made| matches!(made, Made::Comes(done, all) if *all > 0 && done * 2 >= *all))
    else {
        panic!("not on its way")
    };
    assert!(
        one.home.node().works(),
        "a box that makes one ready is at work"
    );
    one.home.node().stop();
    assert!(one.home.node().ends_within(BOOT));
    println!("{} ms: stopped at {done} of {all}", ms(began));
    one.home.start();
    let Made::Comes(again, _) = watch(&|made| matches!(made, Made::Comes(_, all) if *all > 0))
    else {
        panic!("not on its way")
    };
    let since = Instant::now();
    watch(&|made| *made == Made::Here);
    println!(
        "went on at {again} of {all}, and was ready {} ms later",
        ms(since)
    );
    one.types(
        "until curl -sS -m 9 http://lab:8080/; do sleep 1; done",
        "lab 1 here",
    );
    println!(
        "{} ms: it answers; the disk holds {:?}",
        ms(began),
        one.files.join("box/devenvs").read_dir().unwrap().count()
    );
}

/// The first app comes a moment after its mesh, or after the box started anew: it is taken, though the box takes nothing that
/// was signed in the second it started.
#[test]
fn an_app_is_added_the_moment_a_mesh_is_begun() {
    let relay = relay::Relay::start();
    let one = One::new("Moment", &relay);
    let mut told = 0;
    let mut adds = |what: &str| {
        // Refused in words while there is no mesh: the first that is not is the one that counts.
        one.waits(MEET, "mesh to add it to", |_| {
            one.home.adds_app("lab", what.into()).ok()
        });
        let said = one.waits(APP, "answer", |_| {
            let lines = one.lines.lock().unwrap();
            let mut said = lines
                .iter()
                .filter(|line| line.starts_with("told: ") && line.contains("lab "));
            said.nth(told).cloned()
        });
        told += 1;
        let last = one.last();
        assert_eq!(said, "told: added lab to the mesh", "{what}\n{last}");
    };
    for round in 1..=5 {
        one.waits(BOOT, "box", |state| {
            (state.runs == Runs::Running && state.mesh == Standing::Out).then_some(())
        });
        one.home.begins_mesh();
        adds(&format!("mesh {round}"));
        one.waits(MEET, "mesh", |_| {
            (one.count("told: in the mesh") == round).then_some(())
        });
        if round == 5 {
            assert!(one.home.node().stop() && one.home.node().ends_within(MEET));
            one.home.start();
            adds("another version, after a start");
        }
        one.home.leaves_mesh();
    }
}
