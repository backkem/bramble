//! `ctl`: the owner's console of a running box, over a loopback TCP port (decision 0053).
//!
//! At start the host listens on a loopback port and writes a file beside the box's directory,
//! `<dir>.ctl`: its first line `brambled-ctl 1`, then the address, then a token of 128 random
//! bits, then the box's store interface on its LAN (`[fd00:1a::<N>]:8080`), for the owner's tools.
//! The file is the run's, not the node's: it is not in the box's directory, it is written afresh
//! at every start and removed at a clean stop. Whoever can read it may speak to the box.
//!
//! A client sends the token as its first line, then lines: each goes to the node as a stdin line
//! would (`host stats` and `host quit` to the host). It gets every line the console prints from
//! then on. A client that sends anything else first is told `host ctl refused` and closed. The
//! host routes lines and reads none of the node's words. `host visit-frame <k>` hands the
//! visitor's stdin (`visit`) one frame of framed bytes (decision 0072, part B): a line with `k`
//! and the `k` bytes that follow it on the connection, as they are; `host visit-frame 0` an empty
//! line, which tells the visitor that no more come. A connection that ends in the middle of a
//! frame has the rest of it made up with zeros, and one that sent a frame gets the empty line
//! after its last, so that the visitor gives up what it was sending and the store keeps nothing.
//!
//! `brambled ctl <dir>` is the client ([`client`]); `brambled ctl <dir> enter <key file>` the owner's
//! tool that enters a box into the mesh of an owner secret without the secret reaching it
//! ([`enter`], decision 0064); `brambled ctl <dir> image <key file> <file>` the owner's tool that
//! puts an app's image into the store and may apply it ([`image`], decision 0070);
//! `brambled ctl <dir> put <key file> <file> <bucket>/<key>` the owner's write of one file
//! ([`put`], decision 0073). Both sign their one request themselves: the key never reaches the
//! box (decision 0072, part B).

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher as _;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use bramble_native_host::Handle;

mod join;
mod made;
mod members;
pub(crate) use join::join;
pub(crate) use made::made;
pub(crate) use members::{cross, leave_for_good, remove};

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
        store: &str,
        inputs: Handle,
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
        write_private(&file, &format!("{MAGIC}\n{address}\n{token}\n{store}\n"))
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
fn serve(stream: TcpStream, token: &str, inputs: &Handle, clients: &Mutex<Clients>) {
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
    let mut line = String::new();
    // Whether this client sent a frame, and how many bytes of its last frame it left unsent.
    let mut framed = false;
    let mut short = 0;
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let text = line.trim_end_matches(['\r', '\n']);
        let sent = match text
            .strip_prefix("host visit-frame ")
            .map(str::parse::<u64>)
        {
            Some(Ok(0)) => {
                framed = false;
                inputs.visit(b"\n".to_vec())
            }
            Some(Ok(k)) if k <= MAX_FRAME => {
                framed = true;
                inputs.visit(format!("{k}\n").into_bytes())
                    && match bytes(&mut reader, k, inputs) {
                        Ok(()) => true,
                        Err(left) => {
                            short = left;
                            false
                        }
                    }
            }
            Some(_) => {
                let _ = lines.try_send(format!(
                    "host visit-failed reason=\"visit-frame: 0 to {MAX_FRAME} bytes\""
                ));
                break;
            }
            None => inputs.line(text.to_owned()),
        };
        if !sent {
            break;
        }
    }
    // A client that ended in the middle of framed bytes (a tool killed half way): the frame it
    // owed is made up with zeros and an empty line follows, so that the visitor gives its put up
    // and the store keeps nothing of it.
    if framed {
        let mut sent = true;
        while short > 0 && sent {
            let n = short.min(64 << 10);
            sent = inputs.visit(vec![0; usize::try_from(n).unwrap_or(0)]);
            short = short.saturating_sub(n);
        }
        let _ = inputs.visit(b"\n".to_vec());
    }
    // The client's input ended: it gets the console's lines a little longer (the answers to its
    // last lines), then the connection closes.
    thread::sleep(LINGER);
    clients
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|(id, _)| *id != me);
}

/// Hands the `n` bytes that follow on the connection to the visitor, at most 64 KiB at a time;
/// if the connection ends first, `Err` with how many it did not send (0 if the box ended).
fn bytes(reader: &mut impl std::io::Read, n: u64, inputs: &Handle) -> Result<(), u64> {
    let mut left = n;
    let mut chunk = vec![0; 64 << 10];
    while left > 0 {
        let want = usize::try_from(left).map_or(chunk.len(), |l| l.min(chunk.len()));
        let got = match reader.read(&mut chunk[..want]) {
            Ok(0) => return Err(left),
            Ok(got) => got,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(left),
        };
        if !inputs.visit(chunk[..got].to_vec()) {
            return Err(0);
        }
        left = left.saturating_sub(got as u64);
    }
    Ok(())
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
pub(crate) fn connect(dir: &Path) -> Result<TcpStream, String> {
    connect_to_store(dir).map(|(stream, _)| stream)
}

/// [`connect`], and the box's store interface on its LAN, if its ctl file names it.
fn connect_to_store(dir: &Path) -> Result<(TcpStream, Option<String>), String> {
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
    Ok((stream, parts.next().map(str::to_owned)))
}

/// The largest key file `enter` reads: a key is one line of 81 characters.
const KEY_FILE_MAX: u64 = 4096;

/// How long `enter` waits for each answer of the box.
const ANSWER_TIME: Duration = Duration::from_secs(30);

/// The owner's admission of `node`, made here from `secret` by the access core's records
/// (`bramble_owner`, decision 0081): what `enter` types and `admit` prints.
fn admission_of(secret: &bramble_owner::OwnerSecret, node: [u8; 32]) -> Result<String, String> {
    bramble_owner::admission_text(secret, node).map_err(|e| format!("the admission: {e}"))
}

/// How many hex digits of a node id the owner compares by eye: the node's short id, as the
/// access core's lines write a key (`key=<16>`) and the phone's app shows it.
const SHORT_ID: usize = 16;

/// `brambled admit <key file> <node id>`: the owner's tool for a box it cannot reach by `ctl` (a
/// phone's app; Bramble's decision 0086). Reads the owner secret from `key` as [`enter`] does,
/// makes the admission of `node` (64 hex digits, as the box shows it) here, and prints one line,
/// `enter <admission>`, on standard output, for the owner to carry to the box and type there. On
/// standard error it says the node's short id, which the box's screen shows, and the mesh's mark,
/// for the owner to compare by eye: an id that came back by a chat or a note could be another's
/// (the box shows the mark once it entered).
///
/// The line is no secret, and admits that one node alone: it holds the mesh's seed (the owner's
/// public key and the mesh's id) and the owner's membership grant of `node`, signed. Whoever reads
/// it on the way learns the mesh's id, the owner's public key and that node's id; another node
/// that types it is no member by it.
///
/// With `meet`, a relay's URL (`--meet <relay URL>`, decision 0089), a second line follows: `meet
/// <signaller root> relay=<URL>` (`bramble_owner::encode_meet_line`), so that the box meets its
/// key's other places there. The two lines are one block, copied at once; the app takes them in
/// either order and writes the root only once the box entered. The root is the secret of the two:
/// it lets whoever holds it meet the key's places at the relay (and admits no one), never the key.
pub(crate) fn admit(key: &Path, node: &str, meet: Option<&str>) -> Result<(), String> {
    let id =
        unhex32(node).ok_or_else(|| format!("{node}: not a node id (64 lower-case hex digits)"))?;
    if let Some(relay) = meet {
        bramble_owner::encode_meet_line(&[0; 32], relay)
            .map_err(|e| format!("--meet {relay}: {e}"))?;
    }
    let secret = read_key(key)?;
    let mark = bramble_owner::mesh_mark(bramble_owner::mesh(&secret));
    let admission = admission_of(&secret, id)?;
    let mut root = bramble_owner::signaller_root(&secret);
    drop(secret);
    let line = meet.map(|relay| bramble_owner::encode_meet_line(&root, relay));
    root.fill(0);
    std::hint::black_box(&root);
    eprintln!(
        "admits node {} into mesh {mark}: compare the node with the box's screen before typing the line there",
        node.get(..SHORT_ID).unwrap_or(node)
    );
    println!("enter {admission}");
    if let Some(line) = line {
        let line = line.map_err(|e| e.to_string())?;
        eprintln!(
            "and meets at the relay: the two lines are one block, copy both; the second is a secret, \
             clear it from wherever it passed"
        );
        println!("{line}");
    }
    Ok(())
}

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
    let mut console = members::Console::open(dir)?;
    let id = console.ask("id", "id")?.reply?;
    let node = field(&id, "node")
        .and_then(unhex32)
        .ok_or_else(|| format!("the box's id is not a node id: {id}"))?;
    let admission = admission_of(&secret, node)?;
    let mut root = bramble_owner::signaller_root(&secret);
    drop(secret);
    let root_text = bramble_owner::encode_root(&root);
    root.fill(0);
    std::hint::black_box(&root);
    let answer = console.ask(&format!("enter {admission}"), "enter");
    console.done();
    let answer = answer?;
    for line in &answer.core {
        println!("{line}");
    }
    let entered = answer.reply?;
    println!("{entered}");
    if field(&entered, "mesh").is_none() {
        return Err("the box did not enter".to_owned());
    }
    // The signaller root, for the box's meeting device (decision 0067, section 1): only once
    // the box entered, so that a refused key leaves nothing behind.
    let file = bramble_native_host::meet::root_file(dir);
    bramble_native_host::meet::write_root(&file, &root_text)
        .map_err(|e| format!("writing {}: {e}", file.display()))?;
    println!(
        "signaller root written to {}: started with --meet, the box meets its key's other \
         boxes and tabs at the relay",
        file.display()
    );
    Ok(())
}

/// How long [`image`] and [`put`] wait for an answer of the box, beyond the time the bytes take:
/// 10 minutes, and a second for each MiB of the file.
fn answer_time(size: u64) -> Duration {
    Duration::from_millis(600_000u64.saturating_add(size.div_ceil(1 << 20).saturating_mul(1_000)))
}

/// `brambled ctl <dir> image <key file> <file> [--name sha256:<hex>] [--apply <deployment
/// file>]`: the owner's tool that puts an app's image into the store (decisions 0070 and 0072),
/// and may apply it. Reads the key as [`enter`] does, names the file by its SHA-256 (or by the
/// name given, which the box checks), reading it as a stream, signs the one `PUT
/// /_images/<hex>` itself, and hands the box's visitor (`visit`) one `image` line carrying that
/// signature and then the file's bytes in frames ([`OwnerVisit::send_framed`]). The visitor's
/// `bramble-client` puts it and says what happened in one line, printed here; the tool fails
/// unless the image is in the store under its name. With `--apply`, the Deployment in the file,
/// `{image}` in it replaced by the reference, is then typed on the box's console as `app-apply`;
/// the tool fails unless it is applied.
///
/// The owner's key never reaches the box (decision 0072, part B, restoring 0064): what the box
/// gets is a signature over one request, which the node takes for that request only. No size of
/// ours bounds the file: it goes over in frames, at most 32 MiB ahead of what the visitor took,
/// and is never held whole here or in the box's host.
pub(crate) fn image(
    dir: &Path,
    key: &Path,
    file: &Path,
    name: Option<&str>,
    apply: Option<&Path>,
) -> Result<(), String> {
    let secret = read_key(key)?;
    let (size, hash) = hash_file(file)?;
    let own = format!("sha256:{}", bramble_native_host::components::hex(&hash));
    let name = name.map_or_else(|| own.clone(), str::to_owned);
    let named = name
        .strip_prefix("sha256:")
        .and_then(unhex32)
        .ok_or_else(|| format!("{name}: not sha256:<64 lower-case hex>"))?;
    if size == 0 {
        return Err(format!("{}: empty, not an image", file.display()));
    }
    let deployment = apply
        .map(|p| std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display())))
        .transpose()?;
    let id = format!("image-{}", std::process::id());
    let target = format!("/_images/{}", bramble_native_host::components::hex(&named));
    let mut visit = OwnerVisit::open(dir, answer_time(size))?;
    let auth = visit.sign(&secret, &target, &named)?;
    drop(secret);
    let line = format!("image {id} {} {name} bytes={size} {auth}", visit.store);
    let answer = visit.send_framed(&line, &id, file, size, "the image")?;
    println!("{answer}");
    if field(&answer, "status") != Some("200") {
        let why = field(&answer, "failed").unwrap_or("no answer");
        return Err(match (why, field(&answer, "hash")) {
            ("mismatch", Some(got)) => format!(
                "{} is not {name}: its bytes are sha256:{got}; the store holds no image of it under that name",
                file.display()
            ),
            _ => format!("the image was not put: {why}"),
        });
    }
    if let Some(doc) = deployment {
        let doc = doc.replace("{image}", &name);
        writeln!(
            visit.writer,
            "app-apply {}",
            value_text(doc.trim().as_bytes())
        )
        .map_err(|e| format!("typing app-apply: {e}"))?;
        let applied = visit.wait("apply's answer", &|l| {
            l.starts_with("reply command=app-apply ")
        })?;
        println!("{applied}");
        if applied.contains(" refused=") {
            return Err("the box refused the Deployment".to_owned());
        }
    }
    let _ = visit.writer.shutdown(std::net::Shutdown::Write);
    Ok(())
}

/// `brambled ctl <dir> put <key file> <file> <bucket>/<key> [--type <content type>]`: the
/// owner's write of one file at one key of the store, through the box's visitor (decision 0073),
/// waiting for `safe`. Reads the key as [`enter`] does and the file as a stream for its SHA-256,
/// signs the one `PUT` itself and hands the visitor one framed `put` line with that signature and
/// the file's bytes in frames, as [`image`] does; prints the visitor's answer; fails unless the
/// store answered `200` (the object is safe), saying why. The key never reaches the box, and no
/// size of ours bounds the file (decision 0072, part B).
pub(crate) fn put(
    dir: &Path,
    key: &Path,
    file: &Path,
    at: &str,
    content_type: Option<&str>,
) -> Result<(), String> {
    let (bucket, object) = at
        .split_once('/')
        .ok_or_else(|| format!("{at}: not <bucket>/<key>"))?;
    let bucket_ok = (3..=63).contains(&bucket.len())
        && bucket
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    let key_ok = !object.is_empty()
        && !object.starts_with('/')
        && object
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'/'));
    if !bucket_ok || !key_ok {
        return Err(format!(
            "{at}: not <bucket>/<key> (a bucket of 3 to 63 of a-z 0-9 -, a key of A-Z a-z 0-9 . _ - /)"
        ));
    }
    let secret = read_key(key)?;
    let (size, hash) = hash_file(file)?;
    let id = format!("put-{}", std::process::id());
    let content_type = value_text(
        content_type
            .unwrap_or("application/octet-stream")
            .as_bytes(),
    );
    let target = format!("/{at}");
    let mut visit = OwnerVisit::open(dir, answer_time(size))?;
    let auth = visit.sign(&secret, &target, &hash)?;
    drop(secret);
    let line = format!(
        "put {id} {} {target} bytes={size} sha256={} type={content_type} wait=safe {auth}",
        visit.store,
        bramble_native_host::components::hex(&hash)
    );
    let answer = visit.send_framed(&line, &id, file, size, "the file")?;
    let _ = visit.writer.shutdown(std::net::Shutdown::Write);
    println!("{answer}");
    match field(&answer, "status") {
        Some("200") => Ok(()),
        Some("202") => Err(format!("{at} is stored, not yet safe: the wait ran out")),
        Some(status) => Err(format!(
            "{at} was not put: the store answered {status}{}",
            field(&answer, "code").map_or_else(String::new, |c| format!(" {c}"))
        )),
        None => Err(format!(
            "{at} was not put: {}",
            field(&answer, "failed").unwrap_or("no answer")
        )),
    }
}

/// The size and SHA-256 of `file`, read a MiB at a time: never held whole.
fn hash_file(file: &Path) -> Result<(u64, [u8; 32]), String> {
    use sha2::Digest as _;
    use std::io::Read as _;
    let shown = file.display();
    let mut f = std::fs::File::open(file).map_err(|e| format!("{shown}: {e}"))?;
    let mut hasher = sha2::Sha256::new();
    let mut buf = vec![0u8; FRAME];
    let mut size = 0u64;
    loop {
        let n = match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("{shown}: {e}")),
        };
        hasher.update(buf.get(..n).unwrap_or_default());
        size = size.saturating_add(n as u64);
    }
    Ok((size, hasher.finalize().into()))
}

/// The 32 bytes of 64 lower-case hex digits.
fn unhex32(text: &str) -> Option<[u8; 32]> {
    let digits = text.as_bytes();
    if digits.len() != 64
        || !digits
            .iter()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }
    let mut out = [0u8; 32];
    for (byte, pair) in out.iter_mut().zip(digits.chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(out)
}

/// The bytes of one frame the tools send: 1 MiB, a chunk of the store.
const FRAME: usize = 1 << 20;

/// How often the tools ask the visitor to say what it took, and how far they send ahead of it:
/// at most twice this, so that the box's host holds at most 32 MiB of a file at once.
const TAKEN_EVERY: u64 = 16 << 20;

/// The most bytes one `host visit-frame` hands over (`bramble-client`'s `MAX_FRAME`).
const MAX_FRAME: u64 = 16 << 20;

/// A connection to a box's console for one of the owner's writes through its visitor: the
/// box's store interface, where lines are typed, and the console's lines as they come (read on a
/// thread of their own, so that the tool hears the visitor while it sends).
struct OwnerVisit {
    store: SocketAddr,
    writer: TcpStream,
    lines: std::sync::mpsc::Receiver<std::io::Result<String>>,
    time: Duration,
}

impl OwnerVisit {
    /// Connects to the box whose directory is `dir`; `time` bounds each wait for an answer.
    fn open(dir: &Path, time: Duration) -> Result<OwnerVisit, String> {
        let (stream, store) = connect_to_store(dir)?;
        let store = store.ok_or("the box's ctl file names no store interface")?;
        let store: SocketAddr = store
            .parse()
            .map_err(|_| format!("the box's ctl file names no store interface: {store}"))?;
        let writer = stream
            .try_clone()
            .map_err(|e| format!("the connection: {e}"))?;
        let (tx, lines) = std::sync::mpsc::channel();
        thread::Builder::new()
            .name("ctl-lines".to_owned())
            .spawn(move || {
                for line in BufReader::new(stream).lines() {
                    let end = line.is_err();
                    if tx.send(line).is_err() || end {
                        return;
                    }
                }
            })
            .map_err(|e| format!("a thread: {e}"))?;
        Ok(OwnerVisit {
            store,
            writer,
            lines,
            time,
        })
    }

    /// `date=… auth=…` for the visitor's line: the owner's signature of `PUT <target>` at the
    /// box's store interface, of a body whose SHA-256 is `hash`, made here with the system clock.
    fn sign(
        &self,
        secret: &bramble_owner::OwnerSecret,
        target: &str,
        hash: &[u8; 32],
    ) -> Result<String, String> {
        self.sign_as(secret, "PUT", target, hash)
    }

    /// [`OwnerVisit::sign`] of `method` (`ctl made`'s `GET`s and `DELETE`s, decision 0077).
    fn sign_as(
        &self,
        secret: &bramble_owner::OwnerSecret,
        method: &str,
        target: &str,
        hash: &[u8; 32],
    ) -> Result<String, String> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "the system clock is before 1970".to_owned())?;
        let now = u64::try_from(now.as_millis()).unwrap_or(u64::MAX);
        let host = self.store.to_string();
        let signature = bramble_sigv4::sign_hash_as_owner(secret, method, target, &host, hash, now)
            .map_err(|e| format!("signing the request: {e:?}"))?;
        Ok(format!(
            "date={} auth={}",
            signature.date,
            value_text(signature.authorization.as_bytes())
        ))
    }

    /// Types `line` (with `framed taken= timeout=` added) for the visitor and sends `file`'s
    /// `size` bytes after it in frames of at most 1 MiB, each `host visit-frame <k>` and its
    /// bytes, never more than twice [`TAKEN_EVERY`] ahead of what the visitor said it took. An
    /// answer before the last frame stops it: an empty frame then tells the visitor no more come.
    /// The visitor's answer to `id`.
    fn send_framed(
        &mut self,
        line: &str,
        id: &str,
        file: &Path,
        size: u64,
        what: &str,
    ) -> Result<String, String> {
        use std::io::Read as _;
        let shown = file.display();
        let mut f = std::fs::File::open(file).map_err(|e| format!("{shown}: {e}"))?;
        let ms = self.time.as_millis();
        writeln!(
            self.writer,
            "host visit {line} framed taken={TAKEN_EVERY} timeout={ms}"
        )
        .map_err(|e| format!("sending {what}: {e}"))?;
        let tag = format!(" response id={id} ");
        let taken_tag = format!(" taken id={id} ");
        let mut buf = vec![0u8; FRAME];
        let (mut sent, mut taken) = (0u64, 0u64);
        let mut answer = None;
        while sent < size && answer.is_none() {
            // What the visitor said so far; past the window, wait for it to say more.
            loop {
                let ahead = sent.saturating_sub(taken) >= 2 * TAKEN_EVERY;
                let line = if ahead {
                    self.next_line(what)?
                } else {
                    match self.lines.try_recv() {
                        Ok(line) => line.map_err(|e| format!("waiting for {what}: {e}"))?,
                        Err(_) => break,
                    }
                };
                if line.starts_with("host visit-failed") || line == "host ctl refused" {
                    return Err(refused(line));
                }
                if line.starts_with("host v") && line.contains(&tag) {
                    answer = Some(line);
                    break;
                }
                if line.starts_with("host v") && line.contains(&taken_tag) {
                    taken = field(&line, "bytes")
                        .and_then(|b| b.parse().ok())
                        .unwrap_or(taken);
                }
            }
            if answer.is_some() {
                break;
            }
            let want = usize::try_from(size - sent).map_or(FRAME, |l| l.min(FRAME));
            let chunk = buf.get_mut(..want).unwrap_or_default();
            f.read_exact(chunk)
                .map_err(|e| format!("{shown}: {e} (did it change while it was sent?)"))?;
            self.writer
                .write_all(format!("host visit-frame {want}\n").as_bytes())
                .and_then(|()| self.writer.write_all(chunk))
                .map_err(|e| format!("sending {what}: {e}"))?;
            sent = sent.saturating_add(want as u64);
        }
        let answer = match answer {
            Some(answer) => {
                if sent < size {
                    // Stopped short: the visitor reads no more frames.
                    let _ = self.writer.write_all(b"host visit-frame 0\n");
                }
                answer
            }
            None => self.wait(what, &|l| l.starts_with("host v") && l.contains(&tag))?,
        };
        let answer = answer.split_once(' ').map_or(&*answer, |(_, a)| a);
        Ok(answer.split_once(' ').map_or(answer, |(_, a)| a).to_owned())
    }

    /// The console's next line, within the wait's time.
    fn next_line(&self, what: &str) -> Result<String, String> {
        match self.lines.recv_timeout(self.time) {
            Ok(line) => line.map_err(|e| format!("waiting for {what}: {e}")),
            Err(_) => Err(format!("no {what} from the box")),
        }
    }

    /// The first line the console prints that `done` takes; a refused token or a failed visit
    /// ends the wait.
    fn wait(&mut self, what: &str, done: &dyn Fn(&str) -> bool) -> Result<String, String> {
        loop {
            let line = self.next_line(what)?;
            if line == "host ctl refused" || line.starts_with("host visit-failed") {
                return Err(refused(line));
            }
            if done(&line) {
                return Ok(line);
            }
        }
    }
}

/// What a refused token or a failed visit says.
fn refused(line: String) -> String {
    if line == "host ctl refused" {
        "the box refused the token".to_owned()
    } else {
        line
    }
}

/// The node's text form of a value (`bramble-node`'s `value_text`): printable bytes as they
/// are, the rest, and `%`, `"`, `\\` and `@`, as `%XX`.
fn value_text(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if b.is_ascii_graphic() && !matches!(b, b'%' | b'"' | b'\\' | b'@') {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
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
