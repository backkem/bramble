//! The workbench as a component: its listener, wasmshim's node with its console on the page, and
//! the home between the guest's filesystem and the disk. Compiled for wasm only.

// The bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddrV4};
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::task::Poll;

use wasip3::clocks::{monotonic_clock, system_clock};
use wasip3::sockets::ip_name_lookup;
use wasip3::sockets::types::{
    IpAddress, IpAddressFamily, IpSocketAddress, Ipv4SocketAddress, TcpSocket,
};
use wasmshim_linux::debug::DescriptorKind;
use wasmshim_linux::net::{NetState, Proto};
use wasmshim_linux::vfs::{self, Ino, Vfs};
use wasmshim_linux::{Host, Kernel, NetInterface, Spawn};
use wasmshim_linux_abi::Errno;
use wasmshim_linux_abi::structs::{Stat, Timespec};
use wasmshim_linux_node::dns::Lookup;
use wasmshim_linux_node::net::SocketExt;
use wasmshim_linux_node::{
    Loop, NodeExt, Notify, Options, Restorer, Stdio, device_now, run_program,
};
use wit_bindgen::{StreamReader, StreamResult, StreamWriter};

mod ears;

use ears::{Change, Ears};

use crate::home::{
    Damaged, Entry, Hash, INDEX, Index, Kind, PIECE, PIECES, Reading, Writing, full, hash, past,
    piece_name, rest, work,
};
use crate::page::{self, Call};
use crate::pause::Pause;
use crate::screen::{Screen, resized};
use crate::settings::{Settings, Zone, pem};
use crate::{CONFIG, DISK, FILES, SETTINGS};

wasmnet_app_kit::app_bindings!();

mod disk {
    wit_bindgen::generate!({
        inline: "package bramble:workbench-disks;
            world disks {
                import wasi:keyvalue/store@0.2.0-draft2;
                import wasmnet:keyvalue-ext/ordered@0.1.0;
                import wasmnet:keyvalue-ext/durable@0.1.0;
            }",
        path: ["../../wit/deps/keyvalue", "../../wit/deps/keyvalue-ext"],
        generate_all,
    });
}

mod out {
    wit_bindgen::generate!({
        inline: "package bramble:workbench-out;
            world out {
                import bramble:tcp-out/tasks@0.1.0;
            }",
        path: "../bramble-tcp-out/wit",
        generate_all,
    });
}

use disk::wasi::keyvalue::store::{self, Bucket};
use disk::wasmnet::keyvalue_ext::{durable, ordered};
use wasmnet::sockets_ext::interfaces;

/// How long a connection may take to send its request, in milliseconds as all that follow.
const REQUEST_WAIT: u64 = 10_000;
/// How long the node's answer may be silent: another box may have to be asked for the bytes.
const ANSWER_WAIT: u64 = 60_000;
/// How long the console may be silent before a page is sent a byte that shows nothing: less than
/// the node waits for an answer to go on.
const SILENT: u64 = 10_000;
/// How long a program that listens hears nothing of a page, in milliseconds: a page with a microphone says something each second.
const NO_PAGE: u64 = 4000;
/// The least time from one start of the program to the next.
const STARTS_APART: u64 = 10_000;
/// The most bytes of one slice of a look at the home.
const SLICE: usize = 1024 * 1024;
/// How many pieces of a home are written before the disk is asked to make them last: together, since one
/// at a time each waits for the disk.
const TOGETHER: usize = 64;
/// The most paths of one slice of listing it.
const PATHS: usize = 2000;
/// What a path counts of a slice elsewhere, in bytes: about as much work.
const PATH: usize = 512;
/// The guest's own names of addresses.
const HOSTS: &str = "/etc/hosts";
/// Where what the development environments beside this machine say of themselves is.
const DEVENVS: &str = "/etc/devenv/";
/// The guest's table of time zones, and the file of its own.
const ZONES: &str = "/usr/share/zoneinfo/";
const LOCALTIME: &str = "/etc/localtime";
/// How much of what a program without a page wrote last is said when it ends.
const LAST: u64 = 200;
/// A home of so many bytes is said to be put back and saved, and how far; and the step it is said in.
const SAID_FROM: u64 = 64 << 20;
/// The most bytes of a line the host types.
const LINE: usize = 1024;
/// The most bytes of the screen sent at once.
const SCREEN: usize = 64 * 1024;

/// An event of the device's journal and its fields: never what is typed or shown.
fn journal(kind: &str, fields: &[(&str, String)]) {
    wasmnet_app_kit::event(kind, fields);
}

/// The device's clock, in milliseconds.
fn now_ms() -> u64 {
    monotonic_clock::now() / 1_000_000
}

/// `f`, or none if `other` is over before it.
async fn first<T, U>(f: impl Future<Output = T>, other: impl Future<Output = U>) -> Option<T> {
    let mut f = pin!(f);
    let mut other = pin!(other);
    std::future::poll_fn(|cx| {
        if let Poll::Ready(v) = f.as_mut().poll(cx) {
            return Poll::Ready(Some(v));
        }
        other.as_mut().poll(cx).map(|_| None)
    })
    .await
}

async fn sleep(ms: u64) {
    let until = monotonic_clock::now().saturating_add(ms.saturating_mul(1_000_000));
    monotonic_clock::wait_until(until).await;
}

/// Work that may be long, cut: a device that computes long without a pause is ended.
#[derive(Default)]
struct Slice(Cell<usize>);

impl Slice {
    /// `bytes` more were worked on; a pause once they are [`SLICE`].
    async fn spend(&self, bytes: usize) {
        let used = self.0.get().saturating_add(bytes);
        self.0.set(if used < SLICE { used } else { 0 });
        if used >= SLICE {
            sleep(1).await;
        }
    }
}

/// `f`, or none once `ms` have passed.
async fn within<T>(ms: u64, f: impl Future<Output = T>) -> Option<T> {
    first(f, sleep(ms)).await
}

// ---------------------------------------------------------------------------------------------
// The disks.

fn open(name: &str) -> Result<Bucket, String> {
    store::open(name).map_err(|e| format!("the disk {name}: {e:?}"))
}

fn set(disk: &Bucket, name: &str, bytes: Vec<u8>) -> Result<(), String> {
    ordered::write(disk, &[ordered::Change::Set((name.to_owned(), bytes))])
        .map_err(|e| format!("writing {name}: {e:?}"))
}

// ---------------------------------------------------------------------------------------------
// The home.

/// What the last look saw of a path: enough to tell that nothing changed.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Seen {
    ino: Ino,
    size: i64,
    changed: (i64, i64),
    touched: (i64, i64),
}

fn seen(stat: &Stat) -> Seen {
    Seen {
        ino: stat.ino,
        size: stat.size,
        changed: (stat.mtime.sec, stat.mtime.nsec),
        touched: (stat.ctime.sec, stat.ctime.nsec),
    }
}

/// What a look at the home came to.
#[derive(Clone, Copy, Default)]
struct Looked {
    /// How many paths it looked at, and how many bytes it read and wrote.
    paths: usize,
    bytes: u64,
    /// The bytes of the files that are kept.
    kept: u64,
}

/// The home's state: what is on the disk, and what the guest's filesystem was when it was put
/// there.
struct Home {
    disk: Bucket,
    slice: Slice,
    /// The paths that last, and the most bytes of their files that do.
    keep: Vec<String>,
    most: Option<u64>,
    /// The index as the disk has it.
    index: RefCell<Rc<Index>>,
    /// The pieces the disk has, whole.
    held: RefCell<BTreeSet<Hash>>,
    /// Those of them that were written since the disk last made everything last.
    loose: RefCell<Vec<Hash>>,
    seen: RefCell<BTreeMap<Vec<u8>, Seen>>,
    /// The files that were mapped into memory when they were last read, and when each may be read
    /// again: such a file changes without its time saying so.
    mapped: RefCell<BTreeMap<Vec<u8>, u64>>,
    /// The disk's last failure, so that one that stays is said once.
    failed: RefCell<Option<String>>,
}

/// A failure of the guest's filesystem, in words.
fn errno(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}

impl Home {
    /// Opens the disk and reads its index; a disk with none is an empty home.
    async fn open(disk: &str, keep: Vec<String>, most: Option<u64>) -> Result<Home, String> {
        let slice = Slice::default();
        let disk = open(disk)?;
        let index = match disk
            .get(INDEX)
            .map_err(|e| format!("reading the home: {e:?}"))?
        {
            None => Index::default(),
            Some(bytes) => {
                let damaged = |e: Damaged| {
                    format!(
                        "the home's index on the disk is damaged ({}): nothing is started, and \
                         nothing of it is changed",
                        e.0
                    )
                };
                let mut from = Reading::new(bytes).map_err(damaged)?;
                while !from.go(SLICE).map_err(damaged)? {
                    slice.spend(SLICE).await;
                }
                from.index
            }
        };
        // Pieces that a stop left before their index was written, or after.
        let mut named = BTreeMap::new();
        for entry in index.0.values() {
            if let Kind::File { pieces, .. } = &entry.kind {
                named.extend(pieces.iter().map(|h| (piece_name(h), *h)));
                slice.spend(PATH * (1 + pieces.len())).await;
            }
        }
        let (mut held, mut after) = (BTreeSet::new(), None::<String>);
        loop {
            let page = ordered::scan(&disk, PIECES, after.as_deref(), 4096, false)
                .map_err(|e| format!("reading the home: {e:?}"))?;
            let Some(last) = page.last() else { break };
            after = Some(last.key.clone());
            for entry in page {
                match named.get(&entry.key) {
                    Some(hash) => {
                        held.insert(*hash);
                    }
                    None => {
                        let _ = disk.delete(&entry.key);
                    }
                }
                slice.spend(PATH).await;
            }
        }
        Ok(Home {
            disk,
            slice,
            keep,
            most,
            index: RefCell::new(Rc::new(index)),
            held: RefCell::new(held),
            loose: RefCell::default(),
            seen: RefCell::default(),
            mapped: RefCell::default(),
            failed: RefCell::default(),
        })
    }

    /// Puts the home into a fresh guest, whose program has not started: each kept path the disk has
    /// takes the place of what the image has there. In slices, since what computes for as long as a
    /// large home needs is ended; `far` hears how many bytes of how many are there. A file with a
    /// damaged piece is left out and said. Any other failure is returned: a program that ran without
    /// the rest would have it taken for deleted.
    async fn restore(
        &self,
        kernel: &RefCell<Kernel>,
        far: impl Fn(u64, u64),
    ) -> Result<(), String> {
        let index = Rc::clone(&self.index.borrow());
        let all = index.bytes();
        let (mut paths, mut lost, mut bytes) = (0u32, 0u32, 0u64);
        for keep in &self.keep {
            let at = |path: &[u8], why: &str| format!("{}: {why}", String::from_utf8_lossy(path));
            if index.under(keep.as_bytes()).next().is_none() {
                continue;
            }
            empty(&mut kernel.borrow_mut().vfs, keep.as_bytes())
                .map_err(|why| at(keep.as_bytes(), &why))?;
            for (path, entry) in index.under(keep.as_bytes()) {
                paths += 1;
                let put = self.put(kernel, path, entry).await;
                if !put.map_err(|why| at(path, &why))? {
                    lost += 1;
                    let path = String::from_utf8_lossy(path).into_owned();
                    let why = "a piece of it is missing or damaged".to_owned();
                    journal("home-path-failed", &[("path", path), ("why", why)]);
                }
                if let Kind::File { size, .. } = entry.kind {
                    bytes += size;
                    far(bytes, all);
                }
                self.slice.spend(PATH).await;
            }
            // The directories' times once what is in them is there.
            for (path, entry) in index.under(keep.as_bytes()) {
                {
                    let vfs = &mut kernel.borrow_mut().vfs;
                    if let Ok(ino) = inode(vfs, path, false) {
                        let t = time(entry.changed);
                        vfs.set_times(ino, Some(t), Some(t), t);
                        let now = seen(&vfs.stat(ino));
                        self.seen.borrow_mut().insert(path.to_vec(), now);
                    }
                }
                self.slice.spend(PATH).await;
            }
        }
        journal(
            "home-restored",
            &[
                ("paths", paths.to_string()),
                ("lost", lost.to_string()),
                ("bytes", bytes.to_string()),
            ],
        );
        Ok(())
    }

    /// Puts `path` there; false if the disk has it damaged, and then nothing of it is there.
    async fn put(
        &self,
        kernel: &RefCell<Kernel>,
        path: &[u8],
        entry: &Entry,
    ) -> Result<bool, String> {
        let t = time(entry.changed);
        let ino = {
            let vfs = &mut kernel.borrow_mut().vfs;
            let (dir, name) = parent(vfs, path)?;
            match &entry.kind {
                Kind::Dir => match vfs.lookup(dir, &name) {
                    Ok(ino) => ino,
                    Err(_) => vfs.mkdir(dir, &name, entry.mode, t).map_err(errno)?,
                },
                Kind::Link(target) => vfs.symlink(dir, &name, target, t).map_err(errno)?,
                Kind::File { size, .. } => {
                    let ino = vfs.create(dir, &name, entry.mode, t).map_err(errno)?;
                    // Its length at once: grown piece by piece, a large one would be copied again
                    // and again, and need its room twice.
                    vfs.truncate(ino, *size, t).map_err(errno)?;
                    ino
                }
            }
        };
        if let Kind::File { pieces, .. } = &entry.kind
            && !self.fill(kernel, ino, pieces, t).await?
        {
            // A file that cannot be whole is not there at all.
            let vfs = &mut kernel.borrow_mut().vfs;
            let (dir, name) = parent(vfs, path)?;
            vfs.remove(dir, &name, false, t).map_err(errno)?;
            return Ok(false);
        }
        let vfs = &mut kernel.borrow_mut().vfs;
        vfs.chown(ino, entry.uid, entry.gid, t);
        if !matches!(entry.kind, Kind::Link(_)) {
            vfs.chmod(ino, entry.mode, t);
        }
        Ok(true)
    }

    /// Writes `pieces` into the file `ino`; false if one is not what its name says, and it counts as
    /// not there from then on.
    async fn fill(
        &self,
        kernel: &RefCell<Kernel>,
        ino: Ino,
        pieces: &[Hash],
        t: Timespec,
    ) -> Result<bool, String> {
        let mut at = 0u64;
        for piece in pieces {
            let bytes = self.disk.get(&piece_name(piece));
            let bytes = bytes.map_err(|e| format!("{e:?}"))?;
            let Some(bytes) = bytes.filter(|b| hash(b) == *piece) else {
                self.held.borrow_mut().remove(piece);
                return Ok(false);
            };
            {
                let vfs = &mut kernel.borrow_mut().vfs;
                vfs.write(ino, at, &bytes, t).map_err(errno)?;
            }
            at += bytes.len() as u64;
            self.slice.spend(bytes.len()).await;
        }
        Ok(true)
    }

    /// Looks at the kept paths and puts what changed on the disk. The guest goes on between slices.
    /// `last`: the box stops, nothing is put off to the next look, and `left` hears how many bytes
    /// are still to be read.
    async fn look(&self, kernel: &RefCell<Kernel>, last: bool, left: impl Fn(u64)) -> Looked {
        let mut looked = Looked::default();
        let said = self.look_into(kernel, last, left, &mut looked).await.err();
        if *self.failed.borrow() != said {
            match &said {
                Some(why) => journal("home-not-kept", &[("why", why.clone())]),
                None => journal("home-kept-again", &[]),
            }
            *self.failed.borrow_mut() = said;
        }
        looked
    }

    async fn look_into(
        &self,
        kernel: &RefCell<Kernel>,
        last: bool,
        left: impl Fn(u64),
        looked: &mut Looked,
    ) -> Result<(), String> {
        let found = self.paths(kernel).await;
        looked.paths = found.len();
        let files = || {
            found
                .iter()
                .filter(|(_, stat)| stat.mode & 0o170_000 == 0o100_000)
                .map(|(path, stat)| {
                    let size = u64::try_from(stat.size).unwrap_or(0);
                    (path.as_slice(), changed(stat), size)
                })
        };
        let past = self.most.map(|most| past(files(), most));
        // What there is to read, said before it is: a stop that does not wait for the end says what
        // of it was lost.
        let mut to_read = 0;
        for (path, _, size) in files() {
            if last && self.known(kernel, path, found.get(path), true).is_none() {
                to_read += size;
            }
            self.slice.spend(PATH).await;
        }
        left(to_read);
        // What each is to be on the disk: as it was, if nothing changed.
        let (mut index, mut now_seen) = (Index::default(), BTreeMap::new());
        let was = Rc::clone(&self.index.borrow());
        let mut fresh = false;
        for (path, stat) in &found {
            self.slice.spend(PATH).await;
            now_seen.insert(path.clone(), seen(stat));
            if past.as_ref().is_some_and(|p| p.contains(path.as_slice())) {
                continue;
            }
            let kind = match stat.mode & 0o170_000 {
                0o040_000 => Kind::Dir,
                0o100_000 => match self.known(kernel, path, Some(stat), last) {
                    Some(kind) => kind,
                    None => {
                        let kind = self.keep_file(kernel, stat, looked).await?;
                        let size = u64::try_from(stat.size).unwrap_or(0);
                        self.read(kernel, path, stat, size);
                        to_read = to_read.saturating_sub(size);
                        left(to_read);
                        kind
                    }
                },
                0o120_000 => {
                    let kernel = kernel.borrow();
                    if !kernel.vfs.exists(stat.ino) {
                        continue;
                    }
                    match kernel.vfs.readlink(stat.ino) {
                        Ok(target) => Kind::Link(target.to_vec()),
                        Err(_) => continue,
                    }
                }
                _ => continue,
            };
            if let Kind::File { size, .. } = kind {
                looked.kept += size;
            }
            let entry = Entry {
                mode: stat.mode & 0o7777,
                uid: stat.uid,
                gid: stat.gid,
                changed: changed(stat),
                kind,
            };
            fresh |= was.0.get(path) != Some(&entry);
            index.0.insert(path.clone(), entry);
        }
        if fresh || index.0.len() != was.0.len() {
            self.write_index(index, looked).await?;
        }
        let mut mapped = std::mem::take(&mut *self.mapped.borrow_mut());
        mapped.retain(|path, _| now_seen.contains_key(path));
        *self.mapped.borrow_mut() = mapped;
        *self.seen.borrow_mut() = now_seen;
        Ok(())
    }

    /// What the disk has of the file at `path`, if it need not be read again: its time and the rest
    /// say that nothing changed. One mapped into memory is read again though they do, but not
    /// before its reading is long past, unless this look is the `last`.
    fn known(
        &self,
        kernel: &RefCell<Kernel>,
        path: &[u8],
        stat: Option<&Stat>,
        last: bool,
    ) -> Option<Kind> {
        let stat = stat?;
        if self.seen.borrow().get(path) != Some(&seen(stat)) {
            return None;
        }
        let again = self.mapped.borrow().get(path).copied();
        let mapped = kernel.borrow().vfs.file_pages(stat.ino).is_some();
        let read = match again {
            Some(again) => last || !mapped || now_ms() >= again,
            None => mapped,
        };
        if read {
            return None;
        }
        Some(self.index.borrow().0.get(path)?.kind.clone())
    }

    /// The file at `path`, of `size` bytes, was read.
    fn read(&self, kernel: &RefCell<Kernel>, path: &[u8], stat: &Stat, size: u64) {
        let mut mapped = self.mapped.borrow_mut();
        if kernel.borrow().vfs.file_pages(stat.ino).is_some() {
            let again = now_ms().saturating_add(work(0, size) / 100);
            mapped.insert(path.to_vec(), again);
        } else {
            mapped.remove(path);
        }
    }

    /// Writes `index` in the place of what the disk has, then deletes the pieces nothing names any
    /// more.
    async fn write_index(&self, index: Index, looked: &mut Looked) -> Result<(), String> {
        let (mut out, mut named) = (Writing::default(), BTreeSet::new());
        for (path, entry) in &index.0 {
            out.put(path, entry).ok_or("a path too long to keep")?;
            let mut pieces = 0;
            if let Kind::File { pieces: its, .. } = &entry.kind {
                named.extend(its.iter().copied());
                pieces = its.len();
            }
            self.slice.spend(PATH * (1 + pieces)).await;
        }
        let bytes = out.end();
        looked.bytes += bytes.len() as u64;
        // What it names lasts before it does, and it before what it no longer names goes.
        self.sync()?;
        set(&self.disk, INDEX, bytes)?;
        self.sync()?;
        *self.index.borrow_mut() = Rc::new(index);
        let old: Vec<Hash> = self.held.borrow().difference(&named).copied().collect();
        for piece in old {
            self.disk
                .delete(&piece_name(&piece))
                .map_err(|e| format!("deleting a piece: {e:?}"))?;
            self.held.borrow_mut().remove(&piece);
            self.slice.spend(PATH).await;
        }
        Ok(())
    }

    /// Makes everything written so far last. Pieces that the disk then does not have are not held.
    fn sync(&self) -> Result<(), String> {
        let loose = self.loose.take();
        durable::sync(&self.disk).map_err(|e| {
            let mut held = self.held.borrow_mut();
            for piece in &loose {
                held.remove(piece);
            }
            format!("flushing the home: {e:?}")
        })
    }

    /// Every kept path and what it is now.
    async fn paths(&self, kernel: &RefCell<Kernel>) -> BTreeMap<Vec<u8>, Stat> {
        let mut found = BTreeMap::new();
        let mut dirs: Vec<Vec<u8>> = self.keep.iter().map(|k| k.clone().into_bytes()).collect();
        while !dirs.is_empty() {
            {
                let kernel = kernel.borrow();
                let vfs = &kernel.vfs;
                let until = found.len() + PATHS;
                while found.len() < until {
                    let Some(dir) = dirs.pop() else { break };
                    let Ok(ino) = inode(vfs, &dir, false) else {
                        continue;
                    };
                    found.insert(dir.clone(), vfs.stat(ino));
                    for child in vfs.readdir(ino).unwrap_or_default() {
                        if child.name == b"." || child.name == b".." {
                            continue;
                        }
                        let path = [&dir[..], b"/", &child.name].concat();
                        if vfs.is_dir(child.ino) {
                            dirs.push(path);
                        } else {
                            found.insert(path, vfs.stat(child.ino));
                        }
                    }
                }
            }
            if !dirs.is_empty() {
                sleep(1).await;
            }
        }
        found
    }

    /// Puts the pieces of a file the disk does not have there, and answers what the file is.
    async fn keep_file(
        &self,
        kernel: &RefCell<Kernel>,
        stat: &Stat,
        looked: &mut Looked,
    ) -> Result<Kind, String> {
        let end = u64::try_from(stat.size).unwrap_or(0);
        let (mut size, mut pieces) = (0u64, Vec::new());
        while size < end {
            let want = usize::try_from(end - size).unwrap_or(PIECE).min(PIECE);
            let mut bytes = vec![0u8; want];
            let mut got = 0;
            {
                let vfs = &mut kernel.borrow_mut().vfs;
                while got < want && vfs.exists(stat.ino) {
                    let into = bytes.get_mut(got..).unwrap_or_default();
                    match vfs.read(stat.ino, size + got as u64, into) {
                        Ok(n) if n > 0 => got += n,
                        _ => break,
                    }
                }
            }
            if got == 0 {
                break;
            }
            bytes.truncate(got);
            size += got as u64;
            looked.bytes += got as u64;
            let name = hash(&bytes);
            if !self.held.borrow().contains(&name) {
                set(&self.disk, &piece_name(&name), bytes)?;
                self.held.borrow_mut().insert(name);
                self.loose.borrow_mut().push(name);
                if self.loose.borrow().len() >= TOGETHER {
                    self.sync()?;
                }
            }
            pieces.push(name);
            self.slice.spend(got.max(SLICE / 32)).await;
            // A piece that is not full ends the file: if it grew since, the next look sees that it
            // changed.
            if got < PIECE {
                break;
            }
        }
        Ok(Kind::File { size, pieces })
    }
}

/// When a file was changed, as the index says it.
fn changed(stat: &Stat) -> (i64, u32) {
    let nsec = u32::try_from(stat.mtime.nsec).unwrap_or(0) % 1_000_000_000;
    (stat.mtime.sec, nsec)
}

fn time((sec, nsec): (i64, u32)) -> Timespec {
    Timespec {
        sec,
        nsec: i64::from(nsec),
    }
}

/// The inode at `path` of the machine's root.
fn inode(vfs: &Vfs, path: &[u8], follow: bool) -> Result<Ino, Errno> {
    Ok(vfs.resolve(vfs::ROOT_LOC, path, follow)?.ino)
}

/// The directory of `path`, made if it is not there, and the name in it.
fn parent(vfs: &mut Vfs, path: &[u8]) -> Result<(Ino, Vec<u8>), String> {
    let mut parts: Vec<&[u8]> = path
        .split(|b| *b == b'/')
        .filter(|p| !p.is_empty())
        .collect();
    let name = parts.pop().ok_or("no name")?.to_vec();
    let mut dir = vfs::ROOT;
    for part in parts {
        dir = match vfs.lookup(dir, part) {
            Ok(ino) => ino,
            Err(_) => vfs
                .mkdir(dir, part, 0o755, Timespec::default())
                .map_err(errno)?,
        };
    }
    Ok((dir, name))
}

/// Removes what is in the directory `path`, if it is there.
fn empty(vfs: &mut Vfs, path: &[u8]) -> Result<(), String> {
    let Ok(root) = inode(vfs, path, false) else {
        return Ok(());
    };
    let now = Timespec::default();
    // Each directory after the one it is in, so that the other way round each is empty.
    let (mut todo, mut dirs) = (vec![root], Vec::new());
    while let Some(dir) = todo.pop() {
        for child in vfs.readdir(dir).map_err(errno)? {
            if child.name == b"." || child.name == b".." {
                continue;
            }
            if vfs.is_dir(child.ino) {
                todo.push(child.ino);
                dirs.push((dir, child.name));
            } else {
                vfs.remove(dir, &child.name, false, now).map_err(errno)?;
            }
        }
    }
    for (dir, name) in dirs.iter().rev() {
        vfs.remove(*dir, name, true, now).map_err(errno)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The machine and its console.

struct Bench {
    /// Where the node answers for the apps deployed from here, if the config says.
    store: Option<SocketAddrV4>,
    screen: RefCell<Screen>,
    /// Something was written on the screen.
    wrote: Notify,
    typed: RefCell<Vec<u8>>,
    size: Cell<(u16, u16)>,
    /// The disk of the files the workbench came with, and that disk once opened.
    brought: String,
    files: OnceCell<Bucket>,
    /// The box stops, and the last look at the home was said to be over; and what tells the keeper.
    leaving: Cell<bool>,
    saved: Cell<bool>,
    asked: Notify,
    /// What the page tells beside the console; empty for nothing.
    notice: RefCell<String>,
    /// What the person is told of the microphone, if the machine has one; and that of this machine.
    hears: RefCell<Option<String>>,
    ears: RefCell<Option<Rc<Ears>>>,
    /// The machine that runs now, its home put back, and what wakes it.
    kernel: RefCell<Option<Rc<RefCell<Kernel>>>>,
    wake: RefCell<Option<Rc<Loop>>>,
}

impl Bench {
    /// Bytes typed, or a size told, in order.
    fn type_in(&self, bytes: &[u8]) {
        self.typed.borrow_mut().extend_from_slice(bytes);
        if let Some(l) = self.wake.borrow().as_ref() {
            l.wake.notify();
        }
    }

    fn show(&self, bytes: &[u8]) {
        self.screen.borrow_mut().write(bytes);
        self.wrote.notify();
    }

    /// A line of the workbench's own on the screen.
    fn say(&self, words: &str) {
        self.show(format!("\r\n[workbench] {words}\r\n").as_bytes());
    }

    /// Tells the page `words` beside the console, until it is told others.
    fn tell(&self, words: Option<String>) {
        let words = words.unwrap_or_default();
        if *self.notice.borrow() != words {
            if !words.is_empty() {
                journal("home-getting-full", &[("words", words.clone())]);
            }
            *self.notice.borrow_mut() = words;
            self.show(&self.told());
        }
    }

    /// The notice as the console's output carries it to the page: a control sequence of its own.
    fn told(&self) -> Vec<u8> {
        format!("\x1b]7770;{}\x07", self.notice.borrow()).into_bytes()
    }

    /// The page is told what a program of the guest wants of its microphone: a control sequence of its own.
    fn listens(self: &Rc<Self>, change: Change) {
        let word = match change {
            Change::Tries => "?".to_owned(),
            Change::Wants(count) => count.to_string(),
            Change::Ends => String::new(),
        };
        self.show(format!("\x1b]7771;{word}\x07").as_bytes());
        if let Change::Wants(count) = change {
            wit_bindgen::spawn_local(waits(self.clone(), count));
        }
    }

    /// The `count`-th program that wanted it hears `sound`, or no more with `None`. Whether it still listened.
    fn hear(self: &Rc<Self>, count: u32, sound: Option<&[u8]>) -> bool {
        let (ears, kernel) = (self.ears.borrow().clone(), self.kernel.borrow().clone());
        let (Some(ears), Some(kernel)) = (ears, kernel) else {
            return false;
        };
        if !ears.is(count) {
            return false;
        }
        ears.last.set(now_ms());
        match sound {
            Some(sound) => ears.hear(&mut kernel.borrow_mut(), sound),
            None => {
                ears.end(&mut kernel.borrow_mut());
                self.listens(Change::Ends);
            }
        }
        if let Some(l) = self.wake.borrow().as_ref() {
            l.wake.notify();
        }
        true
    }

    /// The box stops: the home is looked at once more. With no machine that runs, nothing changed.
    fn leave(&self) {
        self.leaving.set(true);
        self.asked.notify();
        if self.kernel.borrow().is_none() {
            self.left(None);
        }
    }

    /// Says that the box may stop: the home is saved, or `why` it is not.
    fn left(&self, why: Option<String>) {
        if !self.leaving.get() || self.saved.replace(true) {
            return;
        }
        match why {
            None => journal("home-saved", &[]),
            Some(why) => journal("home-not-saved", &[("why", why)]),
        }
    }

    fn file(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        if self.files.get().is_none() {
            let _ = self.files.set(open(&self.brought)?);
        }
        let disk = self.files.get().ok_or("no disk of files")?;
        disk.get(name).map_err(|e| format!("reading {name}: {e:?}"))
    }
}

/// The console between the program and the pages.
struct Console(Rc<Bench>);

impl Stdio for Console {
    fn write(&self, _err: bool, data: &[u8]) {
        self.0.show(data);
    }

    fn typed(&self) -> (Vec<u8>, bool) {
        (std::mem::take(&mut *self.0.typed.borrow_mut()), false)
    }
}

/// The node's extension points for one run of the program.
struct Machine {
    bench: Rc<Bench>,
    home: Rc<Home>,
    /// Where the owner's certificate authorities go, and what they are, in PEM.
    roots: Option<(String, String)>,
    /// Further lines of `/etc/hosts`.
    hosts: Option<String>,
    /// What each development environment beside this machine says of itself, by its name (decision 0117).
    devenvs: Vec<(String, String)>,
    /// The machine's time zone.
    zone: Option<Zone>,
    /// What it runs, started once the home is there.
    program: RefCell<Spawn>,
    ready: Rc<Cell<bool>>,
    /// Why it cannot be started, and what says so.
    refused: Rc<RefCell<Option<String>>>,
    over: Rc<Notify>,
}

/// Puts the home into the machine and starts its program.
async fn begin(
    bench: &Bench,
    home: &Home,
    program: &Spawn,
    kernel: &Rc<RefCell<Kernel>>,
) -> Result<(), String> {
    let said = Cell::new(0);
    let far = |bytes: u64, all: u64| {
        let part = bytes.saturating_mul(20) / all.max(1);
        if all >= SAID_FROM && said.replace(part) != part {
            let (bytes, all) = (bytes >> 20, all >> 20);
            bench.show(
                format!("\r[workbench] putting your home back: {bytes} of {all} MB").as_bytes(),
            );
        }
    };
    let failed =
        |why: String| format!("your home could not be put back ({why}), so nothing is started");
    home.restore(kernel, far).await.map_err(failed)?;
    let started = kernel.borrow_mut().spawn(program, &mut Starts);
    started.map_err(|e| format!("{}: {e}", String::from_utf8_lossy(&program.path)))?;
    // From here on what the guest's filesystem holds is the home.
    *bench.kernel.borrow_mut() = Some(kernel.clone());
    Ok(())
}

/// What a program's start asks of its host.
struct Starts;

impl Host for Starts {
    fn monotonic_ns(&mut self) -> u64 {
        device_now()
    }

    fn realtime_ns(&mut self) -> u64 {
        let t = system_clock::now();
        u64::try_from(t.seconds)
            .unwrap_or(0)
            .saturating_mul(1_000_000_000)
            .saturating_add(u64::from(t.nanoseconds))
    }

    fn random(&mut self, buf: &mut [u8]) {
        let bytes = wasip3::random::random::get_random_bytes(buf.len() as u64);
        for (to, from) in buf.iter_mut().zip(bytes) {
            *to = from;
        }
    }

    fn stdout(&mut self, _data: &[u8]) {}

    fn stderr(&mut self, _data: &[u8]) {}

    fn stdin(&mut self, _buf: &mut [u8]) -> usize {
        0
    }

    fn diag(&mut self, _line: &str) {}
}

impl Machine {
    fn write_zone(&self, vfs: &mut Vfs) -> Result<(), String> {
        let Some((name, file)) =
            (self.zone.as_ref()).and_then(|z| Some((&z.name, z.file.as_ref()?)))
        else {
            return Ok(());
        };
        written(vfs, &format!("{ZONES}{name}"), file)?;
        written(vfs, LOCALTIME, file)
    }

    /// What the development environments beside this machine say of themselves, a file for each: so who works
    /// here knows what there is before any of them has answered.
    fn write_devenvs(&self, vfs: &mut Vfs) -> Result<(), String> {
        for (name, text) in &self.devenvs {
            written(vfs, &format!("{DEVENVS}{name}"), text.as_bytes())?;
        }
        Ok(())
    }

    fn write_roots(&self, vfs: &mut Vfs) -> Result<(), String> {
        let Some((path, pem)) = &self.roots else {
            return Ok(());
        };
        written(vfs, path, pem.as_bytes())
    }

    /// The image's `/etc/hosts`, or the lines every system has, and the box's own after them.
    fn write_hosts(&self, vfs: &mut Vfs) -> Result<(), String> {
        let Some(hosts) = &self.hosts else {
            return Ok(());
        };
        let mut text = Vec::new();
        if let Ok(ino) = inode(vfs, HOSTS.as_bytes(), true) {
            text.resize(usize::try_from(vfs.stat(ino).size).unwrap_or(0), 0);
            let n = vfs.read(ino, 0, &mut text).map_err(errno)?;
            text.truncate(n);
        }
        let mut text = String::from_utf8_lossy(&text).into_owned();
        if text.is_empty() {
            text.push_str("127.0.0.1 localhost\n::1 localhost\n");
        }
        if !text.ends_with('\n') {
            text.push('\n');
        }
        for line in hosts.split(',') {
            text.push_str(line);
            text.push('\n');
        }
        written(vfs, HOSTS, text.as_bytes())
    }
}

/// The file at `path`, in the place of whatever is there.
fn written(vfs: &mut Vfs, path: &str, bytes: &[u8]) -> Result<(), String> {
    let now = Timespec::default();
    let (dir, name) = parent(vfs, path.as_bytes())?;
    if vfs.lookup(dir, &name).is_ok() {
        vfs.remove(dir, &name, false, now).map_err(errno)?;
    }
    let ino = vfs.create(dir, &name, 0o644, now).map_err(errno)?;
    vfs.write(ino, 0, bytes, now).map_err(errno)?;
    Ok(())
}

impl NodeExt for Machine {
    fn attach(&self, kernel: &Rc<RefCell<Kernel>>, opts: &Options) {
        let bytes = |all: &[String]| all.iter().map(|s| s.clone().into_bytes()).collect();
        *self.program.borrow_mut() = Spawn {
            path: opts.argv.first().cloned().unwrap_or_default().into_bytes(),
            argv: bytes(&opts.argv),
            envp: bytes(&opts.env),
        };
        let mut kernel = kernel.borrow_mut();
        let vfs = &mut kernel.vfs;
        if let Err(why) = self.write_roots(vfs) {
            journal("workbench-roots-failed", &[("why", why)]);
        }
        if let Err(why) = self.write_hosts(vfs) {
            journal("workbench-hosts-failed", &[("why", why)]);
        }
        if let Err(why) = self.write_devenvs(vfs) {
            journal("workbench-devenvs-failed", &[("why", why)]);
        }
        if let Err(why) = self.write_zone(vfs) {
            journal("workbench-zone-failed", &[("why", why)]);
        }
        if self.bench.hears.borrow().is_some() {
            match Ears::new(&mut kernel) {
                Ok(ears) => *self.bench.ears.borrow_mut() = Some(Rc::new(ears)),
                Err(why) => journal("workbench-microphone-failed", &[("why", why)]),
            }
        }
    }

    /// The machine is built without its program: the home is put back in slices first, which
    /// [`NodeExt::attach`] cannot.
    fn paused(&self) -> bool {
        true
    }

    fn park(&self, machine: Restorer) {
        let (bench, home) = (self.bench.clone(), self.home.clone());
        let (ready, refused, over) = (self.ready.clone(), self.refused.clone(), self.over.clone());
        let program = self.program.take();
        wit_bindgen::spawn_local(async move {
            match begin(&bench, &home, &program, &machine.kernel).await {
                Ok(()) => {
                    ready.set(true);
                    machine.shared.wake.notify();
                }
                Err(why) => {
                    *refused.borrow_mut() = Some(why);
                    over.notify();
                }
            }
        });
    }

    fn restored(&self) -> bool {
        self.ready.get()
    }

    fn after_run(&self, kernel: &mut Kernel) {
        let ears = self.bench.ears.borrow().clone();
        if let Some(change) = ears.and_then(|ears| ears.look(kernel, now_ms())) {
            self.bench.listens(change);
        }
    }

    fn socket_ext(&self) -> Option<Rc<dyn SocketExt>> {
        Some(Rc::new(Netstack))
    }

    fn start_devices(
        &self,
        _kernel: &Rc<RefCell<Kernel>>,
        shared: &Rc<Loop>,
    ) -> Result<bool, String> {
        *self.bench.wake.borrow_mut() = Some(shared.clone());
        Ok(false)
    }

    fn composed(&self) -> bool {
        true
    }

    fn stdio(&self) -> Option<Rc<dyn Stdio>> {
        Some(Rc::new(Console(self.bench.clone())))
    }
}

fn ip(a: IpAddress) -> IpAddr {
    match a {
        IpAddress::Ipv4((a, b, c, d)) => IpAddr::V4(Ipv4Addr::new(a, b, c, d)),
        IpAddress::Ipv6((a, b, c, d, e, f, g, h)) => {
            IpAddr::V6(Ipv6Addr::new(a, b, c, d, e, f, g, h))
        }
    }
}

/// What wasmnet's netstack adds to `wasi:sockets`, as wasmshim's node asks for it. The sockets are
/// not the netstack's but `bramble-tcp-out`'s, which sends at once and has no abort: a connection
/// aborted is closed.
struct Netstack;

impl SocketExt for Netstack {
    fn abort(&self, _socket: &TcpSocket) {}

    fn set_no_delay(&self, _socket: &TcpSocket, _on: bool) {}

    /// What netlink, `/proc/net` and the interface ioctls report: the netstack's ports.
    fn interfaces(&self) -> Option<Vec<NetInterface>> {
        Some(
            interfaces::list_interfaces()
                .into_iter()
                .filter(|i| !i.name.is_empty() && i.name.len() <= 15 && i.name != "lo")
                .map(|i| NetInterface {
                    mac: i
                        .hardware_address
                        .and_then(|h| h.try_into().ok())
                        .unwrap_or_default(),
                    mtu: i.mtu,
                    addrs: i
                        .addresses
                        .iter()
                        .map(|a| (ip(a.address), a.prefix_length))
                        .collect(),
                    name: i.name,
                })
                .collect(),
        )
    }

    /// The node's DNS stub asks the netstack's resolver, for IPv4 addresses: a box's way out has no
    /// other, and a program given an IPv6 one would try it first, in vain.
    fn resolve(&self, name: &str) -> Option<Pin<Box<dyn Future<Output = Lookup>>>> {
        let name = name.to_owned();
        Some(Box::pin(async move {
            match ip_name_lookup::resolve_addresses(name).await {
                Ok(addrs) => {
                    Lookup::Addresses(addrs.into_iter().map(ip).filter(IpAddr::is_ipv4).collect())
                }
                Err(ip_name_lookup::ErrorCode::NameUnresolvable) => Lookup::NoSuchName,
                Err(_) => Lookup::Failed,
            }
        }))
    }
}

/// What the box hands the guest, as the config has it.
struct Given {
    /// Certificates in base64, a comma between.
    roots: Option<String>,
    /// Further lines of `/etc/hosts`.
    hosts: Option<String>,
    /// What each development environment beside this machine says of itself, by its name (decision 0117).
    devenvs: Vec<(String, String)>,
    /// The machine's time zone.
    zone: Option<Zone>,
}

/// Runs the program again and again, its home kept while it runs and once more at its end.
/// `disk` holds what lasts; `page`: the device has one.
async fn run_it(bench: &Rc<Bench>, given: Given, disk: &str, page: bool) -> Result<(), String> {
    let text = bench
        .file(SETTINGS)?
        .ok_or("no file `settings` beside the image")?;
    let text = String::from_utf8(text).map_err(|_| "the settings are not text")?;
    let mut settings = Settings::read(&text).map_err(|e| e.to_string())?;
    if page {
        bench.hears.borrow_mut().clone_from(&settings.microphone);
    }
    let Given {
        roots,
        hosts,
        devenvs,
        zone,
    } = given;
    let roots = settings.roots.clone().zip(roots.as_deref().map(pem));
    if let Some(zone) = &zone
        && !settings.env.iter().any(|v| v.starts_with("TZ="))
    {
        settings.env.push(format!("TZ={}", zone.name));
    }
    let most = settings.keep_most.map(|m| u64::from(m) << 20);
    let home = Rc::new(Home::open(disk, settings.keep.clone(), most).await?);
    while !bench.leaving.get() {
        let started = now_ms();
        let (refused, refusal) = (
            Rc::<RefCell<Option<String>>>::default(),
            Rc::<Notify>::default(),
        );
        let unsaid = refusal.generation();
        let machine = Rc::new(Machine {
            bench: bench.clone(),
            home: home.clone(),
            roots: roots.clone(),
            hosts: hosts.clone(),
            devenvs: devenvs.clone(),
            zone: zone.clone(),
            program: RefCell::default(),
            ready: Rc::default(),
            refused: refused.clone(),
            over: refusal.clone(),
        });
        // The keeper looks at the home while the program runs, and says when it has stopped.
        let over = Rc::new(Cell::new(false));
        let stopped = Rc::new(Notify::default());
        let still = stopped.generation();
        wit_bindgen::spawn_local(keep(
            bench.clone(),
            home.clone(),
            over.clone(),
            stopped.clone(),
        ));
        journal("workbench-started", &[("image", settings.image.clone())]);
        let args = settings.arguments(bench.size.get());
        let ended = first(run_program(machine, &args), refusal.changed(unsaid)).await;
        over.set(true);
        bench.asked.notify();
        stopped.changed(still).await;
        bench.wake.borrow_mut().take();
        // The keeper is gone; what it did not see is looked at here.
        let kernel = bench.kernel.borrow().clone();
        if let Some(kernel) = kernel {
            save(bench, &home, &kernel).await;
            bench.kernel.borrow_mut().take();
        }
        if let Some(why) = refused.take() {
            return Err(why);
        }
        let ended = ended.unwrap_or_else(|| Err("it was not started".to_owned()));
        let how = match ended {
            Ok(status) => format!("the program ended with status {status}"),
            Err(why) => format!("the machine stopped: {why}"),
        };
        let mut fields = vec![("how", how.clone())];
        if !page {
            // Nobody sees its screen: what it wrote last says why it ended.
            let screen = bench.screen.borrow();
            let last = screen.from(screen.end().saturating_sub(LAST), LAST as usize);
            let last = last.or_else(|| screen.from(screen.start(), LAST as usize));
            let last = String::from_utf8_lossy(&last.unwrap_or_default()).into_owned();
            fields.push(("last", last.escape_default().to_string()));
        }
        journal("workbench-ended", &fields);
        bench.say(&format!("{how}; it starts again"));
        sleep(STARTS_APART.saturating_sub(now_ms().saturating_sub(started))).await;
    }
    // The box stops: nothing is started any more.
    std::future::pending().await
}

/// Looks at the home once more, nothing put off: the program ended, or the box stops, which hears
/// how much is still to be saved and when all of it is.
async fn save(bench: &Bench, home: &Home, kernel: &RefCell<Kernel>) {
    let said = Cell::new(None::<u64>);
    let left = |left: u64| {
        if bench.leaving.get()
            && said
                .get()
                .is_none_or(|was| was >= left.saturating_add(SAID_FROM))
        {
            said.set(Some(left));
            journal("home-saving", &[("left", left.to_string())]);
        }
    };
    home.look(kernel, true, left).await;
    bench.left(home.failed.borrow().clone());
}

/// Looks at the home again and again until the program is `over`, and once more when the box
/// stops; then says it `stopped`.
async fn keep(bench: Rc<Bench>, home: Rc<Home>, over: Rc<Cell<bool>>, stopped: Rc<Notify>) {
    let mut wait = rest(0, 0);
    let mut pause = Pause::default();
    while !over.get() {
        // One that has not begun yet is at work.
        if let Some(kernel) = bench.kernel.borrow().as_deref() {
            let kernel = kernel.borrow();
            match pause.looks(now_ms(), kernel.retired(), connected(&kernel)) {
                Some(true) => journal("at-rest", &[]),
                Some(false) => journal("at-work", &[]),
                None => {}
            }
        }
        let asked = bench.asked.generation();
        let last = bench.leaving.get() && !bench.saved.get();
        if wait > 0 && !last {
            let step = wait.min(1000);
            // The program's end and the box's stop do not wait for a large home's next look.
            let _ = within(step, bench.asked.changed(asked)).await;
            wait = wait.saturating_sub(step);
            continue;
        }
        // None before the home is whole in it.
        let kernel = bench.kernel.borrow().clone();
        let Some(kernel) = kernel else {
            wait = rest(0, 0);
            continue;
        };
        if last {
            save(&bench, &home, &kernel).await;
            continue;
        }
        let looked = home.look(&kernel, false, |_| ()).await;
        if home.failed.borrow().is_none() && home.most.is_none() {
            bench.tell(full(looked.kept, looked.paths));
        }
        wait = rest(looked.paths, looked.bytes);
    }
    stopped.notify();
}

/// Whether a program of the machine has a connection to somewhere outside it.
fn connected(kernel: &Kernel) -> bool {
    let files = |pid| kernel.process(pid).map(|process| (pid, process.fds));
    let files = kernel.pids().into_iter().filter_map(files);
    let mut files = files.flat_map(|(pid, fds)| fds.into_iter().map(move |fd| (pid, fd)));
    files.any(|(pid, fd)| {
        let Some(DescriptorKind::Inet(socket)) = kernel.descriptor(pid, fd).map(|file| file.kind)
        else {
            return false;
        };
        let there = socket.remote.is_some_and(|at| !at.ip().is_loopback());
        let open = matches!(socket.state, NetState::Connecting | NetState::Connected);
        there && open && socket.proto == Proto::Tcp
    })
}

/// Ends the hearing of a program for which no page opens its microphone, or whose page is gone.
async fn waits(bench: Rc<Bench>, count: u32) {
    loop {
        sleep(1000).await;
        let ears = bench.ears.borrow().clone();
        let Some(ears) = ears.filter(|ears| ears.is(count)) else {
            return;
        };
        if now_ms().saturating_sub(ears.last.get()) > NO_PAGE {
            bench.hear(count, None);
        }
    }
}

/// The lines typed to the device by its host: `leave`, when the box stops.
async fn heard(bench: Rc<Bench>) {
    let (mut rx, _done) = wasip3::cli::stdin::read_via_stream();
    let mut lines = Vec::new();
    while let Some(bytes) = read_some(&mut rx).await {
        lines.extend_from_slice(&bytes);
        while let Some(end) = lines.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = lines.drain(..=end).collect();
            if line.trim_ascii() == b"leave" {
                bench.leave();
            }
        }
        lines.truncate(LINE);
    }
}

// ---------------------------------------------------------------------------------------------
// The page.

async fn read_some(rx: &mut StreamReader<u8>) -> Option<Vec<u8>> {
    let (result, data) = rx.read(Vec::with_capacity(4096)).await;
    match result {
        StreamResult::Complete(_) if !data.is_empty() => Some(data),
        _ => None,
    }
}

type Asked = Result<Call, (u16, &'static str)>;

/// The request on a connection; none if it ends or is late.
async fn request(rx: &mut StreamReader<u8>) -> Option<Asked> {
    let mut buf = Vec::new();
    loop {
        match bramble_http_wire::request(&buf) {
            Ok(Some((request, head))) => {
                if let Some(body) = buf.get(head..head.saturating_add(request.length)) {
                    return Some(page::call(&request, body));
                }
            }
            Ok(None) => {}
            Err(refusal) => return Some(Err((refusal.status, refusal.why))),
        }
        buf.extend_from_slice(&read_some(rx).await?);
    }
}

/// One connection: its request, then the answer, then the close.
async fn serve(bench: Rc<Bench>, socket: TcpSocket) {
    let (mut rx, _done) = socket.receive();
    let (mut tx, tx_reader) = wasip3::wit_stream::new::<u8>();
    let sending = socket.send(tx_reader);
    let Some(asked) = within(REQUEST_WAIT, request(&mut rx)).await.flatten() else {
        return;
    };
    let (status, name, body) = match asked {
        // The node's answer as it comes, its refusals too: whether there is such an app, and whether
        // this workbench may have it, is the node's to say.
        Ok(Call::App(name)) => match hand_on(&bench, &name, &mut tx).await {
            Ok(()) => {
                drop(tx);
                let _ = sending.await;
                return;
            }
            Err(why) => {
                journal("workbench-app-failed", &[("why", why)]);
                said(502, "the box did not answer")
            }
        },
        Ok(Call::Screen) => {
            let mut head = page::endless();
            head.extend(bench.told());
            let _ = tx.write_all(head).await;
            let mut at = bench.screen.borrow().start();
            loop {
                let generation = bench.wrote.generation();
                // Too far behind: the page opens the screen anew.
                let Some(mut piece) = bench.screen.borrow().from(at, SCREEN) else {
                    return;
                };
                at += piece.len() as u64;
                if piece.is_empty() {
                    let wrote = bench.wrote.changed(generation);
                    if within(SILENT, wrote).await.is_some() {
                        continue;
                    }
                    piece.push(0);
                }
                if !tx.write_all(piece).await.is_empty() {
                    return;
                }
            }
        }
        Ok(Call::Page) => (200, "index.html".to_owned(), page::PAGE.as_bytes().to_vec()),
        Ok(Call::Script) => (
            200,
            "workbench.js".to_owned(),
            page::SCRIPT.as_bytes().to_vec(),
        ),
        Ok(Call::Keys(bytes)) => {
            bench.type_in(&bytes);
            (204, String::new(), Vec::new())
        }
        Ok(Call::Size(columns, rows)) => {
            if bench.size.replace((columns, rows)) != (columns, rows) {
                bench.type_in(&resized((columns, rows)));
            }
            (204, String::new(), Vec::new())
        }
        Ok(Call::Hears) => match &*bench.hears.borrow() {
            Some(words) => (200, "words.txt".to_owned(), words.clone().into_bytes()),
            None => said(404, "nothing here hears"),
        },
        Ok(Call::Sound(count, sound)) => {
            if bench.hear(count, sound.as_deref()) {
                (204, String::new(), Vec::new())
            } else {
                said(410, "it listens no more")
            }
        }
        Ok(Call::File(name)) => match bench.file(&name) {
            Ok(Some(bytes)) => (200, name, bytes),
            Ok(None) => said(404, "no such file"),
            Err(why) => {
                journal("workbench-file-failed", &[("why", why)]);
                said(500, "the file could not be read")
            }
        },
        Err((status, why)) => said(status, why),
    };
    let mut answer = bramble_http_wire::answer_head(status, &page::fields(&name), body.len());
    answer.extend_from_slice(&body);
    let _ = tx.write_all(answer).await;
    drop(tx);
    let _ = sending.await;
    drop(socket);
}

/// Asks the node for the file of the app `name` and writes its answer to `tx`; an error if not a byte
/// of one came.
async fn hand_on(bench: &Bench, name: &str, tx: &mut StreamWriter<u8>) -> Result<(), String> {
    let at = bench.store.ok_or("no address in the config's `store`")?;
    let socket = TcpSocket::create(IpAddressFamily::Ipv4).map_err(|e| format!("create: {e:?}"))?;
    within(REQUEST_WAIT, socket.connect(address(at)))
        .await
        .ok_or("the node did not take the connection")?
        .map_err(|e| format!("connect {at}: {e:?}"))?;
    let (mut ask, asked) = wasip3::wit_stream::new::<u8>();
    let sent = socket.send(asked);
    let _ = ask.write_all(page::image_of(name)).await;
    let (mut rx, _done) = socket.receive();
    let mut any = false;
    while let Some(piece) = within(ANSWER_WAIT, read_some(&mut rx)).await.flatten() {
        any = true;
        if !tx.write_all(piece).await.is_empty() {
            break;
        }
    }
    drop(ask);
    let _ = sent.await;
    if any {
        Ok(())
    } else {
        Err("the node said nothing".to_owned())
    }
}

/// `at`, as the sockets take it.
fn address(at: SocketAddrV4) -> IpSocketAddress {
    let [a, b, c, d] = at.ip().octets();
    IpSocketAddress::Ipv4(Ipv4SocketAddress {
        port: at.port(),
        address: (a, b, c, d),
    })
}

/// An answer of a few words.
fn said(status: u16, why: &str) -> (u16, String, Vec<u8>) {
    (status, "why.txt".to_owned(), format!("{why}\n").into())
}

async fn listen(bench: Rc<Bench>, at: SocketAddrV4) -> Result<(), String> {
    let listener =
        TcpSocket::create(IpAddressFamily::Ipv4).map_err(|e| format!("create: {e:?}"))?;
    listener
        .bind(address(at))
        .map_err(|e| format!("bind {at}: {e:?}"))?;
    let mut incoming = listener.listen().map_err(|e| format!("listen: {e:?}"))?;
    journal("workbench-listening", &[("address", at.to_string())]);
    while let Some(socket) = incoming.next().await {
        wit_bindgen::spawn_local(serve(bench.clone(), socket));
    }
    Ok(())
}

/// What the config holds of the development environments beside this machine.
fn devenvs() -> Vec<(String, String)> {
    let all = wasi::config::store::get_all()
        .unwrap_or_default()
        .into_iter();
    all.filter_map(|(key, text)| {
        let name = key.strip_prefix(CONFIG)?.strip_prefix("devenv.")?;
        Some((name.to_owned(), text))
    })
    .collect()
}

struct App;

impl exports::wasi::cli::run::Guest for App {
    async fn run() -> Result<(), ()> {
        let config = |key: &str| wasi::config::store::get(key).ok().flatten();
        let get = |key: &str| config(&format!("{CONFIG}{key}"));
        let stopped = |why: String| journal("workbench-stopped", &[("why", why)]);
        // A device beside a workbench has no page.
        let at = get("listen")
            .map(|text| text.parse::<SocketAddrV4>())
            .transpose()
            .map_err(|_| stopped(format!("no address in {CONFIG}listen")))?;
        let or = |name: Option<String>, usual: &str| name.unwrap_or_else(|| usual.to_owned());
        let disk = or(get("disk"), DISK);
        let bench = Rc::new(Bench {
            store: get("store").and_then(|text| text.parse().ok()),
            screen: RefCell::default(),
            wrote: Notify::default(),
            typed: RefCell::default(),
            size: Cell::new((100, 30)),
            brought: or(config("app.bramble.files"), FILES),
            files: OnceCell::new(),
            leaving: Cell::new(false),
            saved: Cell::new(false),
            asked: Notify::default(),
            notice: RefCell::default(),
            hears: RefCell::default(),
            ears: RefCell::default(),
            kernel: RefCell::default(),
            wake: RefCell::default(),
        });
        let given = Given {
            roots: get("roots"),
            hosts: get("hosts"),
            devenvs: devenvs(),
            zone: get("zone").and_then(|z| Zone::read(&z)),
        };
        // The sockets' own work, for as long as the device runs.
        wit_bindgen::spawn_local(out::bramble::tcp_out::tasks::run());
        wit_bindgen::spawn_local(heard(bench.clone()));
        let its = bench.clone();
        wit_bindgen::spawn_local(async move {
            if let Err(why) = run_it(&its, given, &disk, at.is_some()).await {
                journal("workbench-stopped", &[("why", why.clone())]);
                its.say(&format!(
                    "{why}. What your home holds is still on the box's disk"
                ));
            }
        });
        match at {
            Some(at) => listen(bench, at).await.map_err(stopped),
            None => std::future::pending().await,
        }
    }
}

export!(App);
