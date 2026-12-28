//! Apps from this workbench onto the box it is at (decision 0104).
//!
//! ```text
//! deploy [--no-source] [FOLDER | FILE.wasm] [NAME]
//!                                      builds the folder (this one, without a word) with `dev`, whichever
//!                                      development environment is for it (0117), and puts what
//!                                      it made on the box, or puts the file there, an app or a view that draws;
//!                                      the last line, alone on standard output, is the app's address; before
//!                                      it, where the app is as a file, and a view alone (decision 0109). The
//!                                      project's text goes with it (0111), unless told not to
//! source-of NAME | FILE.wasm [FOLDER]  that text, of an app deployed from here or of a file, laid out in a new
//!                                      folder, called as the app is unless told
//! apps                                 the apps deployed from here: name, address, whether it runs or why
//!                                      not, and its file
//! remove NAME                          takes one away; what it stored stays, for an app of that name
//! ```
//!
//! The box's node is at `$BOX`, and knows this workbench by where it is plugged in: there is no key here. It
//! replaces a version once the new one answers; one that does not start is taken back here.

use std::fs::{self, File};
use std::io::Read as _;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::dev::Dev;
use crate::tools::{Done, End, Room, To, UNAVAILABLE, USAGE, curl, holds, no, sha256, text};

/// How many times an app is asked after before it is given up, and how long between two.
const LOOKS: u32 = 360;
const BETWEEN: Duration = Duration::from_millis(500);
/// What a component asks of its host stands at its head, and is looked for there alone.
const HEAD: u64 = 128 * 1024;
/// What every view exports, and what an app with one in it has therefore.
const VIEW: &[u8] = b"bramble:screen/view@";

pub(crate) fn apps() -> Done {
    let node = Node::asked("apps")?;
    let mut lines = node.first.lines();
    let made = field(lines.next().unwrap_or(""), "made");
    if node.first.lines().nth(1).is_none() {
        let most = made.split_once('/').map_or(&*made, |(_, most)| most);
        node.say(&format!("none yet, of {most}"));
    }
    for line in lines {
        let name = field(line, "name");
        let how = match &*field(line, "ready") {
            "0" => format!("does not run: {}", field(line, "why")),
            _ => "runs".to_owned(),
        };
        let (address, file) = (node.address(&name), node.file(&name));
        println!("{name}  {address}  {how}  {file}");
    }
    Ok(())
}

pub(crate) fn source_of(args: &[String]) -> Done {
    let node = Node::asked("source-of")?;
    let Some(of) = args.first().filter(|of| !of.is_empty()) else {
        return no(USAGE, "of which? `apps` lists them; or of a file");
    };
    let mut app = PathBuf::from(of);
    let mut name = stem(&app);
    if !app.is_file() {
        let whole = node.named(of)?;
        if !node.ask("GET", &format!("/_apps/{whole}/image"), None)? {
            return no(1, node.words());
        }
        app = node.room.file(&format!("{whole}.wasm"));
        fs::rename(node.room.file("said"), &app)?;
        name = whole
            .strip_prefix(&node.prefix)
            .unwrap_or(&whole)
            .to_owned();
    }
    node.say(&format!(
        "{}: sha256:{}; if the text in it is its own, building that gives the same",
        app.file_name().unwrap_or_default().to_string_lossy(),
        sha256(&app)?
    ));
    let folder = args.get(1).filter(|to| !to.is_empty()).unwrap_or(&name);
    of_dev(Dev::new("dev", None).and_then(|dev| dev.source(&app, Some(folder), To::Beside)))
}

pub(crate) fn remove(args: &[String]) -> Done {
    let node = Node::asked("remove")?;
    let Some(name) = args.first().filter(|name| !name.is_empty()) else {
        return no(USAGE, "which? `apps` lists them");
    };
    let name = node.named(name)?;
    if !node.ask("DELETE", &format!("/_apps/{name}"), None)? {
        return no(1, node.words());
    }
    node.say(&format!("{name} is gone; what it stored stays"));
    Ok(())
}

pub(crate) fn deploy(args: &[String]) -> Done {
    let node = Node::asked("deploy")?;
    let bare = args.first().is_some_and(|arg| arg == "--no-source");
    let args = &args[usize::from(bare)..];
    let what = Path::new(args.first().map_or(".", String::as_str));
    let called = args.get(1).filter(|name| !name.is_empty()).cloned();
    let folder = what.is_dir();
    let name = if folder {
        let own = of_dev(Dev::new("dev", None).and_then(|dev| Ok(dev.project(what)?.name)))?;
        called.unwrap_or(own)
    } else if !what.is_file() {
        return no(USAGE, format!("no folder or file {}", what.display()));
    } else if bare {
        return no(USAGE, "a file goes as it is; --no-source is for a folder");
    } else {
        called.unwrap_or_else(|| stem(what))
    };
    let name = node.named(&name)?;
    let its = format!("/_apps/{name}");
    // What runs now, to go back to; refused here already if the app is not one of ours.
    let mut old = String::new();
    if node.ask("GET", &its, None)? {
        old = node.field("image");
    } else if node.status() == "403" {
        return no(1, node.words());
    }

    let (mut app, mut hash) = (what.to_owned(), None);
    if folder {
        app = node.room.file("app.wasm");
        let dev = of_dev(Dev::new("dev", None).and_then(|dev| dev.at(what)))?;
        let built = dev.project(Path::new("."));
        let built = built.and_then(|found| dev.builds(&found, bare, &app, To::Beside));
        hash = Some(of_dev(built)?);
    }
    // A view alone draws and answers nobody: a page goes around it. The app made of it holds the same bytes, and is a
    // device.
    if draws(&app)? {
        let paged = node.room.file("paged.wasm");
        let made = Dev::new("dev", None).and_then(|dev| dev.paged(&app, &paged, To::Beside));
        (app, hash) = (paged, Some(of_dev(made)?));
    }
    let hash = match hash {
        Some(hash) => hash,
        None => sha256(&app)?,
    };
    let image = format!("sha256:{hash}");
    if !node.ask("PUT", &format!("/_images/{hash}"), Some((&app, &hash)))? {
        return no(1, format!("the box does not take it: {}", node.words()));
    }
    if !node.apply(&name, &image)? {
        return no(1, node.words());
    }
    if let Some(why) = node.waits(&its)? {
        let why: String = why.chars().take(400).collect();
        node.say(&format!("{name} does not start: {why}"));
        if !old.is_empty() && old != image && node.apply(&name, &old)? {
            let address = node.address(&name);
            return no(1, format!("the version before it runs on: {address}"));
        }
        node.ask("DELETE", &its, None)?;
        return Err(End::Code(1));
    }
    let whole = fs::read(&app)?;
    // Of a file that somebody else made: the section's name.
    let with = match folder {
        true if bare => "without its source",
        false if !holds(&whole, b"bramble-source") => "without its source",
        _ => "with its source in it",
    };
    let (address, file) = (node.address(&name), node.file(&name));
    node.say(&format!("as a file, {with}, for another device: {file}"));
    // One app, opened in two ways (decision 0125): the page around a view has it whole, whoever put it there.
    if holds(&whole, VIEW) {
        node.say("natively: Open on its card in Bramble, on any device of the mesh, from Bramble 0.14.0 on");
        node.say(&format!(
            "natively on a device outside the mesh, this file opened with Bramble: {address}view.wasm"
        ));
        node.say("in a browser, on the device that has this box:");
    }
    println!("{address}");
    Ok(())
}

/// How long a run of tests may say nothing new before it is given up, before its first word and after.
const FIRST_WORD: Duration = Duration::from_mins(3);
const NEXT_WORD: Duration = Duration::from_mins(1);
/// How often whoever waits is told how far it is.
const TELLS: Duration = Duration::from_secs(15);

/// Runs a project's tests (decision 0122), the app in the file `app`, once and wherever the mesh puts it, and takes it away again,
/// however this ends. What it knows of its tests at the end is in the file `table`; the words are why that is not all.
pub(crate) fn tests(
    node: &Node,
    project: &str,
    app: &Path,
    hash: &str,
    table: &Path,
) -> Done<Option<String>> {
    // Not `<project>-tests`: a made app's name may not extend another's, and the project may be on the box itself.
    let name = node.named(&format!("tests-{project}"))?;
    if !node.ask("PUT", &format!("/_images/{hash}"), Some((app, hash)))? {
        return no(1, format!("the box does not take them: {}", node.words()));
    }
    let mut random = [0; 6];
    File::open("/dev/urandom")?.read_exact(&mut random)?;
    let run: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let after = After::removes(&name)?;
    // Which run this is; the one setting of a made app that has room for a number (decision 0077).
    let place = format!(
        r#" "env": [{{"name": "app.bramble-app-script.place", "value": "apps/{name}-{run}/"}}],"#
    );
    if !node.applies(&name, &format!("sha256:{hash}"), 1, &place)? {
        return no(1, node.words());
    }
    let (key, its) = (format!("/{name}/said/{run}"), format!("/_apps/{name}"));
    let (mut last, mut since, mut told) = (Vec::new(), Instant::now(), Instant::now());
    let why = loop {
        if node.ask("GET", &key, None)? {
            let said = fs::read(node.room.file("said"))?;
            if said != last {
                (last, since) = (said, Instant::now());
            }
            if over(&last) {
                break None;
            }
        } else if node.status() == "403" {
            break Some(node.words());
        } else if node.ask("GET", &its, None)? && node.field("cannot-run") == "yes" {
            break Some(format!("the box gave up on them: {}", node.field("why")));
        }
        let most = if last.is_empty() {
            FIRST_WORD
        } else {
            NEXT_WORD
        };
        if since.elapsed() > most {
            break Some(format!("nothing new for {} s", most.as_secs()));
        }
        if told.elapsed() > TELLS {
            told = Instant::now();
            node.say(&match (word(&last, 2), word(&last, 1)) {
                (Some(at), Some(all)) => format!("still at it: test {at} of {all}"),
                _ => "still at it: the box makes them ready".to_owned(),
            });
        }
        std::thread::sleep(BETWEEN);
    };
    after.ends(node, &name);
    if last.is_empty() {
        let why = why.unwrap_or_default();
        return no(1, why);
    }
    fs::write(table, last)?;
    Ok(why)
}

/// A word of the table that tests leave: its version, how many there are, whose turn it is.
fn word(table: &[u8], at: usize) -> Option<u32> {
    let bytes = table.get(at * 4..at * 4 + 4)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

/// Whether every test had its turn.
fn over(table: &[u8]) -> bool {
    word(table, 1)
        .zip(word(table, 2))
        .is_some_and(|(all, at)| at > all)
}

/// Another process of this program that takes an app away once this one is gone, also if it was ended from outside.
struct After(Child);

impl After {
    fn removes(name: &str) -> Done<After> {
        let mut waits = Command::new(std::env::current_exe()?);
        // A group of its own: what is typed to end this one does not end it.
        waits.arg0(AFTER).arg(name).process_group(0);
        waits.stdin(Stdio::piped()).stdout(Stdio::null());
        Ok(After(waits.stderr(Stdio::null()).spawn()?))
    }

    fn ends(mut self, node: &Node, name: &str) {
        drop(self.0.stdin.take());
        if !self.0.wait().is_ok_and(|ended| ended.success()) {
            node.say(&format!(
                "{name} could not be taken away; the next run replaces it, or `remove {name}`"
            ));
        }
    }
}

/// The name of that process.
pub(crate) const AFTER: &str = "remove-after";

pub(crate) fn remove_after(args: &[String]) -> Done {
    std::io::copy(&mut std::io::stdin(), &mut std::io::sink())?;
    let node = Node::asked(AFTER)?;
    let Some(name) = args.first() else {
        return no(USAGE, "which?");
    };
    match node.ask("DELETE", &format!("/_apps/{name}"), None)? || node.status() == "404" {
        true => Ok(()),
        false => no(1, node.words()),
    }
}

/// What `dev` did for these commands: its words are its own.
fn of_dev<T>(done: Done<T>) -> Done<T> {
    done.map_err(|end| End::Code(end.told("dev")))
}

/// A file's name without `.wasm`.
fn stem(file: &Path) -> String {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    name.strip_suffix(".wasm").unwrap_or(&name).to_owned()
}

/// Whether this app is a view alone: it asks for a GPU, and plugs into no network.
fn draws(app: &Path) -> Done<bool> {
    let mut head = Vec::new();
    File::open(app)?.take(HEAD).read_to_end(&mut head)?;
    Ok(holds(&head, b"wasi:webgpu/") && !holds(&head, b"wasmnet:link/"))
}

/// The word `name=` of a line, without the node's own way of writing a space and a line's end; empty if there is none.
fn field(line: &str, name: &str) -> String {
    let word = (line.split(' ').skip(1))
        .filter_map(|word| word.strip_prefix(name)?.strip_prefix('='))
        .last();
    plain(word.unwrap_or(""))
}

fn plain(word: &str) -> String {
    let word = word.replace("\\x20", " ");
    let mut lines = word.split("\\x0a");
    let mut plain = lines.next().unwrap_or("").to_owned();
    for line in lines {
        plain.push(' ');
        plain.push_str(line.trim_start_matches(' '));
    }
    plain
}

/// Why the node said no, in its words: the first there are in its answer's head and body.
fn refusal(answer: &str) -> String {
    let word = answer.lines().find_map(|line| {
        if let Some(why) = line.strip_prefix("bramble-refused:") {
            return Some(why.trim_start_matches(' '));
        }
        let message = line.split_once("<Message>");
        if let Some((why, _)) = message.and_then(|(_, rest)| rest.rsplit_once("</Message>")) {
            return Some(why);
        }
        let (_, rest) = line.rsplit_once(" refused=")?;
        rest.split(' ').next()
    });
    word.unwrap_or("").replace("\\x20", " ")
}

/// How many words, commas between them.
fn count(words: &str) -> usize {
    match words {
        "" => 0,
        words => words.split(',').count(),
    }
}

/// The box's node, and its answers in files of this command's own.
pub(crate) struct Node {
    me: &'static str,
    base: String,
    room: Room,
    /// Its answer to `GET /_apps`: a line of the whole, then one for each app.
    first: String,
    prefix: String,
    boxes: usize,
    port: String,
}

impl Node {
    pub(crate) fn asked(me: &'static str) -> Done<Node> {
        let base = std::env::var("BOX").ok().filter(|at| !at.is_empty());
        let mut node = Node {
            me,
            base: base.unwrap_or_else(|| "http://box:8080".to_owned()),
            room: Room::new()?,
            first: String::new(),
            prefix: String::new(),
            boxes: 1,
            port: String::new(),
        };
        if !node.ask("GET", "/_apps", None)? {
            return no(1, node.words());
        }
        node.first = text(&node.room.file("said"));
        node.prefix = node.field("prefix");
        node.boxes = node.field("boxes").parse().unwrap_or(1);
        node.port = match node.field("page-port") {
            port if port.is_empty() => port,
            port => format!(":{port}"),
        };
        Ok(node)
    }

    fn say(&self, words: &str) {
        eprintln!("{}: {words}", self.me);
    }

    /// Asks the node, with a file and its hash if one goes there: whether it said yes. Its answer is in `said`.
    fn ask(&self, method: &str, path: &str, sent: Option<(&Path, &str)>) -> Done<bool> {
        let file = |name| self.room.file(name);
        let mut asks = curl(&file("err"))?;
        asks.arg("-D").arg(file("head")).arg("-o").arg(file("said"));
        asks.args(["-w", "%{http_code}", "-X", method]);
        if let Some((what, hash)) = sent {
            let hash = format!("x-amz-content-sha256: {hash}");
            asks.arg("-T").arg(what).args(["-H", &hash]);
        }
        asks.stdout(File::create(file("status"))?);
        if !(asks.arg(format!("{}{path}", self.base)).status()?).success() {
            let why = format!("no answer from the box: {}", text(&file("err")).trim_end());
            return no(UNAVAILABLE, why);
        }
        Ok(self.status().starts_with('2'))
    }

    /// The number of its last answer.
    fn status(&self) -> String {
        text(&self.room.file("status"))
    }

    fn words(&self) -> String {
        let answer = text(&self.room.file("head")) + &text(&self.room.file("said"));
        refusal(&answer)
    }

    /// That word of its last answer's first line.
    fn field(&self, name: &str) -> String {
        let said = text(&self.room.file("said"));
        field(said.lines().next().unwrap_or(""), name)
    }

    fn address(&self, name: &str) -> String {
        format!("http://{name}.localhost{}/", self.port)
    }

    /// The app as a file, for the owner's other devices: at the workbench's own address, where the node hands it out.
    fn file(&self, name: &str) -> String {
        format!("http://workbench.localhost{}/apps/{name}.wasm", self.port)
    }

    /// The whole name of what is called this here.
    fn named(&self, called: &str) -> Done<String> {
        let mut name = called.replace('_', "-");
        if !name.starts_with(&self.prefix) {
            name.insert_str(0, &self.prefix);
        }
        let may = |b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-');
        if name.ends_with('-') || !name.bytes().all(may) {
            let why = format!("an app's name is small letters, digits and -, not {called}");
            return no(USAGE, why);
        }
        Ok(name)
    }

    /// Runs this image as the app `name`, one of it on a box alone, two on more: whether the node said yes.
    fn apply(&self, name: &str, image: &str) -> Done<bool> {
        self.applies(name, image, self.boxes.clamp(1, 2), "")
    }

    /// Runs this image as so many of the app `name`, with these fields more on its container.
    fn applies(&self, name: &str, image: &str, replicas: usize, more: &str) -> Done<bool> {
        let app = self.room.file("app.json");
        fs::write(
            &app,
            format!(
                r#"{{"apiVersion": "apps/v1", "kind": "Deployment", "metadata": {{"name": "{name}", "labels": {{"app": "{name}"}}}},
 "spec": {{"replicas": {replicas}, "selector": {{"matchLabels": {{"app": "{name}"}}}}, "template": {{
  "metadata": {{"labels": {{"app": "{name}"}}}},
  "spec": {{"containers": [{{"name": "{name}", "image": "{image}",{more} "ports": [{{"containerPort": 8080}}]}}]}}}}}}}}
"#
            ),
        )?;
        let hash = sha256(&app)?;
        self.ask("PUT", &format!("/_apps/{name}"), Some((&app, &hash)))
    }

    /// Waits until the app runs wherever it was placed; else why it does not.
    fn waits(&self, its: &str) -> Done<Option<String>> {
        for look in 1.. {
            if !self.ask("GET", its, None)? {
                return Ok(Some(self.words()));
            }
            let why = self.field("why");
            let or = |words: &str| Some(if why.is_empty() { words } else { &*why }.to_owned());
            let ready = count(&self.field("ready"));
            if ready > 0 && ready >= count(&self.field("placed")) {
                break;
            }
            // What a box cannot compile, no box will; anything else it tries three times itself.
            if self.field("cannot-run") == "yes" {
                return Ok(or("the box gave up on it"));
            }
            if look >= LOOKS {
                return Ok(or("it does not answer after three minutes"));
            }
            std::thread::sleep(BETWEEN);
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_of_an_answer_is_read_as_it_was_meant() {
        let line = "app name=lab-a ready=0 why=it\\x20ended:\\x0a\\x20\\x20\\x0aa=b older=1";
        assert_eq!(field(line, "name"), "lab-a");
        assert_eq!(field(line, "why"), "it ended:  a=b");
        assert_eq!(field(line, "a"), "");
        assert_eq!(field("name=x", "name"), "");
    }

    #[test]
    fn tests_are_over_when_the_turn_is_past_the_last() {
        let table = |all: u32, at: u32| [1, all, at, 0].map(u32::to_le_bytes).concat();
        assert!(over(&table(2, 3)) && !over(&table(2, 2)) && !over(&[]));
        assert_eq!(word(&table(2, 1), 2), Some(1));
        assert_eq!(word(&table(2, 1), 4), None);
    }

    #[test]
    fn why_not_is_found_in_the_head_or_the_body() {
        let head = "HTTP/1.1 403 Forbidden\r\nbramble-refused: not\\x20yours\r\n\r\n";
        assert_eq!(
            refusal(&format!("{head}<Message>other</Message>")),
            "not yours"
        );
        assert_eq!(
            refusal("HTTP/1.1 400\r\n\r\n<a><Message>it is</Message></a>"),
            "it is"
        );
        assert_eq!(refusal("\nput refused=too-big at=1"), "too-big");
        assert_eq!(refusal("HTTP/1.1 500\r\n\r\n"), "");
    }

    #[test]
    fn a_view_is_known_by_what_it_asks_for() {
        let room = Room::new().unwrap();
        let app = room.file("app");
        let of = |bytes: &[u8]| {
            fs::write(&app, bytes).unwrap();
            draws(&app).unwrap()
        };
        assert!(of(b"\0asm\0\x10wasi:webgpu/webgpu@0.0.1\0"));
        assert!(!of(b"\0asm\0wasi:webgpu/webgpu\0wasmnet:link/port\0"));
        assert!(!of(b"\0asm"));
        // The whole app is not read: a device's word past the head changes nothing.
        let mut long = b"wasi:webgpu/".to_vec();
        long.resize(200_000, 0);
        long.extend_from_slice(b"wasmnet:link/");
        assert!(of(&long));
    }
}
