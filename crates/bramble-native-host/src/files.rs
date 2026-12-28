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
//! | `durable.mode()`, `durable.sync()` | which of the two below, and the flush of the second |
//!
//! A name is a file name already, on every system: 1 to 128 bytes of `a`-`z`, `0`-`9`, `.` and
//! `-`, not starting with `.` or `-`, not ending with `.`, and not one of Windows' device names
//! (`con`, `prn`, `aux`, `nul`, `com0` to `com9`, `lpt0` to `lpt9`), alone or before a `.`. The
//! host refuses any other, and never makes two files change together (a write of more than one
//! change is refused). It reads no byte of what it stores.
//!
//! **Two kinds of disk.** A home (a workbench's, or a device's beside it; decision 0096) is thousands of files
//! at a time, and one flushed after the other each waits for the disk: such a disk says `on-sync`. What is
//! written to it stays beside its name, as `~<name>`, and is read from there, until its device calls
//! `sync`: then all of it is flushed together, and only then does each take its name. So no name ever
//! leads to bytes that a power loss may take, new or in another's place. Every other disk says
//! `each-call`, and `sync` has nothing to do:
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

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{ErrorKind, Read, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use wasmnet_disk::{BATCH, DURABLE, ORDERED, STORE};
use wasmnet_host::sim::ext::{DeviceExt, DeviceSetup, ExtOption, NetworkExtension};
use wasmnet_host::sim::value::Value;
use wasmnet_host::sim::{ImportServer, Interface, Served};

/// The prefix of a file being written: never a valid name, so never listed.
const TEMPORARY: &str = "~";

/// How many files are flushed at once: what waits for the disk together is written together.
const FLUSHED_AT_ONCE: usize = 32;

/// The disks of the box's own devices that its node may not open: the meeting device's, the HTTP
/// edge device's two, the sign-in device's (decision 0091) and the workbench's two (0096); and the folder of installed
/// environments (0117), which is no disk. Those of a
/// device beside it are known by [`bramble_box::BESIDE`].
const NOT_THE_NODES: &[&str] = &[
    bramble_box::MEETING_DISK,
    bramble_box::SECRETS_DISK,
    bramble_box::LEASES_DISK,
    bramble_box::SIGN_IN_DISK,
    bramble_box::WORKBENCH_DISK,
    bramble_box::WORKBENCH_FILES,
    crate::devenv::FOLDER,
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
    /// Where the disks of what the box's owner brought are, by the disk's name: the
    /// workbench's files and those of each device beside it, read and never written (decision 0096).
    brought: BTreeMap<String, Brought>,
}

impl Files {
    /// The disks of device `node` under `dir`, which must exist.
    pub(crate) fn new(dir: PathBuf, node: String) -> Self {
        Self {
            dir,
            node,
            brought: BTreeMap::new(),
        }
    }

    /// The same, with what the owner brought: each disk's name and its directory.
    pub(crate) fn with_brought(mut self, disks: BTreeMap<String, Brought>) -> Self {
        self.brought = disks;
        self
    }
}

/// The disks in `dir`, a box's directory, of the devices beside its workbench, whichever they were.
pub(crate) fn beside(dir: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .filter(|e| (e.file_name().to_str()).is_some_and(|n| n.starts_with(bramble_box::BESIDE)))
        .map(|e| e.path())
        .collect()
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
            brought: self.brought.clone(),
            buckets: Mutex::default(),
            loose: Mutex::default(),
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
    /// Every one but these and those of the devices beside a workbench (the node).
    AllBut(&'static [&'static str]),
    /// These (a device of the box's own, what it declared).
    These(Vec<String>),
}

impl Only {
    fn allows(&self, name: &str) -> bool {
        match self {
            Only::AllBut(not) => !not.contains(&name) && !name.starts_with(bramble_box::BESIDE),
            Only::These(names) => names.iter().any(|n| n == name),
        }
    }
}

/// One device's disks.
struct Server {
    dir: PathBuf,
    only: Only,
    /// What the owner brought ([`Files::brought`]).
    brought: BTreeMap<String, Brought>,
    /// Open buckets by handle (`None` once dropped).
    buckets: Mutex<Vec<Option<Bucket>>>,
    /// The names written to each `on-sync` disk's directory since its last `sync`: each is beside its
    /// name still.
    loose: Mutex<BTreeMap<PathBuf, BTreeSet<String>>>,
}

/// Where a disk of what the owner brought is.
#[derive(Clone, Debug)]
pub(crate) enum Brought {
    /// A directory.
    Folder(PathBuf),
    /// Inside one file.
    Inside(Arc<Inside>),
}

/// The files inside one file that is held open (`bramble-devenv`, decisions 0117 and 0119): each is a range of
/// it, read when it is asked for. Another file may take its name meanwhile: what is open stays what
/// it was.
#[derive(Debug)]
pub(crate) struct Inside {
    pub(crate) file: Mutex<fs::File>,
    /// Where each begins, and its length.
    pub(crate) parts: BTreeMap<String, (u64, u64)>,
}

impl Inside {
    /// `len` bytes of the file itself from `at`, or as many as there are.
    pub(crate) fn range(&self, at: u64, len: u64) -> std::io::Result<Vec<u8>> {
        let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        file.seek(SeekFrom::Start(at))?;
        let mut bytes = Vec::new();
        Read::by_ref(&mut *file).take(len).read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    /// Up to `len` bytes of the file `name` from `offset`, or `None` if there is no such file.
    pub(crate) fn read(
        &self,
        name: &str,
        offset: u64,
        len: u64,
    ) -> std::io::Result<Option<Vec<u8>>> {
        let Some(&(at, held)) = self.parts.get(name) else {
            return Ok(None);
        };
        let from = offset.min(held);
        self.range(at + from, len.min(held - from)).map(Some)
    }
}

/// An open disk: its directory, and whether it is only read.
#[derive(Clone)]
struct Bucket {
    dir: PathBuf,
    read_only: bool,
    /// Whether what is written lasts at a `sync` alone.
    on_sync: bool,
    /// The disk is the files inside one file, and `dir` is none.
    inside: Option<Arc<Inside>>,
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
        if let Some(said) = self.inside(function, &a)? {
            return Ok(said);
        }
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
                if name == bramble_box::WORKBENCH_FILES || name.ends_with(bramble_box::BESIDE_FILES)
                {
                    // What the owner brought: no directory of the box's, and nothing of it changed.
                    let (dir, inside) = match self.brought.get(&name) {
                        Some(Brought::Folder(dir)) if dir.is_dir() => (dir.clone(), None),
                        Some(Brought::Inside(inside)) => (PathBuf::new(), Some(Arc::clone(inside))),
                        _ => return Err(Failure::Io("no files were brought".to_owned())),
                    };
                    return self.opened(Bucket {
                        dir,
                        read_only: true,
                        on_sync: false,
                        inside,
                    });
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
                sweep(&dir, &self.waiting(&dir))?;
                self.opened(Bucket {
                    dir,
                    read_only: false,
                    on_sync: on_sync(&name),
                    inside: None,
                })?
            }
            "[method]bucket.get" => Value::option(read(&self.file(&a, 1)?)?.map(Value::Bytes)),
            "[method]bucket.set" => {
                let bytes = take_bytes(&mut a, 2)?;
                let bucket = self.written(&a)?;
                self.replace(&bucket, text(&a, 1)?, &bytes)?;
                Value::None
            }
            "[method]bucket.delete" => {
                self.remove(&self.written(&a)?.dir, text(&a, 1)?)?;
                Value::None
            }
            "write" => {
                let bucket = self.written(&a)?;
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
                            self.replace(&bucket, text(&t, 0)?, &bytes)?;
                        }
                        other => return Err(Failure::Shape(format!("a set: {other:?}"))),
                    },
                    Value::Variant(tag, Some(key)) if tag == "delete" => match *key {
                        Value::Str(k) => self.remove(&bucket.dir, k)?,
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
                let waiting = self.waiting(&dir);
                let mut all = names(&dir)?;
                all.extend(waiting.iter().cloned());
                all.sort_unstable();
                all.dedup();
                for name in all
                    .into_iter()
                    .filter(|k| k.starts_with(&prefix))
                    .filter(|k| after.as_ref().is_none_or(|a| k > a))
                    .take(limit)
                {
                    let file = place(&dir, &name, &waiting);
                    let size = fs::metadata(&file)?.len();
                    let value = if values { read(&file)? } else { None };
                    entries.push(entry(name, size, value));
                }
                Value::List(entries)
            }
            "get-range" => {
                let file = self.file(&a, 1)?;
                Value::option(range(&file, number(&a, 2)?, number(&a, 3)?)?.map(Value::Bytes))
            }
            "mode" => {
                let mode = if self.open_bucket(&a)?.on_sync {
                    "on-sync"
                } else {
                    "each-call"
                };
                Value::Enum(mode.to_owned())
            }
            "sync" => {
                let dir = self.open_bucket(&a)?.dir;
                let waiting = self.loose().remove(&dir).unwrap_or_default();
                settle(&dir, &waiting)?;
                Value::None
            }
            // Not used by `bramble-disk`: refused, plainly.
            other => return Err(Failure::Io(format!("{other} is not served by brambled"))),
        })
    }

    /// What `function` answers of the files inside one file, if the bucket in argument 0 is such a
    /// disk.
    fn inside(&self, function: &str, a: &[Value]) -> Result<Option<Value>, Failure> {
        if !matches!(function, "[method]bucket.get" | "scan" | "get-range") {
            return Ok(None);
        }
        let Some(inside) = self.open_bucket(a)?.inside else {
            return Ok(None);
        };
        let of = |from, len| -> Result<Value, Failure> {
            let bytes = inside.read(&text(a, 1)?, from, len)?;
            Ok(Value::option(bytes.map(Value::Bytes)))
        };
        let said = match function {
            "scan" => {
                let (prefix, after) = (text(a, 1)?, optional_text(a, 2)?);
                let limit = usize::try_from(number(a, 3)?).unwrap_or(usize::MAX);
                let values = matches!(a.get(4), Some(Value::Bool(true)));
                let names = (inside.parts.iter())
                    .filter(|(k, _)| k.starts_with(&prefix))
                    .filter(|(k, _)| after.as_ref().is_none_or(|a| *k > a))
                    .take(limit);
                let entries = names.map(|(name, (_, held))| {
                    let value = if values {
                        inside.read(name, 0, *held)?
                    } else {
                        None
                    };
                    Ok(entry(name.clone(), *held, value))
                });
                Value::List(entries.collect::<Result<_, Failure>>()?)
            }
            "get-range" => of(number(a, 2)?, number(a, 3)?)?,
            _ => of(0, u64::MAX)?,
        };
        Ok(Some(said))
    }

    /// `bucket`'s handle, now open.
    fn opened(&self, bucket: Bucket) -> Result<Value, Failure> {
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        buckets.push(Some(bucket));
        let handle = u32::try_from(buckets.len() - 1)
            .map_err(|_| Failure::Io("too many open disks".to_owned()))?;
        Ok(Value::resource("bucket", handle))
    }

    /// The directory of the bucket in argument 0, to read.
    fn bucket(&self, a: &[Value]) -> Result<PathBuf, Failure> {
        Ok(self.open_bucket(a)?.dir)
    }

    /// The bucket in argument 0, to write.
    fn written(&self, a: &[Value]) -> Result<Bucket, Failure> {
        let bucket = self.open_bucket(a)?;
        if bucket.read_only {
            return Err(Failure::Io("this disk is only read".to_owned()));
        }
        Ok(bucket)
    }

    /// Writes the file `name` of `bucket` whole, to last and to take its name at once or at the next
    /// `sync`.
    fn replace(&self, bucket: &Bucket, name: String, bytes: &[u8]) -> Result<(), Failure> {
        let name = checked(name)?;
        let file = temporary(&bucket.dir, &name);
        if bucket.on_sync {
            let mut loose = self.loose();
            let waiting = loose.entry(bucket.dir.clone()).or_default();
            waiting.remove(&name);
            write(&file, bytes)?;
            waiting.insert(name);
            return Ok(());
        }
        write(&file, bytes)?;
        flush_files(&[file])?;
        take_name(&bucket.dir, &name)?;
        flush_dir(&bucket.dir)
    }

    /// Removes the file `name`, and what was written of it and has not its name yet.
    fn remove(&self, dir: &Path, name: String) -> Result<(), Failure> {
        let name = checked(name)?;
        if let Some(waiting) = self.loose().get_mut(dir)
            && waiting.remove(&name)
        {
            remove(&temporary(dir, &name))?;
        }
        remove(&dir.join(name))
    }

    fn loose(&self) -> MutexGuard<'_, BTreeMap<PathBuf, BTreeSet<String>>> {
        self.loose.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The names of the disk at `dir` whose files are beside them still.
    fn waiting(&self, dir: &Path) -> BTreeSet<String> {
        self.loose().get(dir).cloned().unwrap_or_default()
    }

    fn open_bucket(&self, a: &[Value]) -> Result<Bucket, Failure> {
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
        let dir = self.bucket(a)?;
        let name = checked(text(a, i)?)?;
        Ok(place(&dir, &name, &self.waiting(&dir)))
    }
}

/// Where the file `name` of the disk at `dir` is written before it takes its name.
fn temporary(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{TEMPORARY}{name}"))
}

/// Where the file `name` of the disk at `dir` is read, given the names that wait for a `sync`.
fn place(dir: &Path, name: &str, waiting: &BTreeSet<String>) -> PathBuf {
    if waiting.contains(name) {
        temporary(dir, name)
    } else {
        dir.join(name)
    }
}

/// Gives what waits beside the name `name` that name, in the place of what had it.
fn take_name(dir: &Path, name: &str) -> Result<(), Failure> {
    Ok(fs::rename(temporary(dir, name), dir.join(name))?)
}

/// Flushes the files of the disk at `dir` that wait beside their names, together, and then gives each
/// its name. If one does not reach the disk none takes its name, and what waited is gone, as after a
/// power loss: a second flush may say yes to bytes that a first one lost.
fn settle(dir: &Path, waiting: &BTreeSet<String>) -> Result<(), Failure> {
    if waiting.is_empty() {
        return Ok(());
    }
    let files: Vec<PathBuf> = waiting.iter().map(|name| temporary(dir, name)).collect();
    let done = flush_files(&files)
        .map_err(Failure::from)
        .and_then(|()| waiting.iter().try_for_each(|name| take_name(dir, name)))
        .and_then(|()| flush_dir(dir));
    if done.is_err() {
        for file in &files {
            let _ = remove(file);
        }
    }
    done
}

/// Whether the disk `name` holds a home, whose device says when what it wrote is to last.
fn on_sync(name: &str) -> bool {
    name == bramble_box::WORKBENCH_DISK || name.starts_with(bramble_box::BESIDE)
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
/// never a file of the disk. Those that wait for a `sync` stay.
fn sweep(dir: &Path, waiting: &BTreeSet<String>) -> Result<(), Failure> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry
            .file_name()
            .to_str()
            .and_then(|n| n.strip_prefix(TEMPORARY))
            .is_some_and(|n| !waiting.contains(n))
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

/// Flushes files, [`FLUSHED_AT_ONCE`] at a time.
fn flush_files(files: &[PathBuf]) -> std::io::Result<()> {
    // Windows flushes only what may be written.
    let flush = |file: &PathBuf| fs::OpenOptions::new().write(true).open(file)?.sync_all();
    if let [file] = files {
        return flush(file);
    }
    let each = files.len().div_ceil(FLUSHED_AT_ONCE).max(1);
    std::thread::scope(|scope| {
        let parts: Vec<_> = files
            .chunks(each)
            .map(|part| scope.spawn(move || part.iter().try_for_each(flush)))
            .collect();
        parts.into_iter().try_for_each(|part| {
            let ended = part.join();
            ended.unwrap_or_else(|_| Err(ErrorKind::Other.into()))
        })
    })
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

/// Writes `bytes` to `file`, in the place of what it had.
fn write(file: &Path, bytes: &[u8]) -> Result<(), Failure> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    // Every file of the box's disks is its user's alone on Unix: a sign-in's among them.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(file)?.write_all(bytes)?;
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

/// One entry of a `scan`.
fn entry(name: String, size: u64, value: Option<Vec<u8>>) -> Value {
    Value::record(vec![
        ("key", Value::Str(name)),
        ("size", Value::U64(size)),
        ("value", Value::option(value.map(Value::Bytes))),
    ])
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
            brought: BTreeMap::new(),
            buckets: Mutex::default(),
            loose: Mutex::default(),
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
                brought: BTreeMap::new(),
                buckets: Mutex::default(),
                loose: Mutex::default(),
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
        // Nor the workbench's home and files (decision 0096); no other device opens them.
        assert!(!open(node(), "workbench") && !open(node(), "workbench-files"));
        assert!(!open(node(), "devenvs"));
        assert!(!open(edge(), "workbench") && !open(sign_in(), "workbench"));
        // Nor those of a device beside it, which opens its own and no other's (section 5).
        let builder = || Only::These(vec!["beside-builder".to_owned()]);
        assert!(open(builder(), "beside-builder") && !open(node(), "beside-builder"));
        assert!(!open(node(), "beside-builder.files") && !open(builder(), "beside-lab"));
        assert!(!open(builder(), "workbench") && !open(builder(), "state"));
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

    /// On a home's disk what is written is read at once and has its name only once it was flushed: until
    /// the `sync` the name leads to what it led to before, and it does so still if the flush fails.
    /// Every other disk flushes and names at each call.
    #[test]
    fn no_name_leads_to_bytes_that_were_not_flushed() {
        let dir = std::env::temp_dir().join(format!("brambled-loose-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a directory");
        let server = Server {
            dir: dir.clone(),
            only: Only::These(["workbench", "secrets"].map(str::to_owned).to_vec()),
            brought: BTreeMap::new(),
            buckets: Mutex::default(),
            loose: Mutex::default(),
        };
        let text = |s: &str| Value::Str(s.to_owned());
        let open = |disk: &str| server.serve("open", vec![text(disk)]).ok().expect("opened");
        let set = |bucket: &Value, name: &str, bytes: &[u8]| {
            let set = vec![bucket.clone(), text(name), Value::Bytes(bytes.to_vec())];
            assert!(server.serve("[method]bucket.set", set).is_ok());
        };
        let reads = |bucket: &Value, name: &str, bytes: &[u8]| {
            let said = server.serve("[method]bucket.get", vec![bucket.clone(), text(name)]);
            said.ok() == Some(Value::option(Some(Value::Bytes(bytes.to_vec()))))
        };
        let sync = |bucket: &Value| server.serve("sync", vec![bucket.clone()]).is_ok();
        let mode = |bucket: &Value| server.serve("mode", vec![bucket.clone()]).ok();
        // What a power loss leaves at the least: what has its name.
        let named = |disk: &str, name: &str| fs::read(dir.join(disk).join(name)).ok();

        let secrets = open("secrets");
        assert_eq!(mode(&secrets), Some(Value::Enum("each-call".to_owned())));
        set(&secrets, "a", b"one");
        assert_eq!(named("secrets", "a"), Some(b"one".to_vec()));

        let home = open("workbench");
        assert_eq!(mode(&home), Some(Value::Enum("on-sync".to_owned())));
        // A name that is new, and one that is there.
        set(&home, "index", b"old");
        assert!(reads(&home, "index", b"old"));
        assert_eq!(named("workbench", "index"), None);
        assert!(sync(&home));
        for n in 0..100 {
            set(&home, &format!("piece-{n}"), &[7; 9]);
        }
        set(&home, "index", b"new");
        assert_eq!(named("workbench", "index"), Some(b"old".to_vec()));
        assert_eq!(named("workbench", "piece-5"), None);
        // Read and removed by its name, and kept when the disk is opened once more.
        let again = open("workbench");
        assert!(reads(&again, "index", b"new"));
        let gone = vec![again, text("piece-7")];
        assert!(server.serve("[method]bucket.delete", gone).is_ok());
        assert!(sync(&home) && sync(&home));
        assert_eq!(named("workbench", "index"), Some(b"new".to_vec()));
        assert_eq!(named("workbench", "piece-5"), Some(vec![7; 9]));
        assert_eq!(named("workbench", "piece-7"), None);

        // One of them cannot be flushed: none takes its name, and the next `sync` has nothing left.
        set(&home, "index", b"newer");
        set(&home, "piece-100", b"lost");
        fs::remove_file(dir.join("workbench").join("~piece-100")).expect("it waited there");
        assert!(!sync(&home));
        assert!(reads(&home, "index", b"new"));
        assert!(sync(&home));
        assert_eq!(named("workbench", "index"), Some(b"new".to_vec()));
        let _ = fs::remove_dir_all(&dir);
    }

    /// The workbench's files are what its owner brought, where they are: read, never written, and
    /// refused in words when none were brought (decision 0096).
    #[test]
    fn what_the_owner_brought_is_read_and_never_written() {
        let dir = std::env::temp_dir().join(format!("brambled-brought-{}", std::process::id()));
        let brought = dir.join("version-1").join("files");
        fs::create_dir_all(&brought).expect("a directory");
        fs::write(brought.join("start"), b"hello, bench").expect("a file");
        let server = |brought: Option<PathBuf>| Server {
            dir: dir.join("box"),
            only: Only::These(vec![bramble_box::WORKBENCH_FILES.to_owned()]),
            brought: (brought.into_iter())
                .map(|dir| {
                    (
                        bramble_box::WORKBENCH_FILES.to_owned(),
                        Brought::Folder(dir),
                    )
                })
                .collect(),
            buckets: Mutex::default(),
            loose: Mutex::default(),
        };
        let name = || vec![Value::Str("workbench-files".to_owned())];
        assert!(server(None).serve("open", name()).is_err());
        let server = server(Some(brought.clone()));
        let bucket = server.serve("open", name()).ok().expect("opened");
        let start = || Value::Str("start".to_owned());
        let read = server.serve(
            "get-range",
            vec![bucket.clone(), start(), Value::U64(7), Value::U64(9)],
        );
        assert_eq!(
            read.ok(),
            Some(Value::option(Some(Value::Bytes(b"bench".to_vec()))))
        );
        let set = vec![bucket.clone(), start(), Value::Bytes(b"other".to_vec())];
        assert!(matches!(
            server.serve("[method]bucket.set", set),
            Err(Failure::Io(why)) if why == "this disk is only read"
        ));
        assert!(
            server
                .serve("[method]bucket.delete", vec![bucket, start()])
                .is_err()
        );
        assert_eq!(
            fs::read(brought.join("start")).expect("kept"),
            b"hello, bench"
        );
        assert!(!dir.join("box").exists(), "nothing made in the box");
        let _ = fs::remove_dir_all(&dir);
    }
}
