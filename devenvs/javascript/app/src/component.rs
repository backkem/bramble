//! The component: reads its files, starts the script, serves.

// The generated bindings and `export!` need unsafe; our own code here does not.
#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::future::poll_fn;
use std::pin::pin;
use std::rc::Rc;
use std::task::{Poll, Waker};

use bramble_folder::Folder;
use bramble_http_serve::{Reply, known, plain, serve};
use bramble_http_wire::{Request, RequestTarget};
use bramble_replica::{self as replica, Trouble};
use wasip3::clocks::monotonic_clock;

use crate::{MAX_RUNS, SCRIPT, STORE};

mod bindings {
    wit_bindgen::generate!({
        world: "bramble:javascript/app@0.1.0",
        path: "../wit",
        generate_all,
    });
}
use bindings::bramble::javascript::exchange;
use bindings::wasi::http::incoming_handler;
use bindings::{Source, site_read, site_size};

/// How much of the data is read at once to find its index: many times what it takes.
const INDEX: u32 = 256 * 1024;
/// The engine keeps some 15 KB of each request for good (decision 0046). After so many the app ends as soon as nobody
/// asked for a while, and its box starts it anew, which takes a second or two.
const REQUESTS: u64 = 4_000;
/// A while, in ns.
const QUIET: u64 = 5_000_000_000;

struct Script {
    site: Folder,
    /// Whether there is a script at all.
    runs: bool,
    handled: Cell<u64>,
    /// When the last request was answered.
    last: Cell<u64>,
    /// The script answers one request at a time: whether it does, and who waits.
    busy: Cell<bool>,
    waiting: RefCell<Vec<Waker>>,
}

struct App;
wasip3::cli::command::export!(App);

impl wasip3::exports::cli::run::Guest for App {
    async fn run() -> Result<(), ()> {
        let site = Folder::read(&site_read(0, site_size().min(INDEX))).ok_or(())?;
        let code = site.file(SCRIPT).map(|f| site_read(f.at, f.size));
        let source = |name: &str, code: String| Source {
            name: name.to_owned(),
            code,
        };
        if let Some(code) = &code {
            let program = source(SCRIPT, String::from_utf8_lossy(code).into_owned());
            let started = bindings::serve(&[source("store", STORE.to_owned())], &program, "{}");
            said().await;
            if let Err(e) = started {
                let why = format!("{SCRIPT} did not load: {}: {}", e.name, e.message);
                replica::log(why.as_bytes()).await;
                return Err(());
            }
        }
        let script = Rc::new(Script {
            site,
            runs: code.is_some(),
            handled: Cell::default(),
            last: Cell::default(),
            busy: Cell::default(),
            waiting: RefCell::default(),
        });
        let its = script.clone();
        let mut serving = pin!(serve(async move |request, body| {
            answer(&its, request, body).await
        }));
        let mut full = pin!(full(&script));
        poll_fn(|cx| {
            if full.as_mut().poll(cx).is_ready() {
                return Poll::Ready(());
            }
            serving.as_mut().poll(cx).map(drop)
        })
        .await;
        Err(())
    }
}

/// Until the script had its [`REQUESTS`] and nobody asks.
async fn full(script: &Script) {
    loop {
        monotonic_clock::wait_for(QUIET).await;
        let quiet = script.last.get() + QUIET <= monotonic_clock::now() && !script.busy.get();
        if script.handled.get() >= REQUESTS && quiet {
            return;
        }
    }
}

/// What the script wrote, in the box's log.
async fn said() {
    let (out, err) = exchange::take_output();
    for line in [out, err].concat().split(|b| *b == b'\n') {
        if !line.is_empty() {
            replica::log(line).await;
        }
    }
}

async fn answer(script: &Script, request: Request, body: Vec<u8>) -> Reply {
    let RequestTarget::Origin(target) = &request.target else {
        return plain(400, "this is no proxy");
    };
    let reads = matches!(request.method.as_str(), "GET" | "HEAD");
    let name = crate::file(target).filter(|_| reads);
    let found = name.and_then(|name| Some((script.site.file(&name)?, name)));
    if let Some((file, name)) = found {
        let mut fields = vec![
            ("ETag".to_owned(), format!("\"{}\"", file.tag).into_bytes()),
            ("Cache-Control".to_owned(), b"no-cache".to_vec()),
        ];
        if known(request.values("if-none-match"), &file.tag) {
            return (304, fields, Vec::new());
        }
        let kind = crate::kind(&name).as_bytes().to_vec();
        fields.push(("Content-Type".to_owned(), kind));
        return (200, fields, site_read(file.at, file.size));
    }
    if !script.runs {
        return plain(404, "nothing here has that name");
    }
    poll_fn(|cx| {
        if script.busy.replace(true) {
            script.waiting.borrow_mut().push(cx.waker().clone());
            return Poll::Pending;
        }
        Poll::Ready(())
    })
    .await;
    let answer = run(target, &request, &body).await;
    said().await;
    script.busy.set(false);
    script.handled.set(script.handled.get() + 1);
    script.last.set(monotonic_clock::now());
    for one in script.waiting.take() {
        one.wake();
    }
    answer.unwrap_or_else(|(status, why)| plain(status, why))
}

/// The script's answer: it runs until it reads nothing more that was not fetched, and what the last run changed is
/// kept before its answer goes out.
async fn run(target: &str, request: &Request, body: &[u8]) -> Result<Reply, (u16, &'static str)> {
    let no = |why| match why {
        Trouble::Refused => (500, "the store refused what the script asked of it"),
        _ => (503, "the store does not answer now"),
    };
    exchange::reset();
    let host = request.values("host").next();
    let host = host.map(|h| String::from_utf8_lossy(h).into_owned());
    let fields = &request.fields;
    for _ in 0..MAX_RUNS {
        let (asked, to) = exchange::request(&request.method, target, host.as_deref(), fields, body);
        incoming_handler::handle(asked, to);
        let answer = exchange::take_answer();
        let needs = exchange::take_needs();
        if !needs.keys.is_empty() || !needs.prefixes.is_empty() {
            // It is run again: what this run said, the next says too.
            drop(exchange::take_output());
            for key in needs.keys {
                let value = match replica::get(key.as_bytes()).await {
                    Ok(value) => Some(value),
                    Err(Trouble::Absent) => None,
                    Err(why) => return Err(no(why)),
                };
                exchange::provide_object(&key, value.as_deref());
            }
            for prefix in needs.prefixes {
                let keys = match replica::list(prefix.as_bytes()).await {
                    Ok(keys) => String::from_utf8_lossy(&keys).into_owned(),
                    // An app's bucket is there once something is in it.
                    Err(Trouble::Absent) => String::new(),
                    Err(why) => return Err(no(why)),
                };
                let keys: Vec<String> = keys.lines().map(str::to_owned).collect();
                exchange::provide_listing(&prefix, &keys);
            }
            continue;
        }
        for w in exchange::take_writes() {
            replica::put(w.key.as_bytes(), &w.value).await.map_err(no)?;
        }
        for key in exchange::take_removals() {
            match replica::remove(key.as_bytes()).await {
                Ok(()) | Err(Trouble::Absent) => {}
                Err(why) => return Err(no(why)),
            }
        }
        let answer = answer.filter(|a| a.complete);
        let answer = answer.ok_or((500, "the script gave no whole answer"))?;
        // How long it is and when the connection ends is said by who sends it.
        let framing = ["content-length", "transfer-encoding", "connection"];
        let fields = answer.headers.into_iter();
        let fields = fields.filter(|(name, _)| !framing.contains(&name.as_str()));
        return Ok((answer.status, fields.collect(), answer.body));
    }
    Err((500, "the script reads one thing after another without end"))
}
