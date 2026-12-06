//! The system's stop signals, caught so that a stop is orderly (decision 0063): the node says
//! `leave` before the host exits.
//!
//! This module is the tree's one module of unsafe code written by hand (the components allow it
//! only for the glue their generated bindings need): a host is where a system's own calls live,
//! and catching a signal needs two of them. It holds hand-declared bindings to what `std` already
//! links (the C library on Unix, `kernel32` on Windows) and nothing else; `brambled`'s manifest
//! denies `unsafe_code` for every other module (its `[lints]`, which point here).
//!
//! - **Unix**: SIGINT, SIGTERM and SIGHUP, by `signal(2)`. `signal` rather than `sigaction`
//!   because its declaration is the same on every Unix (an int and a handler's address), where
//!   `struct sigaction`'s layout differs from one system to the next and would need a crate to
//!   declare. The C libraries this host builds on (glibc, musl, the BSDs', macOS's) give `signal`
//!   the BSD meaning: the handler stays installed, and interrupted calls are restarted. The
//!   handlers are installed before the host starts any thread (`run` begins with [`watch`]):
//!   POSIX leaves `signal` unspecified in a process of several threads. A signal the process was
//!   started with ignored stays ignored (SIGHUP under `nohup`, SIGINT for a shell's background
//!   job): whoever started it chose that.
//! - **Windows**: Ctrl-C and Ctrl-Break, by `SetConsoleCtrlHandler`. A console closed, a log-off
//!   and a shutdown are not taken, by this host's choice: the system ends the process once a
//!   handler returns from them, and a handler could hold the close for some seconds to say
//!   `leave`, which this one does not do. The default handling goes on, and to the other boxes the
//!   box vanished.
//! - **Not caught anywhere**: a kill that cannot be caught (SIGKILL, `TerminateProcess`), and a
//!   pulled plug. To the other boxes such a box vanished: they take its copies once they see it
//!   `down`, 15 s after its last beat.
//!
//! The handlers do nothing but add one to a static counter: no allocation, no lock, no I/O, which
//! is all a signal handler may do. A thread of the host's reads the counter and hands the loop
//! one stop for each signal (`watch`). A stop that comes before the loop runs (while the box
//! loads its components) ends the process at once, as the system's default would: there is no
//! node yet to say `leave`.

// The one module allowed `unsafe_code`; `crates/brambled/Cargo.toml`'s `[lints]` deny it for the
// others (decision 0063).
#![allow(unsafe_code)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

use crate::pace::Input;

/// How many stop signals have come.
static STOPS: AtomicUsize = AtomicUsize::new(0);

/// Whether the host's loop runs ([`running`]): before it does, a stop ends the process at once.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// How often the watching thread looks at the counter: a stop is seen within this.
const LOOK_EVERY: Duration = Duration::from_millis(20);

/// Installs the handlers, and starts a thread that sends `stops` one [`Input::Stop`] for each
/// signal once the loop runs, and ends the process at once for a signal before. Called first,
/// before the host starts any other thread. Fails, saying which, if the system refuses a handler.
pub(crate) fn watch(stops: Sender<Input>) -> Result<(), String> {
    install()?;
    std::thread::Builder::new()
        .name("signals".to_owned())
        .spawn(move || {
            let mut seen = 0;
            loop {
                std::thread::sleep(LOOK_EVERY);
                let now = STOPS.load(Ordering::Acquire);
                if now > seen && !RUNNING.load(Ordering::Acquire) {
                    eprintln!("brambled: stopped while starting");
                    std::process::exit(1);
                }
                while seen < now {
                    seen += 1;
                    if stops.send(Input::Stop).is_err() {
                        return;
                    }
                }
            }
        })
        .map(|_| ())
        .map_err(|e| format!("the signals' thread: {e}"))
}

/// The host's loop runs: from now on a stop is handed to it, and the node says `leave`.
pub(crate) fn running() {
    RUNNING.store(true, Ordering::Release);
}

#[cfg(unix)]
mod system {
    use std::ffi::c_int;

    pub(super) const SIGHUP: c_int = 1;
    pub(super) const SIGINT: c_int = 2;
    pub(super) const SIGTERM: c_int = 15;
    /// What `signal` returns when it fails: `(void (*)(int))-1`.
    pub(super) const SIG_ERR: usize = usize::MAX;
    /// The disposition that ignores a signal: `(void (*)(int))1` on every Unix.
    pub(super) const SIG_IGN: usize = 1;

    unsafe extern "C" {
        /// `signal(2)`: `handler` is the address of a `void (*)(int)`; returns the previous one,
        /// or `SIG_ERR`.
        pub(super) fn signal(signum: c_int, handler: usize) -> usize;
    }
}

#[cfg(unix)]
extern "C" fn on_signal(_: std::ffi::c_int) {
    STOPS.fetch_add(1, Ordering::AcqRel);
}

#[cfg(unix)]
fn install() -> Result<(), String> {
    for (signum, name) in [
        (system::SIGINT, "SIGINT"),
        (system::SIGTERM, "SIGTERM"),
        (system::SIGHUP, "SIGHUP"),
    ] {
        let handler = on_signal as extern "C" fn(std::ffi::c_int) as usize;
        let refused = || format!("catching {name}: {}", std::io::Error::last_os_error());
        // SAFETY: `signal` is the C library's, which `std` links on every Unix, declared with its
        // C signature (an int and a function's address, returning one). It is called before the
        // host starts any thread (`watch` is the first thing `run` does, and nothing before it
        // spawns one), so in a process of one thread, where POSIX specifies it. The first call
        // sets SIG_IGN, a disposition every Unix defines as 1, and returns the one the process was
        // started with: ignored, it is left ignored (the person started it so, as `nohup` does
        // SIGHUP); otherwise the second call sets the handler (between the two calls the signal
        // is ignored for a moment, at the host's start). The handler is an `extern "C"
        // fn(c_int)` that lives as long as the program (a plain function) and only adds to an
        // atomic, which is async-signal-safe: it allocates nothing, takes no lock and does no
        // I/O. The three numbers are SIGHUP, SIGINT and SIGTERM on every Unix.
        let started = unsafe { system::signal(signum, system::SIG_IGN) };
        if started == system::SIG_ERR {
            return Err(refused());
        }
        if started == system::SIG_IGN {
            continue;
        }
        // SAFETY: as above.
        let previous = unsafe { system::signal(signum, handler) };
        if previous == system::SIG_ERR {
            return Err(refused());
        }
    }
    Ok(())
}

#[cfg(windows)]
mod system {
    pub(super) const CTRL_C_EVENT: u32 = 0;
    pub(super) const CTRL_BREAK_EVENT: u32 = 1;
    pub(super) const TRUE: i32 = 1;
    pub(super) const FALSE: i32 = 0;

    /// A console control handler: `BOOL WINAPI HandlerRoutine(DWORD)`.
    pub(super) type Handler = unsafe extern "system" fn(u32) -> i32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        /// `SetConsoleCtrlHandler`: adds (`add` = TRUE) `handler`; nonzero on success.
        pub(super) fn SetConsoleCtrlHandler(handler: Option<Handler>, add: i32) -> i32;
    }
}

#[cfg(windows)]
unsafe extern "system" fn on_control(event: u32) -> i32 {
    if event == system::CTRL_C_EVENT || event == system::CTRL_BREAK_EVENT {
        STOPS.fetch_add(1, Ordering::AcqRel);
        system::TRUE
    } else {
        // A console closed, a log-off, a shutdown: this host chooses not to hold them (it could,
        // for some seconds, to say `leave`); the default handling ends the process.
        system::FALSE
    }
}

#[cfg(windows)]
fn install() -> Result<(), String> {
    // SAFETY: `SetConsoleCtrlHandler` is `kernel32`'s, which `std` links on Windows, declared
    // with its signature (a nullable handler function and a BOOL, returning a BOOL). The handler
    // is a plain `extern "system"` function that lives as long as the program; the system calls
    // it on a thread of its own, and it only adds to an atomic and returns, so it shares nothing
    // that needs a lock.
    let added = unsafe { system::SetConsoleCtrlHandler(Some(on_control), system::TRUE) };
    if added == 0 {
        return Err(format!(
            "catching Ctrl-C: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn install() -> Result<(), String> {
    Ok(())
}
