//! The glue: exports `bramble:node/state` and `bramble:node/objects` over the disks `state` and
//! `objects` (world `bramble:node/disk-adapter`). Compiled for wasm only.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::cell::RefCell;

use crate::{
    OBJECTS, STATE, TooLarge, check_get, check_hash, check_held, check_object, check_scan,
    check_write, decode_key, encode_key, scan_after,
};

mod bindings {
    wit_bindgen::generate!({
        world: "bramble:node/disk-adapter@0.1.0",
        path: "../../wit",
        generate_all,
    });
}

use bindings::exports::bramble::node::{objects, state};
use bindings::wasi::keyvalue::store;
use bindings::wasmnet::keyvalue_ext::ordered;

thread_local! {
    /// The disks opened so far, by name: each is opened once per instance.
    static BUCKETS: RefCell<Vec<(&'static str, store::Bucket)>> = const { RefCell::new(Vec::new()) };
}

/// Why a disk call failed, before it is put in the caller's own error type.
enum Failure {
    TooLarge,
    Full,
    Failed(String),
}

impl From<TooLarge> for Failure {
    fn from(_: TooLarge) -> Self {
        Failure::TooLarge
    }
}

impl From<ordered::Error> for Failure {
    fn from(e: ordered::Error) -> Self {
        match e {
            ordered::Error::TooLarge(_) => Failure::TooLarge,
            ordered::Error::Full(_) => Failure::Full,
            ordered::Error::Failed(t) => Failure::Failed(t),
            ordered::Error::NoSuchStore => Failure::Failed("the disk is gone".to_owned()),
        }
    }
}

impl From<store::Error> for Failure {
    fn from(e: store::Error) -> Self {
        Failure::Failed(match e {
            store::Error::NoSuchStore => "the disk is gone".to_owned(),
            store::Error::AccessDenied => "access to the disk denied".to_owned(),
            store::Error::Other(t) => t,
        })
    }
}

impl From<Failure> for state::Error {
    fn from(f: Failure) -> Self {
        match f {
            Failure::TooLarge => state::Error::TooLarge,
            Failure::Full => state::Error::Full,
            Failure::Failed(t) => state::Error::Failed(t),
        }
    }
}

impl From<Failure> for objects::Error {
    fn from(f: Failure) -> Self {
        match f {
            Failure::TooLarge => objects::Error::TooLarge,
            Failure::Full => objects::Error::Full,
            Failure::Failed(t) => objects::Error::Failed(t),
        }
    }
}

/// Runs `f` on the disk `name`, opening it on first use.
fn with_disk<T>(
    name: &'static str,
    f: impl FnOnce(&store::Bucket) -> Result<T, Failure>,
) -> Result<T, Failure> {
    BUCKETS.with_borrow_mut(|buckets| {
        if !buckets.iter().any(|(n, _)| *n == name) {
            let bucket = store::open(name).map_err(|e| match Failure::from(e) {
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

/// A disk's key as the caller's bytes.
fn key(k: &str) -> Result<Vec<u8>, Failure> {
    decode_key(k).ok_or_else(|| Failure::Failed(format!("a key this adapter did not write: {k:?}")))
}

struct Disk;

impl state::Guest for Disk {
    fn get(key: Vec<u8>) -> Result<Option<Vec<u8>>, state::Error> {
        check_get(&key).map_err(Failure::from)?;
        Ok(with_disk(STATE, |b| Ok(b.get(&encode_key(&key))?))?)
    }

    fn write(changes: Vec<state::Change>) -> Result<(), state::Error> {
        check_write(changes.iter().map(|c| match c {
            state::Change::Set(e) => (e.key.as_slice(), e.value.len()),
            state::Change::Delete(k) => (k.as_slice(), 0),
        }))
        .map_err(Failure::from)?;
        let changes: Vec<ordered::Change> = changes
            .into_iter()
            .map(|c| match c {
                state::Change::Set(e) => ordered::Change::Set((encode_key(&e.key), e.value)),
                state::Change::Delete(k) => ordered::Change::Delete(encode_key(&k)),
            })
            .collect();
        Ok(with_disk(STATE, |b| Ok(ordered::write(b, &changes)?))?)
    }

    fn scan(
        prefix: Vec<u8>,
        after: Option<Vec<u8>>,
        limit: u32,
    ) -> Result<Vec<state::Entry>, state::Error> {
        check_scan(&prefix, limit).map_err(Failure::from)?;
        let prefix = encode_key(&prefix);
        let after = after.map(|a| encode_key(scan_after(&a)));
        Ok(with_disk(STATE, |b| {
            ordered::scan(b, &prefix, after.as_deref(), limit, true)?
                .into_iter()
                .map(|e| {
                    Ok(state::Entry {
                        key: key(&e.key)?,
                        value: e.value.unwrap_or_default(),
                    })
                })
                .collect()
        })?)
    }
}

impl objects::Guest for Disk {
    fn keep(hash: Vec<u8>, bytes: Vec<u8>) -> Result<(), objects::Error> {
        check_object(&hash, bytes.len()).map_err(Failure::from)?;
        let set = [ordered::Change::Set((encode_key(&hash), bytes))];
        Ok(with_disk(OBJECTS, |b| Ok(ordered::write(b, &set)?))?)
    }

    fn read(hash: Vec<u8>, offset: u32, len: u32) -> Result<Option<Vec<u8>>, objects::Error> {
        check_object(&hash, usize::try_from(len).unwrap_or(usize::MAX)).map_err(Failure::from)?;
        Ok(with_disk(OBJECTS, |b| {
            Ok(ordered::get_range(
                b,
                &encode_key(&hash),
                u64::from(offset),
                len,
            )?)
        })?)
    }

    fn remove(hash: Vec<u8>) -> Result<(), objects::Error> {
        check_hash(&hash).map_err(Failure::from)?;
        let delete = [ordered::Change::Delete(encode_key(&hash))];
        Ok(with_disk(OBJECTS, |b| Ok(ordered::write(b, &delete)?))?)
    }

    fn held(after: Option<Vec<u8>>, limit: u32) -> Result<Vec<objects::Object>, objects::Error> {
        check_held(after.as_deref(), limit).map_err(Failure::from)?;
        let after = after.map(|a| encode_key(&a));
        Ok(with_disk(OBJECTS, |b| {
            ordered::scan(b, "", after.as_deref(), limit, false)?
                .into_iter()
                .map(|e| {
                    Ok(objects::Object {
                        hash: key(&e.key)?,
                        size: u32::try_from(e.size).unwrap_or(u32::MAX),
                    })
                })
                .collect()
        })?)
    }
}

bindings::export!(Disk with_types_in bindings);
