//! The node's disks as files: the host's whole part of storage (decision 0053).
//!
//! The node's composition reaches its disks through `bramble-disk`, which owns the files'
//! format and uses a disk as files and nothing more. In the simulator wasmnet's disks serve the
//! calls; here this server does, from directories:
//!
//! | `bramble-disk` asks | the host does |
//! |---|---|
//! | `store.open(name)` | the directory `<box dir>/<name>` (made if missing); temporary files a stop left in it removed |
//! | `bucket.get(name)` | the file's bytes, or none |
//! | `ordered.write` of one `set` (or `bucket.set`) | the file written whole: to `~<name>` beside it, flushed, renamed over, and on Unix the directory flushed |
//! | `bucket.delete(name)` | the file removed (one that is not there is no error) |
//! | `ordered.scan("", after, limit)` | the names after `after`, in order, with their sizes |
//! | `ordered.get-range(name, offset, len)` | up to `len` bytes of the file from `offset` |
//!
//! A name is a file name already, on every system: 1 to 128 bytes of `a`-`z`, `0`-`9`, `.` and
//! `-`, not starting with `.` or `-`, not ending with `.`, and not one of Windows' device names
//! (`con`, `prn`, `aux`, `nul`, `com0` to `com9`, `lpt0` to `lpt9`), alone or before a `.`. The
//! host refuses any other, and never makes two files change together (a write of more than one
//! change is refused). It reads no byte of what it stores.
//!
//! **Durable on return.** A write returns after the file's bytes are flushed and the rename is
//! done; on Unix the directory is flushed too, after the rename and after a disk's directory is
//! first made, so that the new name survives a power loss. On Windows a directory cannot be
//! flushed this way: `std::fs::rename` is, by its documentation, `SetFileInformationByHandle`
//! (a rename that replaces; `MoveFileExW` with `MOVEFILE_REPLACE_EXISTING` where that is not
//! available), and neither asks to write through, so the rename is all or nothing in NTFS's
//! journal but not known to be on the disk when it returns. A removal is not flushed: a file that comes back after a power loss
//! is one the store had finished with (a log merged into a run, an older generation, a file set
//! aside, an object no longer named), which the rule passes over or sets aside again and the
//! store's grace removes. A power loss on a real disk was not tried, on either system
//! (decision 0053).

use std::fs;
use std::io::{ErrorKind, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use wasmnet_disk::{BATCH, DURABLE, ORDERED, STORE};
use wasmnet_host::sim::ext::{DeviceExt, DeviceSetup, ExtOption, NetworkExtension};
use wasmnet_host::sim::value::Value;
use wasmnet_host::sim::{ImportServer, Interface, Served};

/// The prefix of a file being written: never a valid name, so never listed.
const TEMPORARY: &str = "~";

/// The disks of the box's own devices that its node may not open: the meeting device's, the HTTP
/// edge device's two and the sign-in device's (decision 0091).
const NOT_THE_NODES: &[&str] = &[
    bramble_box::MEETING_DISK,
    bramble_box::SECRETS_DISK,
    bramble_box::LEASES_DISK,
    bramble_box::SIGN_IN_DISK,
];

/// Serves the node's disk imports from directories under one directory, and a device of the
/// box's own that declares disks of its own (`disk.specs`, the fabric's `@disk`; decision 0067:
/// the meeting device's `meeting`, the HTTP edge device's `secrets` and `leases`) those disks alone,
/// from the same directory. The node may open any disk but those ([`NOT_THE_NODES`]): neither the
/// signaller root, a secret nor a lease ever reaches it (decisions 0074 and 0078). No
/// other device of the box (its router, a replica) is served: a replica that imported a disk
/// would not start.
pub(crate) struct Files {
    dir: PathBuf,
    /// The node device's name.
    node: String,
}

impl Files {
    /// The disks of device `node` under `dir`, which must exist.
    pub(crate) fn new(dir: PathBuf, node: String) -> Self {
        Self { dir, node }
    }
}

/// The disks a device declared (`disk.specs`): their names. Quotas and durability are wasmnet's
/// disks', not the files'; an initial image is refused (a box's disks start as its directory).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Declared(Vec<String>);

fn declared(v: &Value) -> Result<Declared, String> {
    let Value::List(items) = v else {
        return Err("disk.specs: a list of disks".to_owned());
    };
    let mut names = Vec::new();
    for item in items {
        let Value::Record(fields) = item else {
            return Err("disk.specs: a disk is {name}".to_owned());
        };
        let mut name = None;
        for (k, v) in fields {
            match (k.as_str(), v) {
                ("name", Value::Str(n)) if valid(n) => name = Some(n.clone()),
                ("quota" | "durability", _) | (_, Value::None) => {}
                (k, _) => return Err(format!("disk.specs: `{k}` is not taken here")),
            }
        }
        names.push(name.ok_or("disk.specs: a disk needs a name a file may have")?);
    }
    Ok(Declared(names))
}

impl NetworkExtension for Files {
    fn device_setup(&mut self, setup: &DeviceSetup<'_>, ext: &mut DeviceExt) {
        let only = if setup.name == self.node {
            Only::AllBut(NOT_THE_NODES)
        } else {
            match setup.options.ext.get::<Declared>() {
                Some(Declared(names)) if !names.is_empty() => Only::These(names.clone()),
                _ => return,
            }
        };
        let server: Arc<dyn ImportServer> = Arc::new(Server {
            dir: self.dir.clone(),
            only,
            buckets: Mutex::default(),
        });
        for interface in [STORE, BATCH, ORDERED, DURABLE] {
            ext.serve(interface, Arc::clone(&server));
        }
    }

    fn options(&self) -> Vec<ExtOption> {
        vec![ExtOption::new("disk.specs", declared)]
    }

    fn interfaces(&self) -> Vec<Interface> {
        vec![
            Interface::new(STORE)
                .function("open")
                .function("[method]bucket.get")
                .function("[method]bucket.set")
                .function("[method]bucket.delete")
                .function("[method]bucket.exists")
                .function("[method]bucket.list-keys")
                .resource("bucket"),
            Interface::new(BATCH)
                .function("get-many")
                .function("set-many")
                .function("delete-many"),
            Interface::new(ORDERED)
                .function("write")
                .function("scan")
                .function("get-range"),
            Interface::new(DURABLE).function("mode").function("sync"),
        ]
    }
}

/// The disks a device may open.
enum Only {
    /// Every one but these (the node).
    AllBut(&'static [&'static str]),
    /// These (a device of the box's own, what it declared).
    These(Vec<String>),
}

impl Only {
    fn allows(&self, name: &str) -> bool {
        match self {
            Only::AllBut(not) => !not.contains(&name),
            Only::These(names) => names.iter().any(|n| n == name),
        }
    }
}

/// One device's disks.
struct Server {
    dir: PathBuf,
    only: Only,
    /// Open buckets by handle: their directories (`None` once dropped).
    buckets: Mutex<Vec<Option<PathBuf>>>,
}

/// Why a call failed: the guest's arguments were not of the interface's shapes (the device
/// faults), the disk is full, or the files said no.
enum Failure {
    Shape(String),
    Full(String),
    Io(String),
}

impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == ErrorKind::StorageFull {
            Failure::Full(e.to_string())
        } else {
            Failure::Io(e.to_string())
        }
    }
}

impl ImportServer for Server {
    fn call(&self, interface: &str, function: &str, args: Vec<Value>) -> Served {
        match self.serve(function, args) {
            Ok(value) => Served::Ok(value),
            Err(Failure::Shape(text)) => Served::Fault(format!("files: {function}: {text}")),
            Err(Failure::Full(text) | Failure::Io(text)) if interface == STORE => {
                Served::Err(Value::case("other", Value::Str(text)))
            }
            Err(Failure::Full(text)) => Served::Err(Value::case("full", Value::Str(text))),
            Err(Failure::Io(text)) => Served::Err(Value::case("failed", Value::Str(text))),
        }
    }

    fn drop_resource(&self, _interface: &str, _resource: &str, handle: u32) {
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(slot) = usize::try_from(handle)
            .ok()
            .and_then(|h| buckets.get_mut(h))
        {
            *slot = None;
        }
    }
}

impl Server {
    fn serve(&self, function: &str, mut a: Vec<Value>) -> Result<Value, Failure> {
        Ok(match function {
            "open" => {
                let name = text(&a, 0)?;
                if !valid(&name) {
                    return Err(Failure::Io(format!("no disk may be called {name:?}")));
                }
                if !self.only.allows(&name) {
                    return Err(Failure::Io(format!(
                        "the disk {name:?} is not this device's"
                    )));
                }
                let dir = self.dir.join(&name);
                if !dir.is_dir() {
                    fs::create_dir_all(&dir)?;
                    flush_dir(&self.dir)?;
                }
                // A device's own disk is its user's alone (the sign-in, decision 0091; a secret's
                // and a lease's folders, 0074 and 0078): `0700` on Unix, its files `0600`.
                #[cfg(unix)]
                if matches!(self.only, Only::These(_)) {
                    use std::os::unix::fs::PermissionsExt as _;
                    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
                }
                sweep(&dir)?;
                let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
                buckets.push(Some(dir));
                let handle = u32::try_from(buckets.len() - 1)
                    .map_err(|_| Failure::Io("too many open disks".to_owned()))?;
                Value::resource("bucket", handle)
            }
            "[method]bucket.get" => Value::option(read(&self.file(&a, 1)?)?.map(Value::Bytes)),
            "[method]bucket.set" => {
                let bytes = take_bytes(&mut a, 2)?;
                replace(&self.file(&a, 1)?, &bytes)?;
                Value::None
            }
            "[method]bucket.delete" => {
                remove(&self.file(&a, 1)?)?;
                Value::None
            }
            "write" => {
                let dir = self.bucket(&a)?;
                let mut changes = match a.get_mut(1) {
                    Some(Value::List(list)) => std::mem::take(list),
                    other => return Err(Failure::Shape(format!("changes: {other:?}"))),
                };
                let Some(change) = changes.pop().filter(|_| changes.is_empty()) else {
                    return Err(Failure::Io(
                        "one change per write: files change one at a time".to_owned(),
                    ));
                };
                match change {
                    Value::Variant(tag, Some(pair)) if tag == "set" => match *pair {
                        Value::List(mut t) | Value::Tuple(mut t) => {
                            let bytes = take_bytes(&mut t, 1)?;
                            replace(&dir.join(checked(text(&t, 0)?)?), &bytes)?;
                        }
                        other => return Err(Failure::Shape(format!("a set: {other:?}"))),
                    },
                    Value::Variant(tag, Some(key)) if tag == "delete" => match *key {
                        Value::Str(k) => remove(&dir.join(checked(k)?))?,
                        other => return Err(Failure::Shape(format!("a delete: {other:?}"))),
                    },
                    other => return Err(Failure::Shape(format!("a change: {other:?}"))),
                }
                Value::None
            }
            "scan" => {
                let dir = self.bucket(&a)?;
                let prefix = text(&a, 1)?;
                let after = optional_text(&a, 2)?;
                let limit = usize::try_from(number(&a, 3)?).unwrap_or(usize::MAX);
                let values = matches!(a.get(4), Some(Value::Bool(true)));
                let mut entries = Vec::new();
                for name in names(&dir)?
                    .into_iter()
                    .filter(|k| k.starts_with(&prefix))
                    .filter(|k| after.as_ref().is_none_or(|a| k > a))
                    .take(limit)
                {
                    let file = dir.join(&name);
                    let size = fs::metadata(&file)?.len();
                    let value = if values { read(&file)? } else { None };
                    entries.push(Value::record(vec![
                        ("key", Value::Str(name)),
                        ("size", Value::U64(size)),
                        ("value", Value::option(value.map(Value::Bytes))),
                    ]));
                }
                Value::List(entries)
            }
            "get-range" => {
                let file = self.file(&a, 1)?;
                Value::option(range(&file, number(&a, 2)?, number(&a, 3)?)?.map(Value::Bytes))
            }
            // Not used by `bramble-disk`: refused, plainly.
            other => return Err(Failure::Io(format!("{other} is not served by brambled"))),
        })
    }

    /// The directory of the bucket in argument 0.
    fn bucket(&self, a: &[Value]) -> Result<PathBuf, Failure> {
        let handle = match a.first() {
            Some(Value::Resource(_, h)) => *h,
            other => return Err(Failure::Shape(format!("want a bucket, got {other:?}"))),
        };
        self.buckets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(usize::try_from(handle).unwrap_or(usize::MAX))
            .cloned()
            .flatten()
            .ok_or_else(|| Failure::Shape(format!("no bucket {handle}")))
    }

    /// The file of the bucket in argument 0 named in argument `i`.
    fn file(&self, a: &[Value], i: usize) -> Result<PathBuf, Failure> {
        Ok(self.bucket(a)?.join(checked(text(a, i)?)?))
    }
}

/// Whether `name` is a file name a disk may hold.
fn valid(name: &str) -> bool {
    // Windows' device names, as a whole name or before a dot, are no files there.
    let stem = name.split('.').next().unwrap_or(name);
    let device = matches!(stem, "con" | "prn" | "aux" | "nul")
        || ((stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.len() == 4
            && stem.as_bytes().get(3).is_some_and(u8::is_ascii_digit));
    (1..=128).contains(&name.len())
        && !name.starts_with(['.', '-'])
        && !name.ends_with('.')
        && !device
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
}

/// Removes the temporary files a stop left in a disk's directory: written, never renamed, so
/// never a file of the disk.
fn sweep(dir: &Path) -> Result<(), Failure> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry
            .file_name()
            .to_str()
            .is_some_and(|n| n.starts_with(TEMPORARY))
        {
            remove(&entry.path())?;
        }
    }
    Ok(())
}

/// Flushes a directory's entries to the disk, on Unix (on Windows a directory cannot be opened
/// for it; see the module's docs).
fn flush_dir(dir: &Path) -> Result<(), Failure> {
    #[cfg(unix)]
    fs::File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

/// `name`, if it is [`valid`].
fn checked(name: String) -> Result<String, Failure> {
    if valid(&name) {
        Ok(name)
    } else {
        Err(Failure::Io(format!(
            "{name:?} is not a file name a disk holds"
        )))
    }
}

/// The names in a directory that are disk files, in ascending order.
fn names(dir: &Path) -> Result<Vec<String>, Failure> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir)? {
        if let Some(name) = entry?.file_name().to_str().filter(|n| valid(n)) {
            names.push(name.to_owned());
        }
    }
    names.sort_unstable();
    Ok(names)
}

/// A file's bytes, or `None` if there is no such file.
fn read(file: &Path) -> Result<Option<Vec<u8>>, Failure> {
    match fs::read(file) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Up to `len` bytes of a file from `offset`, or `None` if there is no such file.
fn range(file: &Path, offset: u64, len: u64) -> Result<Option<Vec<u8>>, Failure> {
    let mut f = match fs::File::open(file) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    f.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    f.take(len).read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

/// Writes a file whole: a temporary file beside it, flushed, renamed over it.
fn replace(file: &Path, bytes: &[u8]) -> Result<(), Failure> {
    let name = file
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| Failure::Io("a file without a name".to_owned()))?;
    let temporary = file.with_file_name(format!("{TEMPORARY}{name}"));
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    // Every file of the box's disks is its user's alone on Unix: a sign-in's among them.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut f = options.open(&temporary)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&temporary, file)?;
    if let Some(dir) = file.parent() {
        flush_dir(dir)?;
    }
    Ok(())
}

/// Removes a file; one that is not there is no error.
fn remove(file: &Path) -> Result<(), Failure> {
    match fs::remove_file(file) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn text(a: &[Value], i: usize) -> Result<String, Failure> {
    match a.get(i) {
        Some(Value::Str(s)) => Ok(s.clone()),
        other => Err(Failure::Shape(format!(
            "argument {i}: want a string, got {other:?}"
        ))),
    }
}

fn optional_text(a: &[Value], i: usize) -> Result<Option<String>, Failure> {
    match a.get(i).cloned().map(Value::into_option) {
        None | Some(None) => Ok(None),
        Some(Some(Value::Str(s))) => Ok(Some(s)),
        Some(other) => Err(Failure::Shape(format!("argument {i}: {other:?}"))),
    }
}

fn number(a: &[Value], i: usize) -> Result<u64, Failure> {
    match a.get(i) {
        Some(Value::U32(n)) => Ok(u64::from(*n)),
        Some(Value::U64(n)) => Ok(*n),
        other => Err(Failure::Shape(format!(
            "argument {i}: want a number, got {other:?}"
        ))),
    }
}

fn take_bytes(a: &mut [Value], i: usize) -> Result<Vec<u8>, Failure> {
    match a.get_mut(i) {
        Some(Value::Bytes(b)) => Ok(std::mem::take(b)),
        Some(Value::List(l)) if l.is_empty() => Ok(Vec::new()),
        other => Err(Failure::Shape(format!(
            "argument {i}: want bytes, got {other:?}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_file_names_are_disk_names() {
        for good in [
            "state",
            "log-0000000000000001",
            "snap-0000000000000041.0003",
            "lost-log-0000000000000001.1",
            "ab12",
            "console",
            "com10",
            "lpt",
            "nul-x",
            "x.nul",
            "conx.1",
        ] {
            assert!(valid(good), "{good}");
        }
        let long = "a".repeat(129);
        for bad in [
            "",
            "~log-1",
            ".hidden",
            "-x",
            "Log-1",
            "a/b",
            "a\\b",
            "..",
            "a b",
            long.as_str(),
            "con",
            "prn",
            "aux",
            "nul",
            "nul.x",
            "con.log-1",
            "com0",
            "com9",
            "lpt1",
            "lpt9.x",
            "log-1.",
            "a..",
        ] {
            assert!(!valid(bad), "{bad}");
        }
    }

    /// A temporary file a stop left is removed when the disk is opened; the disk's files stay.
    #[test]
    fn opening_a_disk_removes_what_a_stop_left() {
        let dir = std::env::temp_dir().join(format!("brambled-sweep-{}", std::process::id()));
        let disk = dir.join("state");
        fs::create_dir_all(&disk).expect("a directory");
        fs::write(disk.join("~log-0000000000000002"), b"half").expect("a leftover");
        fs::write(disk.join("log-0000000000000001"), b"whole").expect("a file");
        let server = Server {
            dir: dir.clone(),
            only: Only::AllBut(NOT_THE_NODES),
            buckets: Mutex::default(),
        };
        let opened = server.serve("open", vec![Value::Str("state".to_owned())]);
        assert!(opened.is_ok());
        let left: Vec<String> = fs::read_dir(&disk)
            .expect("the directory")
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .collect();
        assert_eq!(left, ["log-0000000000000001"]);
        let _ = fs::remove_dir_all(&dir);
    }

    /// The node opens no disk of the meeting device's or the edge device's, and each of those none but
    /// its own: the signaller root is the meeting device's file alone, a secret the edge's.
    #[test]
    fn a_device_opens_only_its_own_disks() {
        let dir = std::env::temp_dir().join(format!("brambled-only-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("a directory");
        let open = |only: Only, name: &str| {
            let server = Server {
                dir: dir.clone(),
                only,
                buckets: Mutex::default(),
            };
            server
                .serve("open", vec![Value::Str(name.to_owned())])
                .is_ok()
        };
        let node = || Only::AllBut(NOT_THE_NODES);
        let meeting = || Only::These(vec![bramble_box::MEETING_DISK.to_owned()]);
        assert!(open(node(), "state"));
        assert!(!open(node(), "meeting"));
        assert!(!open(node(), "secrets"));
        assert!(!open(node(), "leases"));
        assert!(open(meeting(), "meeting"));
        assert!(!open(meeting(), "state"));
        let edge = || {
            Only::These(vec![
                bramble_box::SECRETS_DISK.to_owned(),
                bramble_box::LEASES_DISK.to_owned(),
            ])
        };
        assert!(open(edge(), "secrets") && open(edge(), "leases"));
        assert!(!open(edge(), "meeting") && !open(edge(), "state"));
        // The sign-in device (decision 0091) declares its own disk alone: it opens no secret, no
        // lease and none of the node's, and the node does not open it.
        let sign_in = || Only::These(vec![bramble_box::SIGN_IN_DISK.to_owned()]);
        assert!(open(sign_in(), "sign-in"));
        for other in ["secrets", "leases", "meeting", "state", "objects"] {
            assert!(!open(sign_in(), other), "{other}");
        }
        assert!(!open(node(), "sign-in"));
        // What a device declares: names a file may have, no image.
        let disk = |fields: Vec<(&str, Value)>| Value::List(vec![Value::record(fields)]);
        assert_eq!(
            declared(&disk(vec![("name", Value::Str("meeting".into()))])),
            Ok(Declared(vec!["meeting".into()]))
        );
        assert!(declared(&disk(vec![("name", Value::Str("../x".into()))])).is_err());
        assert!(
            declared(&disk(vec![
                ("name", Value::Str("meeting".into())),
                ("initial", Value::Bytes(vec![1]))
            ]))
            .is_err()
        );
        assert!(declared(&Value::Str("meeting".into())).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
