//! The WASI 0.2 that codelib's JavaScript engine imports and a device on the fabric does not get, served inside the composition
//! (decisions 0042 and 0046).
//!
//! A device gets WASI 0.2's `io`, `clocks`, `random` and `cli` from its host, but neither `wasi:filesystem` nor `wasi:http`; and
//! the engine's requests and answers must be `wasi:io` streams, which only the owner of the stream type can make. So this
//! component owns `wasi:io` for the engine, and with it everything whose types are `wasi:io`'s: the monotonic clock (its
//! pollables), stdio (its streams), the filesystem (nothing is there) and `wasi:http` (requests handed in through
//! [`exchange`], every request out refused). Wall clock, random and the terminal interfaces stay the host's. codelib's `host.call` serves the
//! script's bucket (`store.rs`).
//!
//! Every stream is in memory: a request's body is whole before the engine sees it, an answer's is kept until it is taken, and so are
//! stdout and stderr. So every pollable is ready at once except a timer, whose wait is the host's WASI 0.2 clock's.

// Their types are the associated types of the generated export traits, which must be `pub`.
#[allow(unreachable_pub)]
mod fs;
#[allow(unreachable_pub)]
mod http;
#[allow(unreachable_pub)]
mod io;
mod store;

use std::cell::RefCell;
use std::rc::Rc;

/// Generated bindings, and the `export!` macro, which need `unsafe` (raw ABI glue).
#[allow(unsafe_code, clippy::all, dead_code, missing_docs, unreachable_pub)]
mod bindings {
    wit_bindgen::generate!({
        world: "bramble:javascript/wasi@0.1.0",
        path: "../wit",
        generate_all,
    });
}

use bindings::exports::bramble::javascript::exchange;
use bindings::exports::codelib::runtime::host;
use bindings::exports::wasi::cli::{stderr, stdin, stdout};
use bindings::exports::wasi::clocks::monotonic_clock;
use bindings::exports::wasi::filesystem::preopens;
use bindings::exports::wasi::io::{poll, streams};

/// The most of stdout, and of stderr, kept between two `take-output` calls; the rest is
/// counted and dropped.
const MAX_OUTPUT: usize = 64 * 1024;

/// What the engine's calls leave for the one who asked to take.
#[derive(Default)]
struct State {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    /// Bytes of output dropped past [`MAX_OUTPUT`].
    dropped: u64,
    /// What the engine set on the last outparam handed out.
    answer: Option<Rc<http::Response>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Which of the engine's output streams.
#[derive(Clone, Copy)]
pub(crate) enum Output {
    Stdout,
    Stderr,
}

/// Keeps `bytes` of the engine's output for the one who asked.
pub(crate) fn output(to: Output, bytes: &[u8]) {
    STATE.with_borrow_mut(|s| {
        let buf = match to {
            Output::Stdout => &mut s.stdout,
            Output::Stderr => &mut s.stderr,
        };
        let room = MAX_OUTPUT.saturating_sub(buf.len());
        let keep = bytes.len().min(room);
        buf.extend_from_slice(&bytes[..keep]);
        s.dropped = s
            .dropped
            .saturating_add(u64::try_from(bytes.len() - keep).unwrap_or(u64::MAX));
    });
}

/// Keeps what the engine set on an outparam.
pub(crate) fn answered(response: Rc<http::Response>) {
    STATE.with_borrow_mut(|s| s.answer = Some(response));
}

/// The monotonic clock, in ns.
pub(crate) fn now() -> u64 {
    wasip3::clocks::monotonic_clock::now()
}

/// Waits until the monotonic clock reaches `when`.
///
/// In the host, through its WASI 0.2 clock and `pollable.block`: every call of the engine's is
/// a synchronous task, and a synchronous task may not block before it returns
/// (`wit_bindgen::block_on` of WASI 0.3's `wait-until` traps with "cannot block a synchronous
/// task before returning"); a host import may.
pub(crate) fn wait_until(when: u64) {
    if now() < when {
        wasip2::clocks::monotonic_clock::subscribe_instant(when).block();
    }
}

/// Serves every interface of the world.
pub struct Wasi;

impl exchange::Guest for Wasi {
    fn request(
        method: String,
        path_with_query: String,
        authority: Option<String>,
        headers: exchange::Fields,
        body: Vec<u8>,
    ) -> (exchange::IncomingRequest, exchange::ResponseOutparam) {
        STATE.with_borrow_mut(|s| s.answer = None);
        store::new_run();
        let request = http::Request::new(method, path_with_query, authority, headers, body);
        (
            exchange::IncomingRequest::new(request),
            exchange::ResponseOutparam::new(http::Outparam),
        )
    }

    fn take_answer() -> Option<exchange::Answer> {
        let response = STATE.with_borrow_mut(|s| s.answer.take())?;
        Some(exchange::Answer {
            status: response.status.get(),
            headers: response.headers.borrow().clone(),
            body: response.body.take(),
            complete: response.complete.get(),
        })
    }

    fn reset() {
        store::reset();
    }

    fn take_needs() -> exchange::Needs {
        store::take_needs()
    }

    fn provide_object(key: String, value: Option<Vec<u8>>) {
        store::provide_object(key, value);
    }

    fn provide_listing(prefix: String, keys: Vec<String>) {
        store::provide_listing(prefix, keys);
    }

    fn take_writes() -> Vec<exchange::Write> {
        store::take_writes()
    }

    fn take_removals() -> Vec<String> {
        store::take_removals()
    }

    fn take_output() -> (Vec<u8>, Vec<u8>) {
        STATE.with_borrow_mut(|s| {
            if s.dropped > 0 {
                let note = format!("[{} bytes of output dropped]\n", s.dropped);
                s.stderr.extend_from_slice(note.as_bytes());
                s.dropped = 0;
            }
            (std::mem::take(&mut s.stdout), std::mem::take(&mut s.stderr))
        })
    }
}

impl host::Guest for Wasi {
    fn call(method: String, args: String) -> Result<String, host::Failure> {
        store::call(&method, &args)
    }

    fn emit(kind: String, item: String) {
        output(Output::Stdout, format!("emit {kind} {item}\n").as_bytes());
    }
}

impl monotonic_clock::Guest for Wasi {
    fn now() -> u64 {
        now()
    }

    fn resolution() -> u64 {
        1
    }

    fn subscribe_instant(when: u64) -> poll::Pollable {
        poll::Pollable::new(io::Pollable::Timer(when))
    }

    fn subscribe_duration(when: u64) -> poll::Pollable {
        poll::Pollable::new(io::Pollable::Timer(now().saturating_add(when)))
    }
}

impl stdin::Guest for Wasi {
    fn get_stdin() -> streams::InputStream {
        streams::InputStream::new(io::InStream::new(Vec::new()))
    }
}

impl stdout::Guest for Wasi {
    fn get_stdout() -> streams::OutputStream {
        streams::OutputStream::new(io::OutStream::Output(Output::Stdout))
    }
}

impl stderr::Guest for Wasi {
    fn get_stderr() -> streams::OutputStream {
        streams::OutputStream::new(io::OutStream::Output(Output::Stderr))
    }
}

impl preopens::Guest for Wasi {
    fn get_directories() -> Vec<(preopens::Descriptor, String)> {
        Vec::new()
    }
}

/// The exports, in a module of their own: the code `export!` writes needs `unsafe`.
#[allow(unsafe_code)]
mod export {
    use super::{Wasi, bindings};
    bindings::export!(Wasi with_types_in bindings);
}
