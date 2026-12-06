//! `ctl`: the owner's console of a running box, over a loopback TCP port (decision 0053).
//!
//! At start the host listens on a loopback port and writes a file beside the box's directory,
//! `<dir>.ctl`: its first line `brambled-ctl 1`, then the address, then a token of 128 random
//! bits. The file is the run's, not the node's: it is not in the box's directory, it is written
//! afresh at every start and removed at a clean stop. Whoever can read it may speak to the box.
//!
//! A client sends the token as its first line, then lines: each goes to the node as a stdin line
//! would (`host stats` and `host quit` to the host). It gets every line the console prints from
//! then on. A client that sends anything else first is told `host ctl refused` and closed. The
//! host routes lines and reads none of the node's words.
//!
//! `brambled ctl <dir>` is the client ([`client`]).

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher as _;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use crate::pace::Input;

/// The first line of a ctl file: its kind and version.
const MAGIC: &str = "brambled-ctl 1";

/// Lines a client may fall behind by before it is dropped.
const BACKLOG: usize = 4_096;

/// How long a client has to send its token.
const TOKEN_TIME: Duration = Duration::from_secs(5);

/// How long a client whose input ended still gets the console's lines.
const LINGER: Duration = Duration::from_secs(1);

/// The clients that sent the token: an id each, and where their lines go.
type Clients = Vec<(u64, SyncSender<String>)>;

/// The next client's id.
static NEXT: AtomicU64 = AtomicU64::new(0);

/// The console of a running box: its ctl clients.
pub(crate) struct Ctl {
    clients: Arc<Mutex<Clients>>,
    file: PathBuf,
    address: SocketAddr,
}

/// The ctl file of the box whose directory is `dir`: beside it, `<dir>.ctl`.
pub(crate) fn file_of(dir: &Path) -> PathBuf {
    let mut name = dir.file_name().unwrap_or_default().to_os_string();
    name.push(".ctl");
    dir.with_file_name(name)
}

/// 128 bits, in hexadecimal, from the standard library's hash keys, which it draws from the
/// operating system's generator.
fn token() -> String {
    let (a, b) = (RandomState::new(), RandomState::new());
    format!(
        "{:016x}{:016x}",
        a.hash_one(std::process::id()),
        b.hash_one(std::time::SystemTime::now())
    )
}

impl Ctl {
    /// Listens on `listen` (a loopback address), writes the ctl file beside `dir`, and hands each
    /// authenticated client's lines to `inputs`.
    pub(crate) fn open(
        listen: SocketAddr,
        dir: &Path,
        inputs: Sender<Input>,
    ) -> Result<Ctl, String> {
        if !listen.ip().is_loopback() {
            return Err("--ctl: the loopback address only".to_owned());
        }
        let listener = TcpListener::bind(listen).map_err(|e| format!("ctl on {listen}: {e}"))?;
        let address = listener
            .local_addr()
            .map_err(|e| format!("ctl's address: {e}"))?;
        let token = token();
        let file = file_of(dir);
        write_private(&file, &format!("{MAGIC}\n{address}\n{token}\n"))
            .map_err(|e| format!("writing {}: {e}", file.display()))?;
        let clients: Arc<Mutex<Clients>> = Arc::default();
        let joined = Arc::clone(&clients);
        thread::Builder::new()
            .name("ctl".to_owned())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let (token, inputs, joined) = (token.clone(), inputs.clone(), joined.clone());
                    let _ = thread::Builder::new()
                        .name("ctl-client".to_owned())
                        .spawn(move || serve(stream, &token, &inputs, &joined));
                }
            })
            .map_err(|e| format!("ctl thread: {e}"))?;
        Ok(Ctl {
            clients,
            file,
            address,
        })
    }

    /// Where clients connect.
    pub(crate) fn address(&self) -> SocketAddr {
        self.address
    }

    /// Hands `line` to every client; one that has fallen too far behind is dropped.
    pub(crate) fn say(&self, line: &str) {
        self.clients
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(_, c)| match c.try_send(line.to_owned()) {
                Ok(()) => true,
                Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => false,
            });
    }

    /// Removes the ctl file: the box is stopping.
    pub(crate) fn close(&self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

/// One client: its token first, then its lines; the console's lines go back on a thread of
/// their own.
fn serve(stream: TcpStream, token: &str, inputs: &Sender<Input>, clients: &Mutex<Clients>) {
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let _ = stream.set_read_timeout(Some(TOKEN_TIME));
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    if reader.read_line(&mut first).is_err() || first.trim_end() != token {
        let _ = writer.write_all(b"host ctl refused\n");
        return;
    }
    let _ = reader.get_ref().set_read_timeout(None);
    let (lines, out) = sync_channel::<String>(BACKLOG);
    let me = NEXT.fetch_add(1, Ordering::Relaxed);
    clients
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((me, lines.clone()));
    let _ = thread::Builder::new()
        .name("ctl-writer".to_owned())
        .spawn(move || {
            for line in out {
                if writer
                    .write_all(line.as_bytes())
                    .and_then(|()| writer.write_all(b"\n"))
                    .is_err()
                {
                    return;
                }
            }
        });
    let _ = lines.try_send("host ctl ok".to_owned());
    for line in reader.lines() {
        let Ok(line) = line else { break };
        if inputs.send(Input::Line(line)).is_err() {
            break;
        }
    }
    // The client's input ended: it gets the console's lines a little longer (the answers to its
    // last lines), then the connection closes.
    thread::sleep(LINGER);
    clients
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|(id, _)| *id != me);
}

/// Writes a file only its owner may read, replacing it whole.
fn write_private(file: &Path, text: &str) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut f = options.open(file)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()
}

/// `brambled ctl <dir>`: speaks to the box whose directory is `dir`. Lines on stdin go to the
/// box; its lines come out on stdout; it ends when the box closes the connection or stdin ends.
pub(crate) fn client(dir: &Path) -> Result<(), String> {
    let file = file_of(dir);
    let text = std::fs::read_to_string(&file)
        .map_err(|e| format!("{}: {e} (is the box running?)", file.display()))?;
    let mut parts = text.lines();
    if parts.next() != Some(MAGIC) {
        return Err(format!("{} is not a ctl file", file.display()));
    }
    let address = parts.next().unwrap_or_default();
    let token = parts.next().unwrap_or_default();
    let mut stream =
        TcpStream::connect(address).map_err(|e| format!("connecting to {address}: {e}"))?;
    writeln!(stream, "{token}").map_err(|e| format!("sending the token: {e}"))?;
    let mut writer = stream
        .try_clone()
        .map_err(|e| format!("the connection: {e}"))?;
    thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if writeln!(writer, "{line}").is_err() {
                break;
            }
        }
        let _ = writer.shutdown(std::net::Shutdown::Write);
    });
    let stdout = std::io::stdout();
    for line in BufReader::new(stream).lines() {
        let line = line.map_err(|e| format!("the connection: {e}"))?;
        let mut out = stdout.lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
        if line == "host ctl refused" {
            return Err("the box refused the token".to_owned());
        }
    }
    Ok(())
}
