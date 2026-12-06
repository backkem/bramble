//! The glue: exports `bramble:node/state` and `bramble:node/objects` over the disks `state` and
//! `objects` (world `bramble:node/disk-adapter`). Compiled for wasm only.
//!
//! A disk is used as files and nothing more: `get`, `set` and `delete` of one name
//! (`wasi:keyvalue/store`), the names in order (`ordered.scan` without values) and a range of
//! one file (`ordered.get-range`). Never a write of several changes: what must change together
//! is one new file (`store`).

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::io::Write as _;

use crate::format::Change;
use crate::store::{Failure, Files, Policy, Store};
use crate::{
    HASH_LEN, MAX_CALL_BYTES, OBJECTS, STATE, TooLarge, check_get, check_hash, check_held,
    check_object, check_scan, check_write, object_hash, object_name,
};

mod bindings {
    wit_bindgen::generate!({
        world: "bramble:node/disk-adapter@0.1.0",
        path: "../../wit",
        generate_all,
    });
}

use bindings::exports::bramble::node::{objects, state};
use bindings::wasi::keyvalue::store as kv;
use bindings::wasmnet::keyvalue_ext::ordered;

/// The most names one listing of a disk asks for.
const PAGE: u32 = 4096;

thread_local! {
    /// The disks opened so far, by name: each is opened once per instance.
    static BUCKETS: RefCell<Vec<(&'static str, kv::Bucket)>> = const { RefCell::new(Vec::new()) };
    /// The state, once opened: or why it refuses.
    static OPENED: RefCell<Option<Result<Store, String>>> = const { RefCell::new(None) };
}

impl From<kv::Error> for Failure {
    fn from(e: kv::Error) -> Self {
        Failure::Failed(match e {
            kv::Error::NoSuchStore => "the disk is gone".to_owned(),
            kv::Error::AccessDenied => "access to the disk denied".to_owned(),
            kv::Error::Other(t) => t,
        })
    }
}

impl From<ordered::Error> for Failure {
    fn from(e: ordered::Error) -> Self {
        match e {
            ordered::Error::Full(_) => Failure::Full,
            ordered::Error::TooLarge(t) | ordered::Error::Failed(t) => Failure::Failed(t),
            ordered::Error::NoSuchStore => Failure::Failed("the disk is gone".to_owned()),
        }
    }
}

/// A disk, as files.
struct Disk<'a>(&'a kv::Bucket);

impl Files for Disk<'_> {
    fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, Failure> {
        Ok(self.0.get(name)?)
    }

    fn write(&mut self, name: &str, bytes: &[u8]) -> Result<(), Failure> {
        // `set` is one change, whole: wasmnet's disk answers `full` through the ordered
        // interface's error only, so a full disk is asked again there.
        let set = [ordered::Change::Set((name.to_owned(), bytes.to_vec()))];
        Ok(ordered::write(self.0, &set)?)
    }

    fn remove(&mut self, name: &str) -> Result<(), Failure> {
        Ok(self.0.delete(name)?)
    }

    fn names(&mut self) -> Result<Vec<String>, Failure> {
        let mut names: Vec<String> = Vec::new();
        loop {
            let page = ordered::scan(self.0, "", names.last().map(String::as_str), PAGE, false)?;
            if page.is_empty() {
                return Ok(names);
            }
            names.extend(page.into_iter().map(|e| e.key));
        }
    }
}

/// Runs `f` on the disk `name`, opening it on first use.
fn with_disk<T>(
    name: &'static str,
    f: impl FnOnce(&kv::Bucket) -> Result<T, Failure>,
) -> Result<T, Failure> {
    BUCKETS.with_borrow_mut(|buckets| {
        if !buckets.iter().any(|(n, _)| *n == name) {
            let bucket = kv::open(name).map_err(|e| match Failure::from(e) {
                Failure::Failed(t) => Failure::Failed(format!("opening the disk {name}: {t}")),
                other => other,
            })?;
            buckets.push((name, bucket));
        }
        match buckets.iter().find(|(n, _)| *n == name) {
            Some((_, bucket)) => f(bucket),
            None => Err(Failure::Failed(format!("the disk {name} is not open"))),
        }
    })
}

/// Runs `f` on the opened state, opening it on first use: the rule of [`Store::open`], and a
/// line on stdout when it found anything to say.
fn with_state<T>(
    f: impl FnOnce(&mut Store, &mut Disk<'_>) -> Result<T, Failure>,
) -> Result<T, Failure> {
    with_disk(STATE, |bucket| {
        let mut disk = Disk(bucket);
        OPENED.with_borrow_mut(|opened| {
            if opened.is_none() {
                let result = Store::open(&mut disk, Policy::default());
                let mut out = std::io::stdout();
                *opened = Some(match result {
                    Ok((store, report)) => {
                        if report.troubled() {
                            let _ = writeln!(out, "{}", report.line(STATE));
                        }
                        Ok(store)
                    }
                    Err(Failure::Failed(why)) => {
                        let _ = writeln!(out, "disk-refused disk={STATE} reason={}", words(&why));
                        Err(why)
                    }
                    Err(Failure::Full) => return Err(Failure::Full),
                });
                let _ = out.flush();
            }
            match opened {
                Some(Ok(store)) => f(store, &mut disk),
                Some(Err(why)) => Err(Failure::Failed(why.clone())),
                None => Err(Failure::Failed("the state is not open".to_owned())),
            }
        })
    })
}

/// A reason as one word of an event line: spaces as `%20`.
fn words(text: &str) -> String {
    text.replace('%', "%25").replace(' ', "%20")
}

fn state_error(f: Failure) -> state::Error {
    match f {
        Failure::Full => state::Error::Full,
        Failure::Failed(t) => state::Error::Failed(t),
    }
}

fn object_error(f: Failure) -> objects::Error {
    match f {
        Failure::Full => objects::Error::Full,
        Failure::Failed(t) => objects::Error::Failed(t),
    }
}

fn hash_of(bytes: &[u8]) -> Result<[u8; HASH_LEN], TooLarge> {
    bytes.try_into().map_err(|_| TooLarge)
}

struct Adapter;

impl state::Guest for Adapter {
    fn get(key: Vec<u8>) -> Result<Option<Vec<u8>>, state::Error> {
        check_get(&key).map_err(|_| state::Error::TooLarge)?;
        with_state(|s, _| Ok(s.get(&key).map(<[u8]>::to_vec))).map_err(state_error)
    }

    fn write(changes: Vec<state::Change>) -> Result<(), state::Error> {
        check_write(changes.iter().map(|c| match c {
            state::Change::Set(e) => (e.key.as_slice(), e.value.len()),
            state::Change::Delete(k) => (k.as_slice(), 0),
        }))
        .map_err(|_| state::Error::TooLarge)?;
        let changes: Vec<Change> = changes
            .into_iter()
            .map(|c| match c {
                state::Change::Set(e) => Change::Set(e.key, e.value),
                state::Change::Delete(k) => Change::Delete(k),
            })
            .collect();
        with_state(|s, disk| s.write(disk, changes)).map_err(state_error)
    }

    fn scan(
        prefix: Vec<u8>,
        after: Option<Vec<u8>>,
        limit: u32,
    ) -> Result<Vec<state::Entry>, state::Error> {
        check_scan(&prefix, limit).map_err(|_| state::Error::TooLarge)?;
        let limit = usize::try_from(limit).unwrap_or(usize::MAX);
        with_state(|s, _| {
            Ok(s.scan(&prefix, after.as_deref(), limit, MAX_CALL_BYTES)
                .into_iter()
                .map(|(key, value)| state::Entry { key, value })
                .collect())
        })
        .map_err(state_error)
    }
}

impl objects::Guest for Adapter {
    fn keep(hash: Vec<u8>, bytes: Vec<u8>) -> Result<(), objects::Error> {
        check_object(&hash, bytes.len()).map_err(|_| objects::Error::TooLarge)?;
        let name = object_name(&hash_of(&hash).map_err(|_| objects::Error::TooLarge)?);
        with_disk(OBJECTS, |b| Disk(b).write(&name, &bytes)).map_err(object_error)
    }

    fn read(hash: Vec<u8>, offset: u32, len: u32) -> Result<Option<Vec<u8>>, objects::Error> {
        check_object(&hash, usize::try_from(len).unwrap_or(usize::MAX))
            .map_err(|_| objects::Error::TooLarge)?;
        let name = object_name(&hash_of(&hash).map_err(|_| objects::Error::TooLarge)?);
        with_disk(OBJECTS, |b| {
            Ok(ordered::get_range(b, &name, u64::from(offset), len)?)
        })
        .map_err(object_error)
    }

    fn remove(hash: Vec<u8>) -> Result<(), objects::Error> {
        check_hash(&hash).map_err(|_| objects::Error::TooLarge)?;
        let name = object_name(&hash_of(&hash).map_err(|_| objects::Error::TooLarge)?);
        with_disk(OBJECTS, |b| Disk(b).remove(&name)).map_err(object_error)
    }

    fn held(after: Option<Vec<u8>>, limit: u32) -> Result<Vec<objects::Object>, objects::Error> {
        check_held(after.as_deref(), limit).map_err(|_| objects::Error::TooLarge)?;
        let mut from = match after {
            Some(a) => Some(object_name(
                &hash_of(&a).map_err(|_| objects::Error::TooLarge)?,
            )),
            None => None,
        };
        with_disk(OBJECTS, |b| {
            // Names that are no object's (none, unless a person put one there) are passed over,
            // page after page, so that an empty answer still means there are no more.
            loop {
                let page = ordered::scan(b, "", from.as_deref(), limit, false)?;
                let Some(last) = page.last() else {
                    return Ok(Vec::new());
                };
                from = Some(last.key.clone());
                let found: Vec<objects::Object> = page
                    .into_iter()
                    .filter_map(|e| {
                        Some(objects::Object {
                            hash: object_hash(&e.key)?.to_vec(),
                            size: u32::try_from(e.size).unwrap_or(u32::MAX),
                        })
                    })
                    .collect();
                if !found.is_empty() {
                    return Ok(found);
                }
            }
        })
        .map_err(object_error)
    }
}

bindings::export!(Adapter with_types_in bindings);
