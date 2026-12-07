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
//! `brambled ctl <dir>` is the client ([`client`]); `brambled ctl <dir> enter <key file>` the owner's
//! tool that enters a box into the mesh of an owner secret without the secret reaching it
//! ([`enter`], decision 0064).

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

/// Connects to the box whose directory is `dir`, by its ctl file, and sends the token.
fn connect(dir: &Path) -> Result<TcpStream, String> {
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
    Ok(stream)
}

/// The largest key file `enter` reads: a key is one line of 81 characters.
const KEY_FILE_MAX: u64 = 4096;

/// How long `enter` waits for each answer of the box.
const ANSWER_TIME: Duration = Duration::from_secs(30);

/// `brambled ctl <dir> enter <key file>`: the owner's tool (decision 0064). Reads the owner
/// secret text from `key` (one line; one line break after it is taken off), asks the box its
/// node id (`id`), makes the box's admission here, off the box, and types `enter` with it. Prints
/// the box's answer; fails unless the box entered. The secret never reaches the box's process (it
/// is read here, in this process, on the box's machine, since `ctl` reaches the box at a loopback
/// address only), and is not printed: a key file that does not decode is refused saying why, without its contents.
///
/// On Unix the file must be readable by its owner only (`chmod 600`), as `ssh` asks of a private
/// key: a key readable by others is refused. Windows has no such bits; its file's access is the
/// folder's. Deleting the file afterwards is the person's: the box needs the key only once.
pub(crate) fn enter(dir: &Path, key: &Path) -> Result<(), String> {
    let secret = read_key(key)?;
    let stream = connect(dir)?;
    stream
        .set_read_timeout(Some(ANSWER_TIME))
        .map_err(|e| format!("the connection: {e}"))?;
    let mut writer = stream
        .try_clone()
        .map_err(|e| format!("the connection: {e}"))?;
    let mut lines = BufReader::new(stream).lines();
    let mut answer = |what: &str| -> Result<String, String> {
        for line in lines.by_ref() {
            let line = line.map_err(|e| format!("waiting for the box's {what}: {e}"))?;
            if line == "host ctl refused" {
                return Err("the box refused the token".to_owned());
            }
            if line.starts_with(&format!("reply command={what} ")) {
                return Ok(line);
            }
        }
        Err(format!("the box closed before its {what}"))
    };

    writeln!(writer, "id").map_err(|e| format!("asking the box its id: {e}"))?;
    let id = answer("id")?;
    let node = field(&id, "node")
        .and_then(node_id)
        .ok_or_else(|| format!("the box's id is not a node id: {id}"))?;
    let admission =
        bramble_owner::admission_text(&secret, node).map_err(|e| format!("the admission: {e}"))?;
    let mut root = bramble_owner::signaller_root(&secret);
    drop(secret);
    let root_text = bramble_owner::encode_root(&root);
    root.fill(0);
    std::hint::black_box(&root);
    writeln!(writer, "enter {admission}").map_err(|e| format!("typing enter: {e}"))?;
    let entered = answer("enter")?;
    println!("{entered}");
    let _ = writer.shutdown(std::net::Shutdown::Write);
    if field(&entered, "mesh").is_none() {
        return Err("the box did not enter".to_owned());
    }
    // The signaller root, for the box's meeting device (decision 0067, section 1): only once
    // the box entered, so that a refused key leaves nothing behind.
    let file = crate::meet::root_file(dir);
    crate::meet::write_root(&file, &root_text)
        .map_err(|e| format!("writing {}: {e}", file.display()))?;
    println!(
        "signaller root written to {}: started with --meet, the box meets its key's other \
         boxes and tabs at the relay",
        file.display()
    );
    Ok(())
}

/// The owner secret in a key file, checked as [`enter`] says.
fn read_key(key: &Path) -> Result<bramble_owner::OwnerSecret, String> {
    let shown = key.display();
    let meta = std::fs::metadata(key).map_err(|e| format!("{shown}: {e}"))?;
    if !meta.is_file() || meta.len() > KEY_FILE_MAX {
        return Err(format!(
            "{shown}: not a key file (one line of 81 characters)"
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = meta.permissions().mode() & 0o777;
        if mode & 0o077 != 0 {
            return Err(format!(
                "{shown}: readable by others (mode {mode:o}); a key file is for its owner only: chmod 600 {shown}"
            ));
        }
    }
    let mut bytes = std::fs::read(key).map_err(|e| format!("{shown}: {e}"))?;
    let result = {
        let text = std::str::from_utf8(&bytes).unwrap_or_default();
        let line = text
            .strip_suffix("\r\n")
            .or_else(|| text.strip_suffix('\n'))
            .unwrap_or(text);
        bramble_owner::decode(line).map_err(|e| format!("{shown}: not a Bramble key: {e}"))
    };
    // Best effort: the file's bytes are overwritten here; the secret wipes itself when dropped.
    bytes.fill(0);
    std::hint::black_box(&bytes);
    result
}

/// The value of `key` in a console line (`... key=value ...`).
fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split(' ')
        .find_map(|w| w.strip_prefix(key).and_then(|r| r.strip_prefix('=')))
}

/// A node id from its 64 hex digits.
fn node_id(hex: &str) -> Option<bramble_membership::NodeId> {
    if hex.len() != 64 {
        return None;
    }
    let mut bytes = [0u8; 32];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    bramble_membership::NodeId::from_bytes(bytes).ok()
}

/// `brambled ctl <dir>`: speaks to the box whose directory is `dir`. Lines on stdin go to the
/// box; its lines come out on stdout; it ends when the box closes the connection or stdin ends.
/// A box that stops (`host quit`) ends it too: on Windows the box's end of the connection may
/// be reset rather than closed, which is the same end here.
pub(crate) fn client(dir: &Path) -> Result<(), String> {
    let stream = connect(dir)?;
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
        let line = match line {
            Ok(line) => line,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
                ) =>
            {
                break;
            }
            Err(e) => return Err(format!("the connection: {e}")),
        };
        let mut out = stdout.lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
        if line == "host ctl refused" {
            return Err("the box refused the token".to_owned());
        }
    }
    Ok(())
}
