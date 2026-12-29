//! The views that apps of the mesh hold (decision 0125): an app that draws is opened on this device itself, as
//! one of its own is.
//!
//! Such an app has its view at `/view.wasm` (decision 0105), byte for byte, its `ETag` the SHA-256. It is asked for there as
//! this machine's browser would, at the port the box opened for that: whoever can open the app's page can have it, and no
//! key is needed. **An app is asked** once in a run when it is first ready, for its card to say how it opens, and at each
//! Open, so that a new version, or a page that became a view, is there at once. **What was taken** lies in the box's
//! directory, by the app's name and its hash, and opens without the box too.

use std::collections::BTreeSet;
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bramble_http_wire::{Answer, Asked, Form, Target, answer, request_head_as};
use sha2::{Digest as _, Sha256};

use crate::keys::hex;

/// Where an app has its view.
const VIEW: &str = "/view.wasm";
/// Its folder in the box's directory.
const DIR: &str = "views";
/// What the place of each of them begins with.
pub const PLACE: &str = "mesh-";
/// How long an app is given to say whether it holds one, while somebody waits who may not care.
const SOON: Duration = Duration::from_secs(1);
/// The same where it is known that it does, or nobody waits.
const PATIENT: Duration = Duration::from_secs(10);
/// How long the next of its bytes may take.
const NEXT: Duration = Duration::from_secs(30);
/// An app that did not say it when it was ready is asked once more after this.
pub(crate) const AGAIN: Duration = Duration::from_secs(5);

/// The view of an app of the mesh, as it lies here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// The app's name in the mesh.
    pub name: Arc<str>,
    /// The SHA-256 of its bytes, 64 hex digits: another version is another file.
    pub sha256: Arc<str>,
    /// Its bytes.
    pub file: PathBuf,
}

impl View {
    /// What it keeps goes by this, so that the next version finds it: letters that may be in a file's name.
    pub fn place(&self) -> String {
        place(&self.name)
    }
}

/// What the view of the app of this name keeps goes by this.
pub fn place(name: &str) -> String {
    format!("{PLACE}{name}")
}

/// How an app opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opens {
    /// In a browser, at this address.
    Page(String),
    /// On this device itself.
    View(View),
}

/// The views that lie here.
#[derive(Clone, Debug)]
pub(crate) struct Views(PathBuf);

impl Views {
    /// Those of the box in `dir`.
    pub(crate) fn of(dir: &Path) -> Self {
        Self(dir.join(DIR))
    }

    /// All of them, by their files' names; of an app whose last version could not be deleted, both.
    pub(crate) fn all(&self) -> Vec<View> {
        let files = std::fs::read_dir(&self.0).into_iter().flatten().flatten();
        let view = |file: std::fs::DirEntry| {
            let name = file.file_name().into_string().ok()?;
            let name = name.strip_prefix(PLACE)?.strip_suffix(".wasm")?;
            let (name, sha256) = name.split_once('.')?;
            let view = View {
                name: name.into(),
                sha256: sha256.into(),
                file: file.path(),
            };
            (is_name(name) && is_hash(sha256)).then_some(view)
        };
        let mut all: Vec<_> = files.filter_map(view).collect();
        all.sort_by(|a, b| a.file.cmp(&b.file));
        all
    }

    /// The one of this app.
    pub(crate) fn held(&self, name: &str) -> Option<View> {
        let mut all = self.all();
        all.retain(|view| *view.name == *name);
        let since = |view: &View| view.file.metadata().and_then(|of| of.modified()).ok();
        all.into_iter().max_by_key(since)
    }

    /// Puts it here whole, and the versions before it away.
    fn puts(&self, name: &str, sha256: &str, bytes: &[u8]) -> std::io::Result<View> {
        std::fs::create_dir_all(&self.0)?;
        let (part, file) = (
            self.0.join(format!("{PLACE}{name}.part")),
            self.0.join(format!("{PLACE}{name}.{sha256}.wasm")),
        );
        std::fs::write(&part, bytes)?;
        std::fs::rename(&part, &file)?;
        self.goes(|view| *view.name == *name && *view.sha256 != *sha256);
        Ok(View {
            name: name.into(),
            sha256: sha256.into(),
            file,
        })
    }

    /// Those of this app go: it holds none any more.
    pub(crate) fn drops(&self, name: &str) {
        self.goes(|view| *view.name == *name);
    }

    /// Those of all other apps than these go: they are not in the mesh.
    pub(crate) fn only(&self, names: &BTreeSet<&str>) {
        self.goes(|view| !names.contains(&*view.name));
    }

    fn goes(&self, which: impl Fn(&View) -> bool) {
        for view in self.all().into_iter().filter(which) {
            // One that is being read stays until the next time.
            let _ = std::fs::remove_file(view.file);
        }
    }

    /// Deletes them all: the box is a mesh's no more.
    pub(crate) fn forget(dir: &Path) -> Result<(), String> {
        let dir = dir.join(DIR);
        match std::fs::remove_dir_all(&dir) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(format!("{}: {e}", dir.display())),
            _ => Ok(()),
        }
    }
}

/// An app's name in the mesh as its Deployment may have it, which is one that may be in a file's.
fn is_name(name: &str) -> bool {
    let letter = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    (1..=63).contains(&name.len()) && name.bytes().all(letter)
}

fn is_hash(text: &str) -> bool {
    let digit = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    text.len() == 64 && text.bytes().all(digit)
}

/// What an app answers when it is asked for its view.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Says {
    /// It is the one that is held.
    Same,
    /// It holds one: its hash, and how many bytes it is.
    Holds(String, usize),
    /// It holds none.
    No,
    /// There is nothing at that path, by the app's word, or no app of that name, by the box's: its port says that of one it
    /// has not been told of yet, in the same status.
    Missing,
    /// Whoever answered is not the app: nothing is known.
    Nothing,
}

/// Many a server answers any path, with its first page or a page that says it has none: only what is said as
/// decision 0105 has it is a view.
fn says(answer: &Answer) -> Says {
    match answer.status {
        304 => return Says::Same,
        200 => {}
        408 | 429 | 500.. => return Says::Nothing,
        400.. => return Says::Missing,
        _ => return Says::No,
    }
    let tag = answer.text("etag").unwrap_or_default();
    let tag = tag
        .strip_prefix('"')
        .and_then(|tag| tag.strip_suffix('"'))
        .filter(|tag| is_hash(tag));
    let wasm = answer.text("content-type") == Some("application/wasm");
    let long = answer.text("content-length").and_then(|n| n.parse().ok());
    match (tag, wasm, long) {
        (Some(tag), true, Some(long)) => Says::Holds(tag.to_owned(), long),
        _ => Says::No,
    }
}

/// Where a browser of this machine finds an app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct At {
    /// The box's port.
    pub(crate) port: SocketAddr,
    /// `http://noticeboard.localhost:47080/`, as it is opened.
    pub(crate) page: String,
}

/// An answer of which the head has come.
struct Head {
    status: u16,
    says: Says,
    stream: TcpStream,
    /// What came of the body with it.
    first: Vec<u8>,
}

impl At {
    /// Asks for what is at `path`, all of it or its head alone, of whoever has the view of the hash `held`. The answer's head
    /// must have come before `until`.
    fn asks(
        &self,
        method: &str,
        path: &str,
        held: Option<&str>,
        until: Instant,
    ) -> std::io::Result<Head> {
        let wrong = |why| std::io::Error::other(format!("{why:?}"));
        let left = || {
            let left = until.saturating_duration_since(Instant::now());
            (!left.is_zero()).then_some(left).ok_or(ErrorKind::TimedOut)
        };
        let page = self.page.trim_end_matches('/');
        let target = Target::parse(&format!("{page}{path}")).map_err(wrong)?;
        let held = held.map(|hash| ("If-None-Match".into(), format!("\"{hash}\"").into_bytes()));
        let fields: Vec<_> = held.into_iter().collect();
        let head = request_head_as(Form::Origin, method, &target, &fields, 0).map_err(wrong)?;
        let mut stream = TcpStream::connect_timeout(&self.port, left()?)?;
        stream.set_write_timeout(Some(left()?))?;
        stream.write_all(&head)?;
        let (mut came, mut next) = (Vec::new(), [0; 16 * 1024]);
        loop {
            stream.set_read_timeout(Some(left()?))?;
            let n = stream.read(&mut next)?;
            came.extend_from_slice(next.get(..n).unwrap_or_default());
            // The head alone: a view is longer than what that crate reads whole.
            if let Some((answer, end)) = answer(&came, n == 0, Asked::Head).map_err(wrong)? {
                return Ok(Head {
                    status: answer.status,
                    says: says(&answer),
                    stream,
                    first: came.split_off(end),
                });
            }
        }
    }

    /// Whether the app holds a view; none where it did not say.
    pub(crate) fn holds(&self) -> Option<bool> {
        let until = Instant::now() + PATIENT;
        match self.asks("HEAD", VIEW, None, until).ok()?.says {
            Says::Holds(..) | Says::Same => Some(true),
            Says::No => Some(false),
            Says::Missing => self.has_none(until).then_some(false),
            Says::Nothing => None,
        }
    }

    /// Whether the app itself says that nothing is where its view would be, after somebody did. The box says that of a name it
    /// does not know, and says it of every path. So the app is there once its page is, and what is said then is its own word.
    fn has_none(&self, until: Instant) -> bool {
        let page = self.asks("GET", "/", None, until);
        let there =
            page.is_ok_and(|head| !matches!(head.status, 400 | 404 | 408 | 421 | 429 | 500..));
        there
            && self
                .asks("HEAD", VIEW, None, until)
                .is_ok_and(|head| matches!(head.says, Says::Missing | Says::No))
    }
}

impl Head {
    /// The bytes, `long` of them, whose hash is `sha256`.
    fn takes(self, sha256: &str, long: usize) -> Result<Vec<u8>, String> {
        let cut = || "Not all of it arrived. Open it once more.".to_owned();
        let mut bytes = self.first;
        let more = long.saturating_sub(bytes.len());
        if bytes.try_reserve_exact(more).is_err() {
            return Err("It is too large for this device.".to_owned());
        }
        let timed = self.stream.set_read_timeout(Some(NEXT));
        let read = timed.and_then(|()| (&self.stream).take(more as u64).read_to_end(&mut bytes));
        if read.is_err() || bytes.len() != long {
            return Err(cut());
        }
        // What came is what the app says it is.
        (hex(&Sha256::digest(&bytes)) == sha256)
            .then_some(bytes)
            .ok_or_else(cut)
    }
}

/// What came of asking an app for its view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Came {
    /// This one opens.
    View(View),
    /// It holds none.
    No,
    /// It said nothing, and none is held.
    Nothing,
    /// What it holds is not to be opened, and why, in a sentence.
    Not(String),
}

impl Views {
    /// Asks the app of this name `at` its address for its view, and has it here: the one that is held if it is still that,
    /// or if the app does not answer. A new one is weighed first, by the sentence that `weighs` has against it. An app that is
    /// known to draw and of which none is held is waited for, `waits`. That there is none is taken from the app alone.
    pub(crate) fn comes(
        &self,
        name: &str,
        at: &At,
        waits: bool,
        weighs: &dyn Fn(&[u8]) -> Result<(), String>,
    ) -> Came {
        if !is_name(name) {
            return Came::No;
        }
        let held = self.held(name);
        let hash = held.as_ref().map(|view| &*view.sha256);
        let until = Instant::now() + if waits { PATIENT } else { SOON };
        let head = at.asks("GET", VIEW, hash, until);
        let mut says = head
            .as_ref()
            .map_or(Says::Nothing, |head| head.says.clone());
        // Of one that is not known to draw nothing hangs on whose word it is: its page opens.
        if says == Says::Missing {
            let none = (held.is_some() || waits) && at.has_none(until);
            says = if none { Says::No } else { Says::Nothing };
        }
        let same = says == Says::Nothing
            || says == Says::Same
            || matches!(&says, Says::Holds(new, _) if hash == Some(&**new));
        match (says, head, held) {
            (_, _, Some(held)) if same => Came::View(held),
            (Says::Holds(sha256, long), Ok(head), held) => match head.takes(&sha256, long) {
                Ok(bytes) => match weighs(&bytes) {
                    Err(why) => Came::Not(why),
                    Ok(()) => match self.puts(name, &sha256, &bytes) {
                        Ok(view) => Came::View(view),
                        Err(error) => Came::Not(format!("It was not kept here: {error}")),
                    },
                },
                // The way to it was lost, and there is one to open.
                Err(why) => held.map_or(Came::Not(why), Came::View),
            },
            (Says::No, ..) => {
                self.drops(name);
                Came::No
            }
            _ => Came::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread::JoinHandle;

    const PAGE: &str = "Content-Type: text/html\r\n";

    fn holds(bytes: &[u8]) -> String {
        let tag = hex(&Sha256::digest(bytes));
        format!("ETag: \"{tag}\"\r\nContent-Type: application/wasm\r\n")
    }

    /// Answers one request with each of these, in order.
    fn answers(all: Vec<Vec<u8>>) -> (At, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap();
        let one = move |answer: Vec<u8>| {
            let (mut stream, _) = listener.accept().unwrap();
            let (mut asked, mut next) = (Vec::new(), [0; 1024]);
            while !asked.ends_with(b"\r\n\r\n") {
                let n = stream.read(&mut next).unwrap();
                asked.extend_from_slice(&next[..n]);
            }
            let _ = stream.write_all(&answer);
            String::from_utf8(asked).unwrap()
        };
        let asked = std::thread::spawn(move || all.into_iter().map(one).collect());
        let page = format!("http://sparks.localhost:{}/", port.port());
        (At { port, page }, asked)
    }

    fn answer_of(status: u16, fields: &str, body: &[u8], long: usize) -> Vec<u8> {
        let head = format!("HTTP/1.1 {status} \r\n{fields}Content-Length: {long}\r\n\r\n");
        [head.as_bytes(), body].concat()
    }

    /// An app that answers one request with these.
    fn app(status: u16, fields: &str, body: &[u8], long: usize) -> (At, JoinHandle<String>) {
        let (at, asked) = answers(vec![answer_of(status, fields, body, long)]);
        let first = std::thread::spawn(move || asked.join().unwrap().remove(0));
        (at, first)
    }

    /// These statuses, each with a page: what is said of a view, of the app's page, and of a view again.
    fn pages(statuses: &[u16]) -> (At, JoinHandle<Vec<String>>) {
        let page = |status: &u16| answer_of(*status, PAGE, b"no such name here\n", 18);
        answers(statuses.iter().map(page).collect())
    }

    fn views(name: &str) -> Views {
        let dir = std::env::temp_dir().join(format!("bramble-views-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Views::of(&dir)
    }

    fn good(_: &[u8]) -> Result<(), String> {
        Ok(())
    }

    #[test]
    fn only_what_is_said_as_a_view_is_one() {
        let is = |status, fields: &str| {
            let (at, asked) = app(status, fields, b"", 5);
            let holds = at.holds();
            let asked = asked.join().unwrap();
            assert!(asked.starts_with("HEAD /view.wasm HTTP/1.1\r\n"), "{asked}");
            assert!(asked.contains("\r\nHost: sparks.localhost:"), "{asked}");
            holds
        };
        assert_eq!(is(200, &holds(b"bytes")), Some(true));
        // A server with one page for every path, and one that says so of what it does not have.
        assert_eq!(is(200, PAGE), Some(false));
        assert_eq!(
            is(200, "ETag: \"5f\"\r\nContent-Type: application/wasm\r\n"),
            Some(false)
        );
        let page = holds(b"bytes").replace("application/wasm", "text/html");
        assert_eq!(is(200, &page), Some(false));
        // The box answers for an app that it does not reach.
        assert_eq!(is(502, PAGE), None);
    }

    /// The box's port answers 404 to every path of a name that it has not been told of yet, and 421 to a name that is none.
    #[test]
    fn a_no_is_the_apps_own_or_it_is_none() {
        let views = views("whose");
        let held = views.puts("sparks", &"5b8e13f2".repeat(8), b"x").unwrap();
        for (statuses, holds) in [
            (&[404, 404][..], None),
            (&[421, 421], None),
            (&[404, 503], None),
            // It was told of the name in between: only what is said after that is the app's.
            (&[404, 200, 502], None),
            (&[404, 200, 404], Some(false)),
            (&[405, 401, 405], Some(false)),
        ] {
            let (at, asked) = pages(statuses);
            assert_eq!(at.holds(), holds, "{statuses:?}");
            assert_eq!(asked.join().unwrap().len(), statuses.len());
            if holds.is_none() {
                let (at, asked) = pages(statuses);
                let came = views.comes("sparks", &at, false, &good);
                assert_eq!(came, Came::View(held.clone()), "{statuses:?}");
                asked.join().unwrap();
                assert_eq!(views.held("sparks"), Some(held.clone()));
            }
        }
        // Of one that nobody knows to draw it is asked no further: its page opens.
        let (at, asked) = pages(&[404]);
        assert_eq!(views.comes("notes", &at, false, &good), Came::Nothing);
        asked.join().unwrap();
        // It was said to draw, and says itself that it does no more.
        let (at, asked) = pages(&[404, 200, 404]);
        assert_eq!(views.comes("notes", &at, true, &good), Came::No);
        asked.join().unwrap();
        // The app has one page for every path now, which is a No by itself.
        let (at, asked) = pages(&[200]);
        assert_eq!(views.comes("sparks", &at, false, &good), Came::No);
        asked.join().unwrap();
        assert_eq!(views.held("sparks"), None);
    }

    #[test]
    fn a_new_version_is_taken_and_the_old_one_goes() {
        let views = views("versions");
        let comes = |status, bytes: &[u8]| {
            let (at, asked) = app(status, &holds(bytes), bytes, bytes.len());
            (
                views.comes("sparks", &at, true, &good),
                asked.join().unwrap(),
            )
        };
        // Longer than what is read of an answer at once.
        let long = vec![7; 2_000_000];
        let (first, asked) = comes(200, &long);
        let Came::View(first) = first else {
            panic!("{first:?}")
        };
        assert!(!asked.contains("If-None-Match"), "{asked}");
        assert_eq!(std::fs::read(&first.file).unwrap(), long);
        assert_eq!(first.place(), "mesh-sparks");
        assert_eq!(views.held("sparks"), Some(first.clone()));
        let (same, asked) = comes(304, b"");
        assert_eq!(same, Came::View(first.clone()));
        assert!(
            asked.contains(&format!("If-None-Match: \"{}\"", first.sha256)),
            "{asked}"
        );
        let (second, _) = comes(200, b"second");
        let Came::View(second) = second else {
            panic!("{second:?}")
        };
        assert_eq!(views.all(), std::slice::from_ref(&second));
        // Nobody answers, the box answers for it, or it is cut short: what is here opens.
        let (at, asked) = app(503, PAGE, b"", 0);
        assert_eq!(
            views.comes("sparks", &at, true, &good),
            Came::View(second.clone())
        );
        asked.join().unwrap();
        assert_eq!(
            views.comes("sparks", &at, false, &good),
            Came::View(second.clone())
        );
        let (at, asked) = app(200, &holds(b"third"), b"thi", 5);
        assert_eq!(
            views.comes("sparks", &at, true, &good),
            Came::View(second.clone())
        );
        asked.join().unwrap();
        // It is a page from now on.
        let (at, asked) = pages(&[404, 200, 404]);
        assert_eq!(views.comes("sparks", &at, true, &good), Came::No);
        asked.join().unwrap();
        assert_eq!(views.all(), []);
        assert_eq!(views.comes("sparks", &at, false, &good), Came::Nothing);
    }

    #[test]
    fn one_that_lies_is_refused_in_words() {
        let views = views("lies");
        // Not the bytes it says.
        let (at, asked) = app(200, &holds(b"these"), b"those", 5);
        let came = views.comes("sparks", &at, true, &good);
        assert_eq!(
            came,
            Came::Not("Not all of it arrived. Open it once more.".into())
        );
        asked.join().unwrap();
        let (at, asked) = app(200, &holds(b"these"), b"these", 5);
        let came = views.comes("sparks", &at, true, &|_| Err("It is no app.".into()));
        assert_eq!(came, Came::Not("It is no app.".into()));
        asked.join().unwrap();
        assert_eq!(views.all(), []);
    }

    #[test]
    fn those_of_apps_that_are_gone_go() {
        let views = views("gone");
        let hash = "5b8e13f2".repeat(8);
        for name in ["sparks", "clover"] {
            views.puts(name, &hash, b"x").unwrap();
        }
        views.only(&BTreeSet::from(["clover", "notes"]));
        let left: Vec<_> = views.all().into_iter().map(|view| view.name).collect();
        assert_eq!(left, ["clover".into()]);
        assert_eq!(views.held("sparks"), None);
        assert!(!is_name("../a") && !is_name("") && !is_name("A"));
    }
}
