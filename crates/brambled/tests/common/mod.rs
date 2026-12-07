//! Starting `brambled` processes and reading what they print. The checks read only the node's
//! lines and the host's, never the box's files, so they hold whatever the files look like.

#![allow(dead_code, unreachable_pub)]

use std::ffi::OsString;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long a box may take to load and boot (compiling the node is the longest part).
pub const BOOT: Duration = Duration::from_secs(120);
/// How long one step may take.
pub const STEP: Duration = Duration::from_secs(30);

/// The components `cargo run -p xtask -- build` wrote: `$BRAMBLE_COMPONENTS`, or the tree's
/// `target/components/`.
pub fn components() -> PathBuf {
    let dir = std::env::var_os("BRAMBLE_COMPONENTS").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/components"),
        PathBuf::from,
    );
    assert!(
        dir.join("node-bramble-node.wasm").is_file(),
        "{} has no node-bramble-node.wasm: run `cargo run -p xtask -- build` in the tree first, \
         or set BRAMBLE_COMPONENTS",
        dir.display()
    );
    dir
}

/// A fresh directory for one check under cargo's temporary directory for this crate's tests.
pub fn fresh(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("removing an earlier run's directory");
    }
    std::fs::create_dir_all(&dir).expect("making the check's directory");
    dir
}

/// Where the checks' ports come from: below every system's ephemeral range (Linux's starts at
/// 32768, Windows' and macOS's at 49152), so the operating system never hands one of them to a
/// socket bound to port 0, and above the ports services are usually configured on.
const PORTS: std::ops::Range<u16> = 20_000..32_768;

/// The reservations this test process holds: a TCP listener on the loopback address at the
/// number of each UDP port it handed out, kept until the process ends.
static HELD: Mutex<Vec<TcpListener>> = Mutex::new(Vec::new());

/// A UDP port on the loopback address for a box's tunnel or a hello, never handed out twice.
///
/// A port asked of the operating system (port 0) and let go is free when asked, not when the box
/// binds it: another check, or another process, could take it in between (seen in a run beside
/// a build: `Address already in use`). Boxes are given each other's ports before they start (the
/// tunnel's peers are fixed at start), so a box cannot bind port 0 and say its own. Instead the
/// port comes from [`PORTS`], which the operating system does not hand out by itself, and is
/// reserved by a TCP listener on the same number (TCP's ports are apart from UDP's, so the box's
/// bind is untouched) for as long as this process runs: every check, in this process or in
/// another that uses this helper, passes over a port whose TCP side is held.
pub fn free_port() -> u16 {
    let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    let span = u32::from(PORTS.end - PORTS.start);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let start = (std::process::id() ^ nanos) % span;
    for i in 0..span {
        let port = PORTS.start + u16::try_from((start + i) % span).expect("within the range");
        let Ok(reservation) = TcpListener::bind(("127.0.0.1", port)) else {
            continue;
        };
        if UdpSocket::bind(("127.0.0.1", port)).is_ok() {
            held.push(reservation);
            return port;
        }
    }
    panic!("no free port in {PORTS:?}");
}

/// Copies a directory and everything in it.
pub fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("making the copy");
    for entry in std::fs::read_dir(from).expect("reading the box's directory") {
        let entry = entry.expect("an entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("its type").is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).expect("copying a file");
        }
    }
}

/// One process this check started, stopped when dropped.
pub struct Host {
    pub name: String,
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    /// Every line it printed so far.
    pub seen: Vec<String>,
    /// The check expects the fabric to fail a request of the node (`infra-failed`).
    pub infra_failure_expected: bool,
}

/// Whether `line` is wasmnet's `infra-failed` on a device of the box (`host <device>
/// infra-failed ...`): the fabric refused a request of the node, as when the box's router could
/// not be cabled (decision 0067, section 11.9).
pub fn infra_failed(line: &str) -> bool {
    let mut words = line.split(' ');
    words.next() == Some("host") && words.nth(1) == Some("infra-failed")
}

impl Host {
    /// Starts `brambled` with `args`.
    pub fn spawn(name: &str, args: &[OsString]) -> Host {
        Host::spawn_through(None, name, args)
    }

    /// Starts `brambled` with `args`, through `wrapper` if given: a program that runs the rest
    /// of its command line in its own place, as `nohup` does, so that the process id is still
    /// `brambled`'s.
    pub fn spawn_through(wrapper: Option<&str>, name: &str, args: &[OsString]) -> Host {
        let program = env!("CARGO_BIN_EXE_brambled");
        let mut command = match wrapper {
            Some(wrapper) => {
                let mut c = Command::new(wrapper);
                c.arg(program);
                c
            }
            None => Command::new(program),
        };
        let mut child = command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("starting brambled");
        let stdout = child.stdout.take().expect("its stdout");
        let stderr = child.stderr.take().expect("its stderr");
        let (send, lines) = channel();
        // Its stderr is shown as it comes, and kept among its lines as `stderr <line>`, so that a
        // check can read everything the process wrote.
        let errors = send.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines() {
                let Ok(line) = line else { break };
                eprintln!("{line}");
                if errors.send(format!("stderr {line}")).is_err() {
                    break;
                }
            }
        });
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        Host {
            name: name.to_owned(),
            stdin: child.stdin.take(),
            child,
            lines,
            seen: Vec::new(),
            infra_failure_expected: false,
        }
    }

    /// Keeps a line it printed. Every box of every check is held to this: a request of its node
    /// that the fabric refused fails the check at once, with what the box printed, unless the
    /// check expects one; a box that runs on after one only looks well.
    fn keep(&mut self, line: String) {
        let failed = !self.infra_failure_expected && infra_failed(&line);
        self.seen.push(line);
        if failed {
            panic!(
                "{}: the fabric refused a request of the node:\n{}",
                self.name,
                self.tail()
            );
        }
    }

    /// Starts box `n` with its files in `dir`, listening on `listen` (0: any port), with peer
    /// hosts at `peers`, and `extra` arguments. The hello is off unless `extra` turns it on.
    pub fn start(n: u8, dir: &Path, listen: u16, peers: &[u16], extra: &[&str]) -> Host {
        Host::start_through(None, n, dir, listen, peers, extra)
    }

    /// [`Host::start`], through `wrapper` if given ([`Host::spawn_through`]).
    pub fn start_through(
        wrapper: Option<&str>,
        n: u8,
        dir: &Path,
        listen: u16,
        peers: &[u16],
        extra: &[&str],
    ) -> Host {
        let mut args: Vec<OsString> = vec![
            "--components".into(),
            components().into(),
            "--dir".into(),
            dir.into(),
            "--box".into(),
            n.to_string().into(),
            "--listen".into(),
            format!("127.0.0.1:{listen}").into(),
        ];
        // No hello unless `extra` asks for one (`--hello <port>`, later, wins): checks that run
        // at once must not find each other's boxes (decision 0054).
        args.push("--hello".into());
        args.push("off".into());
        for p in peers {
            args.push("--peer".into());
            args.push(format!("127.0.0.1:{p}").into());
        }
        args.extend(extra.iter().map(OsString::from));
        Host::spawn_through(wrapper, &format!("box {n} ({})", dir.display()), &args)
    }

    /// The process id.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Sends one line to its stdin.
    pub fn send(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{line}").expect("writing to the process");
        stdin.flush().expect("flushing");
    }

    /// Closes its stdin.
    pub fn close_stdin(&mut self) {
        self.stdin = None;
    }

    /// How many lines it printed so far: a mark for [`expect_after`](Self::expect_after).
    pub fn mark(&mut self) -> usize {
        while let Ok(line) = self.lines.try_recv() {
            self.keep(line);
        }
        self.seen.len()
    }

    /// Waits until a line it printed after the `from`-th matches `want`, at most `within`.
    pub fn wait_after(
        &mut self,
        from: usize,
        within: Duration,
        want: impl Fn(&str) -> bool,
    ) -> Option<String> {
        if let Some(line) = self
            .seen
            .get(from..)
            .unwrap_or_default()
            .iter()
            .find(|l| want(l))
        {
            return Some(line.clone());
        }
        let deadline = Instant::now() + within;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(line) => {
                    self.keep(line.clone());
                    if want(&line) {
                        return Some(line);
                    }
                }
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    /// Like [`wait_after`](Self::wait_after), but panics with the lines seen so far.
    pub fn expect_after(
        &mut self,
        from: usize,
        within: Duration,
        what: &str,
        want: impl Fn(&str) -> bool,
    ) -> String {
        match self.wait_after(from, within, want) {
            Some(line) => line,
            None => panic!(
                "{}: no `{what}` within {within:?}; it printed:\n{}",
                self.name,
                self.tail()
            ),
        }
    }

    /// [`expect_after`](Self::expect_after) any line it printed so far.
    pub fn expect(&mut self, within: Duration, what: &str, want: impl Fn(&str) -> bool) -> String {
        self.expect_after(0, within, what, want)
    }

    /// The last lines it printed, for a failure message.
    pub fn tail(&self) -> String {
        let from = self.seen.len().saturating_sub(60);
        self.seen.get(from..).unwrap_or_default().join("\n")
    }

    /// Kills it, as a pulled plug would (by its handle, so only a process this check started).
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// Waits up to `within` for it to exit by itself; returns its exit code if it did.
    pub fn exited(&mut self, within: Duration) -> Option<i32> {
        let deadline = Instant::now() + within;
        loop {
            if let Ok(Some(status)) = self.child.try_wait() {
                while let Ok(line) = self.lines.recv_timeout(Duration::from_millis(200)) {
                    self.keep(line);
                }
                return Some(status.code().unwrap_or(-1));
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Asks it to stop (`host quit`), and waits up to `within` for it to exit; kills it if it
    /// does not. Returns whether it stopped by itself.
    pub fn stop(&mut self, within: Duration) -> bool {
        if self.stdin.is_some() {
            self.send("host quit");
        }
        if self.exited(within).is_some() {
            return true;
        }
        self.kill();
        false
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            self.kill();
        }
        // The lines no wait read: held to the same rule, unless the check already failed.
        if !std::thread::panicking() {
            while let Ok(line) = self.lines.recv_timeout(Duration::from_millis(200)) {
                self.keep(line);
            }
        }
    }
}

/// The value of `key` in an event line (`... key=value ...`).
pub fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split(' ')
        .find_map(|w| w.strip_prefix(key).and_then(|r| r.strip_prefix('=')))
}

/// The node id in a `booted` line.
pub fn booted_id(host: &mut Host) -> String {
    let booted = host.expect(STEP, "booted", |l| l.starts_with("booted "));
    field(&booted, "node").expect("booted has node=").to_owned()
}

/// Whether `line` says `node` is in `state` (`up`, `suspect`, `down`).
pub fn health(line: &str, node: &str, state: &str) -> bool {
    line.starts_with("health ")
        && field(line, "node") == Some(node)
        && field(line, "state") == Some(state)
}
