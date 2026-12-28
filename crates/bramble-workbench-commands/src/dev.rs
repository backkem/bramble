//! Projects, each with the development environment that knows its kind (decision 0117): machines beside this workbench,
//! which are sent a project's files and answer in their own words. What each says of itself is in [`ENVIRONMENTS`].
//!
//! ```text
//! dev                              which environments are here, and which one the folder this is said in belongs to
//! dev check | test [ARGS]          the environment's own words, and its exit code
//! dev build [--no-source] [-o FILE]   the app, <project>.wasm unless told: what a box runs. The project's text is in
//!                                  it (decision 0111), and goes where it goes, unless told not to
//! dev guide [TOPIC]                how a project of this kind is written; without a topic, which there are
//! dev source FILE.wasm [FOLDER]    the text in an app, whichever environment made it: listed, or laid out in a new folder
//! dev page VIEW.wasm [-o FILE]     a view made elsewhere, with a page around it: an app too
//! dev which [FOLDER]               the environment and the project's name, in two words
//! ```
//!
//! `-e NAME` after `dev`: that environment, whatever the folder is. Called by an environment's name it is `dev -e` of that.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read as _, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use bramble_devenv::Devenv;

use crate::deploy::Node;
use crate::tools::{Done, End, Room, To, UNAVAILABLE, USAGE, curl, no, sha256, text};

/// Where the box writes what each environment beside this machine says of itself, a file for each by its name.
/// `$DEVENVS` is another place.
pub const ENVIRONMENTS: &str = "/etc/devenv";

/// How long an environment is waited for in silence.
const SILENT: Duration = Duration::from_secs(15);
/// The field by which this side says that it runs a project's tests as an app, if they can be one (decision 0122).
const APART: &str = "bramble-tests: app";
/// What it answers when its last words were cut off.
const CUT_OFF: u8 = 70;

/// Which environments there are and how each is used, and what the folder this is said in belongs to: what `dev` alone
/// says.
///
/// # Errors
/// There is none, and what to do about it.
pub fn list() -> Result<String, String> {
    match Dev::new("dev", None).and_then(|dev| dev.lists()) {
        Ok(said) => Ok(said),
        Err(End::Said(_, why)) => Err(why),
        Err(End::Code(_)) => Err(String::new()),
    }
}

/// The command by this name; `None` if it is neither `dev` nor an environment.
pub(crate) fn dev(name: &str, args: &[String]) -> Option<Done> {
    let one = (name != "dev").then(|| name.to_owned());
    match Dev::new(name, one) {
        Ok(dev) if name == "dev" || dev.all.iter().any(|d| d.name == name) => Some(dev.does(args)),
        Ok(_) => None,
        Err(end) => Some(Err(end)),
    }
}

/// The command, as it was called.
pub(crate) struct Dev {
    me: String,
    /// The one environment it is for, if that was said.
    one: Option<String>,
    all: Vec<Devenv>,
    /// The folder it is said in.
    at: PathBuf,
}

/// A folder that one of them knows.
pub(crate) struct Project<'a> {
    pub(crate) env: &'a Devenv,
    root: PathBuf,
    pub(crate) name: String,
}

impl Dev {
    pub(crate) fn new(me: &str, one: Option<String>) -> Done<Dev> {
        let from = std::env::var_os("DEVENVS").unwrap_or_else(|| ENVIRONMENTS.into());
        let mut all = Vec::new();
        for entry in fs::read_dir(from).into_iter().flatten().flatten() {
            // The box writes them; what is no such text is none.
            all.extend(Devenv::parse(&text(&entry.path())));
        }
        all.sort_by(|a, b| a.name.cmp(&b.name));
        let (me, at) = (me.to_owned(), std::env::current_dir()?);
        Ok(Dev { me, one, all, at })
    }

    /// The same, said in this folder.
    pub(crate) fn at(mut self, folder: &Path) -> Done<Dev> {
        self.at = fs::canonicalize(self.at.join(folder))?;
        Ok(self)
    }

    fn does(mut self, args: &[String]) -> Done {
        let mut args = args;
        if let [flag, rest @ ..] = args
            && flag == "-e"
        {
            self.one = rest.first().filter(|one| !one.is_empty()).cloned();
            args = rest.get(1..).unwrap_or_default();
        }
        let Some((verb, args)) = args.split_first() else {
            To::Out.say(self.lists()?.as_bytes());
            return Ok(());
        };
        match verb.as_str() {
            "which" => {
                let folder = args.first().map_or(".", String::as_str);
                let found = self.project(Path::new(folder))?;
                println!("{} {}", found.env.name, found.name);
                Ok(())
            }
            "guide" => self.guide(args),
            "source" => match args {
                [app] => self.source(Path::new(app), None, To::Out),
                [app, folder] => self.source(Path::new(app), Some(folder), To::Out),
                _ => no(USAGE, "source FILE.wasm [FOLDER]"),
            },
            "page" => {
                let view = args.first().map_or("", String::as_str);
                let rest = args.get(1..).unwrap_or_default();
                self.page(Path::new(view), &self.pager(view)?, rest)
            }
            _ => self.sends(verb, args),
        }
    }

    /// Those it may be about: all, or the one that was said.
    fn some(&self) -> impl Iterator<Item = &Devenv> {
        let one = self.one.as_deref();
        (self.all.iter()).filter(move |env| one.is_none_or(|one| one == env.name))
    }

    /// Fails unless there is one it may be about.
    fn any(&self) -> Done {
        if self.all.is_empty() {
            return no(
                UNAVAILABLE,
                "no development environment is beside this workbench; the box's owner installs one: brambled ctl <box dir> devenv add <file.wasm>",
            );
        }
        match &self.one {
            Some(one) if self.some().next().is_none() => {
                let all: Vec<_> = self.all.iter().map(|env| &*env.name).collect();
                let all = all.join(" ");
                no(
                    UNAVAILABLE,
                    format!("no environment {one} here; there is: {all}"),
                )
            }
            _ => Ok(()),
        }
    }

    /// The project that this folder or the nearest above it is.
    fn finds(&self, folder: &Path) -> Done<Option<Project<'_>>> {
        let Ok(from) = fs::canonicalize(self.at.join(folder)) else {
            return no(USAGE, format!("no folder {}", folder.display()));
        };
        for root in from.ancestors() {
            if let Some(env) = self.some().find(|env| root.join(&env.mark).is_file()) {
                let (root, name) = (root.to_owned(), named(root, &env.mark));
                return Ok(Some(Project { env, root, name }));
            }
        }
        Ok(None)
    }

    pub(crate) fn project(&self, folder: &Path) -> Done<Project<'_>> {
        self.any()?;
        if let Some(found) = self.finds(folder)? {
            return Ok(found);
        }
        let marks: Vec<_> = (self.some())
            .map(|env| format!("{} ({})", env.mark, env.name))
            .collect();
        let marks = marks.join(" ");
        no(
            USAGE,
            format!("this folder and those above it hold no project; one has at its top: {marks}"),
        )
    }

    fn lists(&self) -> Done<String> {
        self.any()?;
        let mut said = String::new();
        for env in &self.all {
            let Devenv {
                name,
                version,
                about,
                mark,
                ..
            } = env;
            let _ = writeln!(said, "{name} {version}: {about}");
            let _ = write!(said, "    a project is a folder with {mark}; ");
            for (verb, _) in &env.verbs {
                let _ = write!(said, "{verb} ");
            }
            let _ = writeln!(said, "by `dev`");
            for (topic, words) in &env.guide {
                let _ = writeln!(said, "    dev -e {name} guide {topic}: {words}");
            }
        }
        if let Ok(Some(Project { env, root, name })) = self.finds(Path::new(".")) {
            let root = root.display();
            let _ = writeln!(said, "here: {name}, a project of {}'s in {root}", env.name);
        }
        Ok(said)
    }

    fn guide(&self, args: &[String]) -> Done {
        self.any()?;
        let env = match (&self.one, &*self.all) {
            (Some(_), _) => self.some().next(),
            (None, [one]) => Some(one),
            (None, _) => (self.finds(Path::new("."))?).map(|found| found.env),
        };
        let Some(env) = env else {
            let ways: Vec<_> = (self.all.iter())
                .map(|env| format!("dev -e {} guide", env.name))
                .collect();
            let ways = ways.join(", ");
            return no(USAGE, format!("which? In a project's folder, or: {ways}"));
        };
        if args.is_empty() {
            for (topic, words) in &env.guide {
                println!("{} guide {topic}: {words}", self.me);
            }
            return Ok(());
        }
        let room = Room::new()?;
        let (page, err) = (room.file("page"), room.file("err"));
        let from = format!("{}/guide/-?{}", address(env), query(args));
        if !(curl(&err)?
            .arg("-f")
            .arg("-o")
            .arg(&page)
            .arg(from)
            .status()?)
        .success()
        {
            return no_answer(env, &err);
        }
        match answer(BufReader::new(File::open(page)?), To::Out) {
            Last::Exit(code) => ends(code),
            Last::Tests(_) => ends(CUT_OFF),
        }
    }

    /// The text in this app: listed, or laid out in a new folder. Any environment will do that has what reads it, a
    /// program for this machine that is run on the file.
    pub(crate) fn source(&self, app: &Path, folder: Option<&str>, to: To) -> Done {
        self.any()?;
        let room = Room::new()?;
        let (reader, err) = (room.file("reader"), room.file("err"));
        let (mut silent, mut answered) = (None, false);
        for env in self.some() {
            let from = format!("{}/reader/-", address(env));
            let got = curl(&err)?
                .arg("-f")
                .arg("-o")
                .arg(&reader)
                .arg(from)
                .status()?;
            if !got.success() {
                match text(&err).contains("curl: (22)") {
                    true => answered = true,
                    false => silent = Some(env),
                }
                continue;
            }
            answered = true;
            let mut head = [0; 4];
            if File::open(&reader)?.read_exact(&mut head).is_err() || head != *b"\x7fELF" {
                continue;
            }
            fs::set_permissions(&reader, fs::Permissions::from_mode(0o755))?;
            let mut read = Command::new(&reader);
            read.arg("source").arg(app).args(folder).stdout(to.stdio());
            let code = read.status()?.code().unwrap_or(1);
            return ends(u8::try_from(code).unwrap_or(1));
        }
        match silent {
            Some(env) if !answered => no_answer(env, &err),
            _ => no(
                UNAVAILABLE,
                "no environment here has a program for this machine that reads the text in an app",
            ),
        }
    }

    /// Who puts a page around a view: the one that says so by its verbs, or that explains how a view is written.
    fn pager(&self, view: &str) -> Done<Devenv> {
        let says = |of: &[(String, String)], what: &str| of.iter().any(|(word, _)| word == what);
        let can = |env: &&Devenv| says(&env.verbs, "page") || says(&env.guide, "view");
        let who = match &self.one {
            Some(_) => {
                self.any()?;
                self.some().next()
            }
            None => self.all.iter().find(can),
        };
        let name = Path::new(view).file_name();
        let name = name.map_or("it".into(), |name| name.to_string_lossy());
        who.cloned().ok_or_else(|| {
            let why = format!(
                "nothing here puts a page around a view; {name} opens as it is where views do"
            );
            End::Said(USAGE, why)
        })
    }

    fn page(&self, view: &Path, env: &Devenv, args: &[String]) -> Done {
        if !self.at.join(view).is_file() {
            return no(USAGE, format!("no file {}", view.display()));
        }
        let file = self.output("page", "paged", args)?;
        self.pages(env, view, &file, To::Out).map(|_| ())
    }

    /// An app made of this view, in `file`; its SHA-256.
    pub(crate) fn paged(&self, view: &Path, file: &Path, to: To) -> Done<String> {
        self.pages(&self.pager(&view.to_string_lossy())?, view, file, to)
    }

    fn pages(&self, env: &Devenv, view: &Path, file: &Path, to: To) -> Done<String> {
        let room = Room::new()?;
        let key = key("paged", &self.at)?;
        let sent = self.at.join(view);
        self.asks(env, &room, "page", &key, &sent, &[], to)?;
        self.fetches(env, &room, &key, file, to)
    }

    /// Where an app of this name goes: the file after `-o`, or one by its name here.
    fn output(&self, verb: &str, name: &str, args: &[String]) -> Done<PathBuf> {
        match args {
            [] => Ok(self.at.join(format!("{name}.wasm"))),
            [flag, file] if flag == "-o" => Ok(self.at.join(file)),
            _ => no(
                USAGE,
                format!("{verb} takes -o FILE and nothing else, build --no-source before it"),
            ),
        }
    }

    /// One of the environment's own words, for the project here.
    fn sends(&self, verb: &str, args: &[String]) -> Done {
        self.any()?;
        let found = match self.finds(Path::new("."))? {
            Some(found) => found,
            None => self.project(Path::new("."))?,
        };
        let env = found.env;
        has(env, verb)?;
        if verb == "build" {
            let bare = args.first().is_some_and(|arg| arg == "--no-source");
            let file = self.output(verb, &found.name, &args[usize::from(bare)..])?;
            return self.builds(&found, bare, &file, To::Out).map(|_| ());
        }
        let room = Room::new()?;
        let sent = packed(&room, &found.root)?;
        let key = key(&found.name, &found.root)?;
        if verb == "test"
            && let Ok(node) = Node::asked("dev")
        {
            return self.tests(&node, &found, &room, &key, &sent, args);
        }
        self.asks(env, &room, verb, &key, &sent, args, To::Out)
    }

    /// A project's tests: those that can be an app on the box's mesh, and the others where the project is built.
    fn tests(
        &self,
        node: &Node,
        found: &Project<'_>,
        room: &Room,
        key: &str,
        sent: &Path,
        args: &[String],
    ) -> Done {
        let (env, me, to) = (found.env, &self.me, To::Out);
        let Last::Tests(count) = self.asked(env, room, "test", key, sent, args, to, true)? else {
            return Ok(());
        };
        let (app, hash) = got(env, room, "tests", key)?;
        eprintln!("{me}: {count} tests run as an app on this box's mesh");
        let table = room.file("table");
        match crate::deploy::tests(node, &found.name, &app, &hash, &table) {
            Ok(None) => {}
            Ok(Some(why)) => eprintln!("{me}: they did not all have their turn: {why}"),
            Err(End::Said(_, why)) => {
                eprintln!("{me}: they do not run as an app, so where the project is built: {why}");
                return self.asks(env, room, "test", key, sent, args, to);
            }
            Err(end) => return Err(end),
        }
        self.asks(env, room, "tests", key, &table, &[], to)
    }

    /// The app of this project, in `file`; its SHA-256.
    pub(crate) fn builds(
        &self,
        found: &Project<'_>,
        bare: bool,
        file: &Path,
        to: To,
    ) -> Done<String> {
        let Project { env, root, name } = found;
        has(env, "build")?;
        let room = Room::new()?;
        let sent = packed(&room, root)?;
        let key = key(name, root)?;
        let args: &[String] = if bare {
            &["--no-source".to_owned()]
        } else {
            &[]
        };
        self.asks(env, &room, "build", &key, &sent, args, to)?;
        self.fetches(env, &room, &key, file, to)
    }

    /// Sends `sent` to be checked, tested or made something of, and says what the environment says of it as it comes.
    #[allow(clippy::too_many_arguments)]
    fn asks(
        &self,
        env: &Devenv,
        room: &Room,
        verb: &str,
        key: &str,
        sent: &Path,
        args: &[String],
        to: To,
    ) -> Done {
        self.asked(env, room, verb, key, sent, args, to, false)?;
        Ok(())
    }

    /// The same; if it is `apart`, the last word may be that the tests are an app now.
    #[allow(clippy::too_many_arguments)]
    fn asked(
        &self,
        env: &Devenv,
        room: &Room,
        verb: &str,
        key: &str,
        sent: &Path,
        args: &[String],
        to: To,
        apart: bool,
    ) -> Done<Last> {
        let (body, err) = (room.file("sent"), room.file("err"));
        let mut base64 = Command::new("base64");
        (base64.stdin(File::open(sent)?)).stdout(File::create(&body)?);
        if !base64.status()?.success() {
            return no(1, "base64 could not read what is to be sent");
        }
        // Says so once if it takes long; ends unheard with the other end.
        let (done, waits) = channel::<()>();
        let me = self.me.clone();
        std::thread::spawn(move || {
            if waits.recv_timeout(SILENT) == Err(RecvTimeoutError::Timeout) {
                eprintln!("{me}: still at it; a project's first test and build may take longest");
            }
        });
        let mut data = std::ffi::OsString::from("@");
        data.push(&body);
        let mut asks = curl(&err)?;
        asks.args([
            "-N",
            "-f",
            "-H",
            "Content-Type: text/plain",
            "--data-binary",
        ]);
        asks.arg(data);
        if apart {
            asks.args(["-H", APART]);
        }
        asks.arg(format!("{}/{verb}/{key}?{}", address(env), query(args)));
        let mut asks = asks.stdout(Stdio::piped()).spawn()?;
        let last = match asks.stdout.take() {
            Some(said) => answer(BufReader::new(said), to),
            None => Last::Exit(CUT_OFF),
        };
        asks.wait()?;
        drop(done);
        match last {
            Last::Exit(CUT_OFF) => {}
            Last::Exit(code) => return ends(code).map(|()| last),
            Last::Tests(_) if apart => return Ok(last),
            Last::Tests(_) => return no(1, "it speaks of tests that nobody asked it for"),
        }
        let why = text(&err);
        if why.contains("curl: (6)") || why.contains("curl: (7)") {
            return no_answer(env, &err);
        }
        no(
            UNAVAILABLE,
            format!(
                "{} stopped before it was done: a test or a program that never ends stops the whole machine. It starts again by itself in a moment",
                env.name
            ),
        )
    }

    /// Fetches what was made under this key into `file`.
    fn fetches(&self, env: &Devenv, room: &Room, key: &str, file: &Path, to: To) -> Done<String> {
        let (app, hash) = got(env, room, "app", key)?;
        let size = fs::copy(&app, file)?;
        let line = format!("{}: {size} bytes, sha256:{hash}\n", file.display());
        to.say(line.as_bytes());
        Ok(hash)
    }
}

/// How the words of an environment end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Last {
    /// `exit <code>`; [`CUT_OFF`] if they end in the middle.
    Exit(u8),
    /// `tests <count>`: so many tests are an app now, and how they went is not known yet.
    Tests(u32),
}

/// What was made under this key, in a file of the room's, and its SHA-256.
fn got(env: &Devenv, room: &Room, what: &str, key: &str) -> Done<(PathBuf, String)> {
    let (head, app, err) = (room.file("head"), room.file("app"), room.file("err"));
    let mut asks = curl(&err)?;
    asks.arg("-f").arg("-D").arg(&head).arg("-o").arg(&app);
    if !(asks
        .arg(format!("{}/{what}/{key}", address(env)))
        .status()?)
    .success()
    {
        let why = format!("the app did not arrive: {}", text(&err).trim_end());
        return no(UNAVAILABLE, why);
    }
    // Its hash, which an environment may say: 15 MB take a program here seconds. A box takes no app under a wrong one.
    let hash = match text(&head).lines().find_map(tagged) {
        Some(hash) => hash,
        None => sha256(&app)?,
    };
    Ok((app, hash))
}

/// Fails unless this word is one of the environment's own.
fn has(env: &Devenv, verb: &str) -> Done {
    if env.verbs.iter().any(|(word, _)| word == verb) {
        return Ok(());
    }
    let words: Vec<_> = env.verbs.iter().map(|(word, _)| &**word).collect();
    let words = words.join(", ");
    match verb {
        "build" => no(
            UNAVAILABLE,
            format!("{} makes no app here; it has {words}", env.name),
        ),
        _ => no(USAGE, format!("{words}, source or guide, not {verb}")),
    }
}

/// Where an environment answers.
fn address(env: &Devenv) -> String {
    format!("http://{}:{}{}", env.name, env.port, env.path)
}

fn no_answer<T>(env: &Devenv, err: &Path) -> Done<T> {
    let (name, why) = (&env.name, text(err));
    let why = why.trim_end();
    no(
        UNAVAILABLE,
        format!(
            "{name} does not answer now: {why}. It is ready a minute or two after the box started"
        ),
    )
}

/// An exit code that was explained already.
fn ends(code: u8) -> Done {
    if code == 0 {
        Ok(())
    } else {
        Err(End::Code(code))
    }
}

/// The hash in a line `ETag: "sha256:<64 hexadecimal digits>"`.
fn tagged(line: &str) -> Option<String> {
    let (name, tag) = line.split_once(':')?;
    let hash = tag.trim().strip_prefix("\"sha256:")?.strip_suffix('"')?;
    let digits = hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    (name.eq_ignore_ascii_case("etag") && hash.len() == 64 && digits).then(|| hash.to_owned())
}

/// The arguments as a query, one after another.
fn query(args: &[String]) -> String {
    let args: Vec<_> = (args.iter())
        .map(|arg| arg.replace(' ', "%20").replace('/', "%2F"))
        .collect();
    args.join("&")
}

/// Says the environment's words but the last line, which is the answer.
fn answer(mut from: impl BufRead, to: To) -> Last {
    let mut held: Option<Vec<u8>> = None;
    loop {
        let mut line = Vec::new();
        match from.read_until(b'\n', &mut line) {
            Ok(1..) => {}
            _ => break,
        }
        if let Some(said) = held.replace(line) {
            to.say(&said);
        }
    }
    let Some(last) = held else {
        return Last::Exit(CUT_OFF);
    };
    let said = last.strip_suffix(b"\n").unwrap_or(&last);
    let number = |word: &[u8]| {
        let digits = str::from_utf8(said.strip_prefix(word)?).ok()?;
        let digits = Some(digits).filter(|d| d.bytes().all(|b| b.is_ascii_digit()))?;
        digits.parse::<u32>().ok()
    };
    if let Some(code) = number(b"exit ") {
        return Last::Exit(u8::try_from(code).unwrap_or(1));
    }
    if let Some(count) = number(b"tests ") {
        return Last::Tests(count);
    }
    to.say(&last);
    Last::Exit(CUT_OFF)
}

/// A project's own name: the first `name: "..."` or `"name": "..."` of its mark; else its folder's.
fn named(root: &Path, mark: &str) -> String {
    let text = text(&root.join(mark));
    let said = text.match_indices("name").find_map(|(at, word)| {
        let rest = &text[at + word.len()..];
        let rest = rest
            .strip_prefix('"')
            .unwrap_or(rest)
            .trim_start_matches(' ');
        let rest = rest.strip_prefix(':')?.trim_start_matches(' ');
        let (name, _) = rest.strip_prefix('"')?.split_once('"')?;
        (!name.contains('\n')).then(|| name.to_owned())
    });
    said.filter(|name| !name.is_empty()).unwrap_or_else(|| {
        let folder = root.file_name().unwrap_or_default().to_string_lossy();
        folder.to_ascii_lowercase().replace(['_', ' '], "-")
    })
}

/// What an environment keeps a project by: its name, and this folder of this home, so that another of the same name
/// is another.
fn key(name: &str, root: &Path) -> Done<String> {
    let (home, _) = crate::first::places();
    let file = home.join(".devenv-id");
    if text(&file).is_empty() {
        let mut random = [0; 16];
        File::open("/dev/urandom")?.read_exact(&mut random)?;
        let id: String = random.iter().map(|b| format!("{b:02x}")).collect();
        // Without a home that lasts it is kept by its name and folder alone.
        let _ = fs::write(&file, id + "\n");
    }
    let of = format!("{} {}\n", text(&file).trim_end(), root.display());
    let mut sum = Command::new("sha256sum");
    let mut sum = (sum.stdin(Stdio::piped()).stdout(Stdio::piped())).spawn()?;
    if let Some(mut to) = sum.stdin.take() {
        to.write_all(of.as_bytes())?;
    }
    let said = String::from_utf8_lossy(&sum.wait_with_output()?.stdout).into_owned();
    let Some(hash) = said.get(..12) else {
        return no(1, "sha256sum gave no hash");
    };
    Ok(format!("{name}.{hash}"))
}

/// A project's files in one: all but hidden ones at its top, and modules.
fn packed(room: &Room, root: &Path) -> Done<PathBuf> {
    let mut files = Vec::new();
    under(root, Path::new("."), &mut files)?;
    let to = room.file("tar");
    let mut tar = Command::new("tar");
    tar.current_dir(root).arg("-cf").arg(&to).args(&files);
    if tar.status()?.success() {
        Ok(to)
    } else {
        no(USAGE, "tar could not pack the project")
    }
}

fn under(root: &Path, folder: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut entries: Vec<_> = fs::read_dir(root.join(folder))?.collect::<Result<_, _>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name();
        if folder == Path::new(".") && name.as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let (path, kind) = (folder.join(&name), entry.file_type()?);
        if kind.is_dir() {
            under(root, &path, files)?;
        } else if kind.is_file() && !name.as_encoded_bytes().ends_with(b".wasm") {
            files.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_is_called_as_its_mark_says_or_as_its_folder() {
        let room = Room::new().unwrap();
        let root = room.file("My_App two");
        fs::create_dir(&root).unwrap();
        let said = |text: &str| {
            fs::write(root.join("mark"), text).unwrap();
            named(&root, "mark")
        };
        assert_eq!(said("package {\n  name: \"notes\",\n"), "notes");
        assert_eq!(said("{ \"name\" : \"jotter\", \"x\": 1 }"), "jotter");
        assert_eq!(said("{ \"names\": [\"a\"], \"name\": \"b\" }"), "b");
        assert_eq!(said("no words of it"), "my-app-two");
        assert_eq!(said("name: \"\""), "my-app-two");
    }

    #[test]
    fn the_last_line_is_the_answer() {
        let of = |said: &[u8]| answer(said, To::Beside);
        assert_eq!(of(b"exit 0\n"), Last::Exit(0));
        assert_eq!(of(b"a word\nexit 3"), Last::Exit(3));
        assert_eq!(of(b"a word\ntests 25\n"), Last::Tests(25));
        for no in [
            &b"exit 0\nexit\n"[..],
            b"exit 1x\n",
            b"exit \n",
            b"tests\n",
            b"tests +2\n",
            b"",
        ] {
            assert_eq!(of(no), Last::Exit(CUT_OFF));
        }
    }

    #[test]
    fn a_hash_is_read_from_its_tag_alone() {
        let hash = "ab".repeat(32);
        assert_eq!(
            tagged(&format!("ETag: \"sha256:{hash}\"")),
            Some(hash.clone())
        );
        assert_eq!(
            tagged(&format!("etag:\"sha256:{hash}\"\r")),
            Some(hash.clone())
        );
        assert_eq!(tagged(&format!("x-tag: \"sha256:{hash}\"")), None);
        assert_eq!(tagged("ETag: \"sha256:ab\""), None);
    }

    #[test]
    fn what_is_hidden_at_the_top_and_what_is_built_stays_here() {
        let room = Room::new().unwrap();
        let root = room.file("");
        for file in [".git/config", "a/.kept", "a/b.txt", "a/b.wasm", "main"] {
            let file = root.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "x").unwrap();
        }
        let mut files = Vec::new();
        under(&root, Path::new("."), &mut files).unwrap();
        assert_eq!(
            files,
            ["./a/.kept", "./a/b.txt", "./main"].map(PathBuf::from)
        );
    }
}
