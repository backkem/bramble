//! The component: the contract served, one request at a time, since the engine runs one thing at a time.

// The generated bindings and `export!` need unsafe; our own code here does not.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use bramble_folder::{Files, Piece, Source, folder, pieces};
use bramble_http_serve::{PIECE, Said, plain, serve_upto};
use bramble_http_wire::{Request, RequestTarget};
use bramble_replica as replica;

use sha2::{Digest as _, Sha256};

use crate::{KIT, MOST};

mod bindings {
    wit_bindgen::generate!({
        world: "bramble:javascript/devenv@0.1.0",
        path: "../wit",
        generate_all,
    });
}
mod disk {
    wit_bindgen::generate!({
        inline: "package bramble:devenv-disk;
            world disk {
                import wasi:keyvalue/store@0.2.0-draft2;
                import wasmnet:keyvalue-ext/ordered@0.1.0;
            }",
        path: ["../../../wit/deps/keyvalue", "../../../wit/deps/keyvalue-ext"],
        generate_all,
    });
}
use bindings::Source as Code;
use bindings::bramble::javascript::exchange;
use disk::wasi::keyvalue::store::{self, Bucket};
use disk::wasmnet::keyvalue_ext::ordered;

/// The files this environment came with: the app's template, who makes apps here, and what reads an app's text on the
/// machine of who works there.
const TEMPLATE: &str = "app.wasm";
const MAKER: &str = "maker";
const READER: &str = "reader";
/// The apps of the last builds are kept, of so many projects.
const KEPT: usize = 8;

struct Bench {
    files: Bucket,
    /// The last builds, the latest last: of which project, what the app is made of, and its SHA-256.
    built: RefCell<Vec<(String, Vec<Piece>, String)>>,
}

struct Devenv;
wasip3::cli::command::export!(Devenv);

impl wasip3::exports::cli::run::Guest for Devenv {
    async fn run() -> Result<(), ()> {
        let why = served().await;
        replica::log(format!("it ends: {why}").as_bytes()).await;
        Err(())
    }
}

/// Serves for as long as it can, and says why it cannot any more.
async fn served() -> String {
    let named = bindings::wasi::config::store::get("app.bramble.files");
    let Some(name) = named.ok().flatten() else {
        return "no files are named".to_owned();
    };
    let files = match store::open(&name) {
        Ok(files) => files,
        Err(e) => return format!("the files {name}: {e:?}"),
    };
    let bench = Rc::new(Bench {
        files,
        built: RefCell::default(),
    });
    let answer = async move |request, body: Vec<u8>| answer(&bench, &request, &body);
    match serve_upto(MOST, answer).await {
        Ok(()) => "it is done".to_owned(),
        Err(why) => why.to_owned(),
    }
}

impl Bench {
    fn length(&self, name: &str) -> Option<u64> {
        let found = ordered::scan(&self.files, name, None, 1, false).ok()?;
        found.into_iter().find(|e| e.key == name).map(|e| e.size)
    }

    fn read(&self, name: &str, range: Range<u64>) -> Option<Vec<u8>> {
        let length = u32::try_from(range.end - range.start).ok()?;
        ordered::get_range(&self.files, name, range.start, length).ok()?
    }
}

/// The words of an answer, and the line that ends them.
fn words(mut text: String, code: u8) -> Said {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    plain(200, &format!("{text}exit {code}")).into()
}

fn answer(bench: &Rc<Bench>, request: &Request, body: &[u8]) -> Said {
    let RequestTarget::Origin(target) = &request.target else {
        return plain(400, "this is no proxy").into();
    };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let args: Vec<&str> = query.split('&').filter(|a| !a.is_empty()).collect();
    let Some((verb, project)) = crate::asked(path) else {
        let why = "javascript: a project's name is small letters, digits and -, a letter first, 40 at most";
        return words(why.to_owned(), 2);
    };
    match (&request.method[..], verb) {
        ("GET", "guide") => match args[..] {
            [] | ["app"] => words(crate::guide(), 0),
            _ => words("javascript: its one guide is `app`".to_owned(), 2),
        },
        ("GET", "reader") => file(bench, READER),
        ("GET", "app") => app(bench, project),
        ("POST", "check" | "test" | "build") => {
            let files = crate::unbase64(body).ok_or("what was sent is no base64".to_owned());
            let files = files.and_then(|tar| crate::untar(&tar));
            match files {
                Ok(files) => made(bench, verb, project, &args, &files),
                Err(why) => words(format!("javascript: {why}"), 2),
            }
        }
        _ => plain(404, "check, test, build, app, guide or reader").into(),
    }
}

/// What check, test and build say.
fn made(bench: &Bench, verb: &str, project: &str, args: &[&str], files: &Files) -> Said {
    let bare = verb == "build" && args.first() == Some(&"--no-source");
    let args = if bare { &args[1..] } else { args };
    let word = match (verb, args) {
        (_, []) => "",
        ("test", [word]) => word,
        _ => return words(format!("javascript: {verb} takes no {args:?}"), 2),
    };
    if !files.contains_key("app.json") {
        return words("javascript: no app.json in what was sent".to_owned(), 2);
    }
    let (mut text, wrong) = tried(if verb == "test" { "test" } else { "check" }, word, files);
    if wrong || verb != "build" {
        return words(text, u8::from(wrong));
    }
    let name = project.split('.').next().unwrap_or(project);
    match build(bench, name, files, !bare) {
        Ok(all) => {
            let length: u64 = all.iter().map(Piece::length).sum();
            text = format!(
                "{name}: an app of {length} bytes, with {} files\n",
                crate::held(files).len()
            );
            let mut built = bench.built.borrow_mut();
            built.retain(|(of, ..)| of != project);
            if built.len() >= KEPT {
                built.remove(0);
            }
            let hash = hash(bench, &all);
            built.push((project.to_owned(), all, hash));
            words(text, 0)
        }
        Err(why) => words(format!("javascript: {why}"), 1),
    }
}

/// The app `name` of a project's files, with its text in it if `text`.
fn build(bench: &Bench, name: &str, files: &Files, text: bool) -> Result<Vec<Piece>, String> {
    let length = bench.length(TEMPLATE).ok_or("the template is missing")?;
    let maker = bench.read(MAKER, 0..200).ok_or("the maker is missing")?;
    let source = text.then(|| Source {
        made: String::from_utf8_lossy(&maker).trim().to_owned(),
        files: files.clone(),
    });
    let site = folder(&crate::held(files)).ok_or("a file's name has a line's end in it")?;
    let mut read = |range: Range<u64>| bench.read(TEMPLATE, range);
    pieces(length, &mut read, "site", &site, name, source.as_ref())
}

/// The SHA-256 of an app of these pieces.
fn hash(bench: &Bench, all: &[Piece]) -> String {
    let mut sha = Sha256::new();
    for piece in all {
        match piece {
            Piece::New(bytes) => sha.update(bytes),
            Piece::Kept(r) => {
                for at in r.clone().step_by(PIECE) {
                    let to = r.end.min(at + PIECE as u64);
                    sha.update(bench.read(TEMPLATE, at..to).unwrap_or_default());
                }
            }
        }
    }
    let hash = sha.finalize();
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

/// Runs the kit's `what` on the files: its words, and whether something is wrong.
fn tried(what: &str, word: &str, files: &Files) -> (String, bool) {
    let texts = files.iter().map(|(name, bytes)| {
        // A picture is no text, and only its name matters here.
        let text = String::from_utf8(bytes.clone()).unwrap_or_default();
        (name.clone(), text.into())
    });
    let input = serde_json::json!({
        "files": serde_json::Value::Object(texts.collect()),
        "word": word,
    });
    let code = |name: &str, code: String| Code {
        name: name.to_owned(),
        code,
    };
    // What the project's own code hung on the engine's one world goes with the run.
    let before =
        "globalThis.before ??= new Set([\"before\", ...Object.getOwnPropertyNames(globalThis)]);";
    let program = format!(
        "const wrong = await kit.{what}(); \
         for (const n of Object.getOwnPropertyNames(globalThis)) if (!before.has(n)) delete globalThis[n]; \
         return wrong;"
    );
    let preludes = [
        code("before", before.to_owned()),
        code("kit", KIT.to_owned()),
    ];
    let done = bindings::run(&preludes, &code("run", program), &input.to_string());
    let (out, err) = exchange::take_output();
    let mut text = String::from_utf8_lossy(&[out, err].concat()).into_owned();
    match done {
        Ok(wrong) => (text, wrong != "0"),
        Err(e) => {
            // Something reached the engine's own server through another world's door: this engine is of no more use,
            // and the device starts anew.
            assert!(!e.message.contains("registered a request handler"));
            text += &format!("{}: {}", e.name, e.message);
            (text, true)
        }
    }
}

/// The app the last build of `project` made, read as it leaves.
fn app(bench: &Rc<Bench>, project: &str) -> Said {
    let built = bench.built.borrow();
    let Some((_, all, hash)) = built.iter().find(|(of, ..)| of == project) else {
        return plain(
            404,
            "nothing to fetch: the last build made none, or it is long ago",
        )
        .into();
    };
    let mut said = sent(bench, TEMPLATE, all.clone());
    // The bench's own tools would take seconds to say it.
    let tag = format!("\"sha256:{hash}\"").into_bytes();
    said.fields.push(("ETag".to_owned(), tag));
    said
}

fn file(bench: &Rc<Bench>, name: &'static str) -> Said {
    match bench.length(name) {
        Some(length) => sent(bench, name, vec![Piece::Kept(0..length)]),
        None => plain(404, "there is none").into(),
    }
}

/// `all` as an answer, a little at a time; what is kept is of the file `name`.
fn sent(bench: &Rc<Bench>, name: &'static str, all: Vec<Piece>) -> Said {
    let length: u64 = all.iter().map(Piece::length).sum();
    let bench = bench.clone();
    let body = all.into_iter().flat_map(move |piece| {
        let bench = bench.clone();
        let step = PIECE as u64;
        (0..piece.length()).step_by(PIECE).map(move |at| {
            let end = piece.length().min(at + step);
            match &piece {
                // A file that is gone leaves the answer short, and whoever asked sees that it is.
                Piece::Kept(r) => bench
                    .read(name, r.start + at..r.start + end)
                    .unwrap_or_default(),
                Piece::New(b) => b[at as usize..end as usize].to_vec(),
            }
        })
    });
    let kind = b"application/wasm".to_vec();
    Said {
        status: 200,
        fields: vec![("Content-Type".to_owned(), kind)],
        length: usize::try_from(length).unwrap_or(usize::MAX),
        body: Box::new(body),
    }
}
