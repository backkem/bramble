//! The script's bucket, as the engine sees it within one visitor request.
//!
//! Reads are served from what was provided for the request; a read of anything not provided
//! is a miss: it is noted, the call fails with code `miss`, and the prelude's `store` throws, so
//! the run ends. What was missed is then provided and the handler runs again. Writes are kept,
//! and later reads in the same run see them; they are made after the last run, and the answer goes out
//! only once they are made.
//!
//! The calls (codelib's `host.callRaw`, text in and JSON out):
//!
//! | method | argument | result |
//! |---|---|---|
//! | `store.get` | a key | its text, or `null` |
//! | `store.getMany` | keys, one per line | an array of texts and `null`s |
//! | `store.list` | a prefix | the keys under it, sorted |
//! | `store.put` | key, line feed, content type, line feed, the text | `""` |
//! | `store.remove` | a key | `""` |

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use crate::bindings::exports::bramble::javascript::exchange;
use crate::bindings::exports::codelib::runtime::host;

/// The longest key.
const MAX_KEY: usize = 512;
/// The largest value written.
const MAX_VALUE: usize = 1 << 20;
/// The most writes of one run.
const MAX_WRITES: usize = 64;

#[derive(Default)]
struct Data {
    objects: BTreeMap<String, Option<Vec<u8>>>,
    listings: BTreeMap<String, Vec<String>>,
    need_keys: BTreeSet<String>,
    need_prefixes: BTreeSet<String>,
    writes: BTreeMap<String, (Vec<u8>, String)>,
    removed: BTreeSet<String>,
}

thread_local! {
    static DATA: RefCell<Data> = RefCell::new(Data::default());
}

/// A new visitor request.
pub(crate) fn reset() {
    DATA.with_borrow_mut(|d| *d = Data::default());
}

/// A new run of the handler: the last run's misses and writes are gone.
pub(crate) fn new_run() {
    DATA.with_borrow_mut(|d| {
        d.need_keys.clear();
        d.need_prefixes.clear();
        d.writes.clear();
        d.removed.clear();
    });
}

pub(crate) fn take_needs() -> exchange::Needs {
    DATA.with_borrow_mut(|d| exchange::Needs {
        keys: std::mem::take(&mut d.need_keys).into_iter().collect(),
        prefixes: std::mem::take(&mut d.need_prefixes).into_iter().collect(),
    })
}

pub(crate) fn provide_object(key: String, value: Option<Vec<u8>>) {
    DATA.with_borrow_mut(|d| {
        d.objects.insert(key, value);
    });
}

pub(crate) fn provide_listing(prefix: String, keys: Vec<String>) {
    DATA.with_borrow_mut(|d| {
        d.listings.insert(prefix, keys);
    });
}

pub(crate) fn take_writes() -> Vec<exchange::Write> {
    DATA.with_borrow_mut(|d| {
        std::mem::take(&mut d.writes)
            .into_iter()
            .map(|(key, (value, content_type))| exchange::Write {
                key,
                value,
                content_type,
            })
            .collect()
    })
}

/// The keys the last run removed.
pub(crate) fn take_removals() -> Vec<String> {
    DATA.with_borrow_mut(|d| std::mem::take(&mut d.removed).into_iter().collect())
}

/// A key the script may use: not empty, at most [`MAX_KEY`] bytes, no line feed, no leading
/// `/`, no `.` or `..` segment.
fn key_ok(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY
        && !key.starts_with('/')
        && !key.bytes().any(|b| b < 0x20)
        && !key.split('/').any(|s| s == "." || s == "..")
}

fn failure(code: &str, message: String) -> host::Failure {
    host::Failure {
        code: code.to_owned(),
        message,
        hint: None,
        detail: None,
    }
}

fn miss() -> host::Failure {
    failure("miss", "store: read before the next run".to_owned())
}

pub(crate) fn json_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn json_value(out: &mut String, value: Option<&[u8]>) {
    match value {
        Some(v) => json_string(out, &String::from_utf8_lossy(v)),
        None => out.push_str("null"),
    }
}

impl Data {
    /// The changes of this run.
    fn changes(&self) -> usize {
        self.writes.len() + self.removed.len()
    }

    /// A key's value as this run sees it: `None` if it was not provided (a miss).
    fn read(&self, key: &str) -> Option<Option<&[u8]>> {
        if let Some((v, _)) = self.writes.get(key) {
            return Some(Some(v));
        }
        if self.removed.contains(key) {
            return Some(None);
        }
        self.objects.get(key).map(|v| v.as_deref())
    }
}

/// A `store.*` call of the script's.
pub(crate) fn call(method: &str, args: &str) -> Result<String, host::Failure> {
    DATA.with_borrow_mut(|d| match method {
        "store.get" => {
            if !key_ok(args) {
                return Err(failure(
                    "bad-args",
                    format!("store.get: not a key: {args:?}"),
                ));
            }
            match d.read(args) {
                Some(v) => {
                    let mut out = String::new();
                    json_value(&mut out, v);
                    Ok(out)
                }
                None => {
                    d.need_keys.insert(args.to_owned());
                    Err(miss())
                }
            }
        }
        "store.getMany" => {
            let keys: Vec<&str> = args.split('\n').filter(|k| !k.is_empty()).collect();
            if let Some(bad) = keys.iter().find(|k| !key_ok(k)) {
                return Err(failure(
                    "bad-args",
                    format!("store.getMany: not a key: {bad:?}"),
                ));
            }
            let missing: Vec<String> = keys
                .iter()
                .filter(|k| d.read(k).is_none())
                .map(|k| (*k).to_owned())
                .collect();
            if !missing.is_empty() {
                d.need_keys.extend(missing);
                return Err(miss());
            }
            let mut out = String::from("[");
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json_value(&mut out, d.read(k).flatten());
            }
            out.push(']');
            Ok(out)
        }
        "store.list" => {
            let Some(listed) = d.listings.get(args) else {
                d.need_prefixes.insert(args.to_owned());
                return Err(miss());
            };
            let left = listed.iter().filter(|k| !d.removed.contains(*k));
            let mut keys: BTreeSet<&str> = left.map(String::as_str).collect();
            keys.extend(
                d.writes
                    .keys()
                    .filter(|k| k.starts_with(args))
                    .map(String::as_str),
            );
            let mut out = String::from("[");
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json_string(&mut out, k);
            }
            out.push(']');
            Ok(out)
        }
        "store.put" => {
            let mut parts = args.splitn(3, '\n');
            let (Some(key), Some(content_type), Some(value)) =
                (parts.next(), parts.next(), parts.next())
            else {
                return Err(failure(
                    "bad-args",
                    "store.put: key, type, value".to_owned(),
                ));
            };
            if !key_ok(key) || value.len() > MAX_VALUE || content_type.is_empty() {
                return Err(failure("bad-args", format!("store.put: {key:?}")));
            }
            if d.changes() >= MAX_WRITES && !d.writes.contains_key(key) {
                return Err(failure(
                    "too-many",
                    "store.put: 64 writes at most".to_owned(),
                ));
            }
            d.removed.remove(key);
            d.writes.insert(
                key.to_owned(),
                (value.as_bytes().to_vec(), content_type.to_owned()),
            );
            Ok(String::new())
        }
        "store.remove" => {
            if !key_ok(args) {
                return Err(failure("bad-args", format!("store.remove: {args:?}")));
            }
            if d.changes() >= MAX_WRITES && !d.removed.contains(args) {
                return Err(failure(
                    "too-many",
                    "store.remove: 64 changes at most".to_owned(),
                ));
            }
            d.writes.remove(args);
            d.removed.insert(args.to_owned());
            Ok(String::new())
        }
        other => Err(failure(
            "unknown-method",
            format!("no host method `{other}` in this runtime"),
        )),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(r: Result<String, host::Failure>) -> String {
        match r {
            Ok(v) => format!("ok {v}"),
            Err(f) => f.code,
        }
    }

    #[test]
    fn keys_stay_inside_the_bucket() {
        for bad in [
            "",
            "/a",
            "a/../b",
            "..",
            "./a",
            "a/.",
            "a\nb",
            &"k".repeat(513),
        ] {
            assert!(!key_ok(bad), "{bad:?}");
        }
        for good in ["a", "entries/1-2", "a.b/c..d", &"k".repeat(512)] {
            assert!(key_ok(good), "{good:?}");
        }
        reset();
        assert_eq!(code(call("store.get", "/etc")), "bad-args");
        assert_eq!(code(call("store.put", "../x\ntext/plain\nv")), "bad-args");
        assert_eq!(code(call("store.getMany", "a\n../b")), "bad-args");
        assert_eq!(code(call("store.delete", "a")), "unknown-method");
    }

    #[test]
    fn reads_miss_until_provided_and_see_the_runs_writes() {
        reset();
        assert_eq!(code(call("store.get", "a")), "miss");
        assert_eq!(code(call("store.list", "p/")), "miss");
        let needs = take_needs();
        assert_eq!(
            (needs.keys, needs.prefixes),
            (vec!["a".to_owned()], vec!["p/".to_owned()])
        );
        provide_object("a".to_owned(), Some(b"x\"y".to_vec()));
        provide_object("b".to_owned(), None);
        provide_listing("p/".to_owned(), vec!["p/2".to_owned()]);
        new_run();
        assert_eq!(code(call("store.get", "a")), "ok \"x\\\"y\"");
        assert_eq!(code(call("store.getMany", "a\nb")), "ok [\"x\\\"y\",null]");
        // A write is read back in the same run, and listed.
        assert_eq!(code(call("store.put", "p/1\ntext/plain\nnew")), "ok ");
        assert_eq!(code(call("store.get", "p/1")), "ok \"new\"");
        assert_eq!(code(call("store.list", "p/")), "ok [\"p/1\",\"p/2\"]");
        let writes = take_writes();
        assert_eq!(writes.len(), 1);
        assert_eq!(
            (writes[0].key.as_str(), writes[0].value.as_slice()),
            ("p/1", &b"new"[..])
        );
        // What is removed is gone for the same run, and a later write brings it back.
        new_run();
        assert_eq!(code(call("store.remove", "p/2")), "ok ");
        assert_eq!(code(call("store.remove", "a")), "ok ");
        assert_eq!(code(call("store.get", "a")), "ok null");
        assert_eq!(code(call("store.list", "p/")), "ok []");
        assert_eq!(code(call("store.put", "a\ntext/plain\nb")), "ok ");
        assert_eq!(take_removals(), ["p/2"]);
        assert_eq!(take_writes().len(), 1);
        // A new run forgets the last run's writes, not what was provided.
        assert_eq!(code(call("store.put", "q\ntext/plain\nv")), "ok ");
        new_run();
        assert!(take_writes().is_empty());
        assert_eq!(code(call("store.get", "a")), "ok \"x\\\"y\"");
        // A new request forgets everything.
        reset();
        assert_eq!(code(call("store.get", "a")), "miss");
    }

    #[test]
    fn a_run_writes_at_most_sixty_four_keys() {
        reset();
        for k in 0..MAX_WRITES {
            assert_eq!(
                code(call("store.put", &format!("k{k}\ntext/plain\nv"))),
                "ok "
            );
        }
        assert_eq!(
            code(call("store.put", "one-more\ntext/plain\nv")),
            "too-many"
        );
        assert_eq!(code(call("store.put", "k0\ntext/plain\nagain")), "ok ");
    }
}
