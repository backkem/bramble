//! The glue: exports `linux:host/blob` and `linux:host/blob-words` over the disk the config names, or [`DISK`].
//! Compiled for wasm only.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;

use crate::{DISK, FIRST, Image, Trouble, words};

mod bindings {
    wit_bindgen::generate!({
        inline: "package bramble:rootfs;
            world rootfs {
                import wasi:config/store@0.2.0-rc.1;
                import wasi:keyvalue/store@0.2.0-draft2;
                import wasmnet:keyvalue-ext/ordered@0.1.0;
                export linux:host/blob@0.1.1;
                export linux:host/blob-words@0.1.1;
            }",
        path: ["../../wit/deps/config", "../../wit/deps/keyvalue", "../../wit/deps/keyvalue-ext", "wit/linux-host"],
        generate_all,
    });
}

use bindings::exports::linux::host::{blob, blob_words};
use bindings::wasi::{config, keyvalue::store};
use bindings::wasmnet::keyvalue_ext::ordered;

thread_local! {
    /// The disk, opened once per instance.
    static FILES: OnceCell<store::Bucket> = const { OnceCell::new() };
    /// The images asked for, by their files' names.
    static IMAGES: RefCell<BTreeMap<String, Image>> = const { RefCell::new(BTreeMap::new()) };
}

impl From<Trouble> for blob::Error {
    fn from(e: Trouble) -> Self {
        match e {
            Trouble::PastTheEnd => blob::Error::OutOfRange,
            Trouble::Damaged(why) => blob::Error::Io(why),
        }
    }
}

/// `f` of the disk.
fn with<T>(f: impl FnOnce(&store::Bucket) -> Result<T, blob::Error>) -> Result<T, blob::Error> {
    FILES.with(|files| {
        if files.get().is_none() {
            let named = config::store::get("app.bramble.files").ok().flatten();
            let disk = named.as_deref().unwrap_or(DISK);
            let opened = store::open(disk)
                .map_err(|e| blob::Error::Io(format!("the disk {disk}: {e:?}")))?;
            let _ = files.set(opened);
        }
        f(files.get().ok_or(blob::Error::NotFound)?)
    })
}

/// A disk's failure, as the interface says it.
fn failed(e: ordered::Error) -> blob::Error {
    blob::Error::Io(format!("{e:?}"))
}

/// Exactly `len` bytes of the file `name` as it lies on the disk, from `offset`.
fn range(name: &str, offset: u64, len: u32) -> Result<Vec<u8>, blob::Error> {
    let bytes = with(|b| ordered::get_range(b, name, offset, len).map_err(failed))?
        .ok_or(blob::Error::NotFound)?;
    if bytes.len() == len as usize {
        Ok(bytes)
    } else {
        Err(blob::Error::OutOfRange)
    }
}

/// The length of the file `name` as it lies on the disk.
fn length(name: &str) -> Result<u64, blob::Error> {
    // The first name that starts with this one is this one, if it is there.
    with(|b| ordered::scan(b, name, None, 1, false).map_err(failed))?
        .into_iter()
        .find(|e| e.key == name)
        .map(|e| e.size)
        .ok_or(blob::Error::NotFound)
}

/// `f` of the image that the file `name` is, plain or packed.
fn image<T>(
    name: &str,
    f: impl FnOnce(&mut Image) -> Result<T, blob::Error>,
) -> Result<T, blob::Error> {
    IMAGES.with(|images| {
        let mut images = images.borrow_mut();
        if !images.contains_key(name) {
            let length = length(name)?;
            let first = u32::try_from(length).unwrap_or(u32::MAX).min(FIRST as u32);
            let head = range(name, 0, first)?;
            let opened = Image::open(length, &head, |at, len| range(name, at, len))?;
            images.insert(name.to_owned(), opened);
        }
        f(images.get_mut(name).ok_or(blob::Error::NotFound)?)
    })
}

struct Rootfs;

impl Rootfs {
    fn bytes(name: &str, offset: u64, len: u32) -> Result<Vec<u8>, blob::Error> {
        image(name, |i| {
            i.read(offset, len, |at, len| range(name, at, len))
        })
    }
}

impl blob::Guest for Rootfs {
    fn size(name: String) -> Result<u64, blob::Error> {
        image(&name, |i| Ok(i.length()))
    }

    fn read(name: String, offset: u64, len: u32) -> Result<Vec<u8>, blob::Error> {
        Self::bytes(&name, offset, len)
    }
}

impl blob_words::Guest for Rootfs {
    fn read_words(name: String, offset: u64, len: u32) -> Result<Vec<u64>, blob::Error> {
        Ok(words(&Self::bytes(&name, offset, len)?))
    }
}

bindings::export!(Rootfs with_types_in bindings);
