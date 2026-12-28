//! Static pages served from the mesh's store: an app replica that answers `GET` and `HEAD` from
//! the objects of one bucket, which it reads from its own box's store interface (decision 0018).
//!
//! ```text
//!  a visitor ──▶ a layer 7 router ──▶ this replica ──GET or HEAD /<bucket>/<prefix><path>──▶ its box's
//!            ◀──────── the object's bytes, type and ETag, as the store gave them ◀─────── store interface
//! ```
//!
//! Pages holds nothing that matters: every answer comes from what its box's store names now.
//! It may keep recently served objects in memory, by their hash, and serve one again only after
//! the store says that hash is still the one its key names ([`pages`]).
//!
//! # The rules
//!
//! - **Paths** ([`path`]): the request target's path, percent-decoded, names an object under the
//!   bucket and prefix; `/` and every path that ends in `/` name that folder's index document
//!   (`index.html`). Paths with `.` or `..` segments, empty segments, control bytes, backslashes
//!   or bytes that are not UTF-8 are refused (`400`); a target over [`path::MAX_TARGET`] bytes is
//!   `414`. The query is ignored.
//! - **Found**: `200` with the store's `Content-Type` and its `ETag` (the object's SHA-256), and
//!   `Cache-Control: no-cache`: a browser keeps the page and asks again each time, with
//!   `If-None-Match`, which is answered `304` when the store still names that hash.
//! - **Missing**: the bucket's not-found document (`404.html`) with status `404` if there is one,
//!   else a plain `404`.
//! - **The store cannot give it now** (it names the object but no box it reaches holds it, it is
//!   busy, or it cannot be reached at all): `503` with `Retry-After`, never another page. The
//!   layer 7 router sends a `GET` or `HEAD` answered `503` on to another replica, and a browser
//!   tries again later.
//! - **Methods**: `GET` and `HEAD`; anything else is `405`. A request with a body is refused.
//!
//! # What a replica is told
//!
//! Its settings come from `wasi:config` (wasmnet's devices get no environment and no
//! arguments). The box's app host tells every replica its surroundings under `app.bramble.`
//! ([`Settings`]); Pages' own settings are under `app.bramble-app-pages.`, from the image the
//! embedder declared and from the Deployment's `env`.
//!
//! | key | value | default |
//! |---|---|---|
//! | `app.bramble.store` | this box's store interface, `[address]:port` (told by the app host) | **required** |
//! | `app.bramble.app`, `app.bramble.replica`, `app.bramble.node` | the app, this replica's name on its box, its box's node id (told by the app host) | none |
//! | `app.bramble.access-key-id`, `app.bramble.secret-access-key` | the key its box issued it for the app's bucket (decision 0052); every store request is signed with it | unsigned |
//! | `app.bramble-app-pages.bucket` | the bucket Pages is served from | the one named as the app, which its key is for |
//! | `app.bramble-app-pages.prefix` | a key prefix inside the bucket, ending in `/` (`public/`) | none |
//! | `app.bramble-app-pages.listen` | where it listens for visitors | `[::]:8080` |
//! | `app.bramble-app-pages.index` | the index document of a folder | `index.html` |
//! | `app.bramble-app-pages.not-found` | the not-found document, under the prefix; empty for none | `404.html` |
//! | `app.bramble-app-pages.cache-bytes` | the most object bytes kept in memory; `0` keeps none | `4194304` |
//! | `app.bramble-app-pages.instance` | a name sent in every answer as `x-instance` | `app.bramble.replica` |
//!
//! A key under `app.bramble-app-pages.` that Pages does not know is an error, so a typo is never
//! silently ignored; keys under `app.bramble.` it does not know are facts it has no use for.
//!
//! # Bounds
//!
//! Every allocation a visitor drives is bounded ([`limits`]): connections, request heads, the
//! time a request may take, the store exchanges at once, the bytes of one answer and the cache.

#![deny(unsafe_code)]

use std::fmt;
use std::net::SocketAddr;

pub mod http;
pub mod pages;
pub mod path;

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;

/// The app's name: its config prefix (`app.<name>.`) and its export in a composed node
/// (`app-<name>`).
pub const APP: &str = "bramble-app-pages";

/// The prefix of the keys the box's app host sets for every replica.
pub const HOST_PREFIX: &str = "app.bramble.";

/// Pages' bounds. Each is a constant, so the most a visitor can make it hold is stated here.
pub mod limits {
    /// The most visitor connections at once; one more is closed at once, which a layer 7
    /// router takes as a failed replica and tries another.
    pub const MAX_CONNECTIONS: usize = 64;
    /// The most bytes of a request head; more is `431` and the connection closed.
    pub const MAX_HEAD: usize = 8 * 1024;
    /// The most header fields of a request head; more is `431` and the connection closed.
    pub const MAX_FIELDS: usize = 32;
    /// How long a request head may take from its first byte, in ms: then `408`, closed.
    pub const HEAD_TIME: u64 = 10_000;
    /// How long a connection may wait for its next request, in ms: then it is closed.
    pub const IDLE_TIME: u64 = 15_000;
    /// The most requests on one connection; the last is answered with `Connection: close`.
    pub const MAX_REQUESTS: u32 = 100;
    /// How long connecting to the store may take, in ms: then it is unreachable.
    pub const STORE_CONNECT: u64 = 500;
    /// How long one exchange with the store may take, connect included, in ms: then `503`.
    pub const STORE_TIME: u64 = 5_000;
    /// How long the store is taken as unreachable after a connect to it failed, in ms: requests
    /// meanwhile are answered `503` at once, without trying.
    pub const STORE_BACKOFF: u64 = 1_000;
    /// The most store `GET`s at once (each may hold an object); a request that needs one more is
    /// answered `503` at once. A `HEAD` holds no object bytes and is bounded by the connections
    /// alone, so cached pages are served while `GET`s of an object the store is slow to give
    /// (its copies across a split, say) hold every slot.
    pub const MAX_STORE: usize = 8;
    /// The largest answer read from the store: its cap on an object, and a head.
    pub const MAX_STORE_ANSWER: usize = (1 << 20) + MAX_HEAD;
    /// How long an answer may take to be written to the visitor, in ms: then the connection is
    /// dropped.
    pub const WRITE_TIME: u64 = 30_000;
    /// The most bytes written to a visitor in one write.
    pub const WRITE_CHUNK: usize = 64 * 1024;
    /// The largest cache a replica may be given.
    pub const MAX_CACHE: u64 = 64 << 20;
    /// What `Retry-After` says on a `503`, in seconds.
    pub const RETRY_AFTER: u32 = 2;
}

/// The default cache: 4 MiB of object bytes.
pub const DEFAULT_CACHE: u64 = 4 << 20;

/// The key a replica's box issued it for the app's bucket (decision 0052): its store requests
/// are signed with it, as Signature Version 4 signs.
#[derive(Clone, PartialEq, Eq)]
pub struct Key {
    /// The key's id.
    pub id: String,
    /// The key's secret.
    pub secret: String,
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Key({}, ..)", self.id)
    }
}

/// What a replica is told: the host's facts and Pages' own settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// This box's store interface.
    pub store: SocketAddr,
    /// The app, if the host said.
    pub app: Option<String>,
    /// This replica's name on its box, if the host said.
    pub replica: Option<String>,
    /// Its box's node id, if the host said.
    pub node: Option<String>,
    /// The bucket.
    pub bucket: String,
    /// The key prefix inside the bucket: empty, or ending in `/`.
    pub prefix: String,
    /// Where to listen.
    pub listen: SocketAddr,
    /// A folder's index document.
    pub index: String,
    /// The not-found document, under the prefix, if any.
    pub not_found: Option<String>,
    /// The most object bytes kept in memory.
    pub cache_bytes: u64,
    /// The name sent as `x-instance`, if any.
    pub instance: Option<String>,
    /// The key its box issued it, if it was told one: its store requests are signed with it.
    pub key: Option<Key>,
}

impl Settings {
    /// The settings from a device's whole config.
    pub fn from_config(all: Vec<(String, String)>) -> Result<Settings, SettingsError> {
        let own = format!("app.{APP}.");
        let mut store = None;
        let (mut app, mut replica, mut node) = (None, None, None);
        let (mut key_id, mut secret) = (None, None);
        let mut keys = std::collections::BTreeMap::new();
        for (key, value) in all {
            if let Some(k) = key.strip_prefix(HOST_PREFIX) {
                match k {
                    "store" => store = Some(value),
                    "app" => app = Some(value),
                    "replica" => replica = Some(value),
                    "node" => node = Some(value),
                    "access-key-id" => key_id = Some(value),
                    "secret-access-key" => secret = Some(value),
                    // A fact Pages has no use for.
                    _ => {}
                }
            } else if let Some(k) = key.strip_prefix(&own) {
                keys.insert(k.to_owned(), value);
            }
        }
        let store = match store {
            None => return Err(SettingsError::missing("app.bramble.store")),
            Some(v) => v
                .parse()
                .map_err(|_| SettingsError::invalid("app.bramble.store", &v, ADDR))?,
        };
        let mut take = |k: &str| keys.remove(k);
        // An app is given the key of the bucket of its own name: a file added under any name needs no more.
        let bucket = take("bucket")
            .or_else(|| app.clone())
            .ok_or_else(|| SettingsError::missing(&format!("{own}bucket")))?;
        if !path::is_bucket(&bucket) {
            return Err(SettingsError::invalid(
                &format!("{own}bucket"),
                &bucket,
                "a bucket name: 3 to 63 of a-z 0-9 . -, a letter or digit at each end",
            ));
        }
        let prefix = take("prefix").unwrap_or_default();
        if !prefix.is_empty() && !prefix.strip_suffix('/').is_some_and(path::is_key) {
            return Err(SettingsError::invalid(
                &format!("{own}prefix"),
                &prefix,
                "a key prefix ending in / (`public/`), without empty, `.` or `..` segments",
            ));
        }
        let listen = match take("listen") {
            None => SocketAddr::from(([0u16; 8], 8080)),
            Some(v) => v
                .parse()
                .map_err(|_| SettingsError::invalid(&format!("{own}listen"), &v, ADDR))?,
        };
        let index = take("index").unwrap_or_else(|| "index.html".to_owned());
        if index.contains('/') || !path::is_key(&index) {
            return Err(SettingsError::invalid(
                &format!("{own}index"),
                &index,
                "a file name without /",
            ));
        }
        let not_found = match take("not-found") {
            None => Some("404.html".to_owned()),
            Some(v) if v.is_empty() => None,
            Some(v) if path::is_key(&v) => Some(v),
            Some(v) => {
                return Err(SettingsError::invalid(
                    &format!("{own}not-found"),
                    &v,
                    "a key under the prefix, or nothing",
                ));
            }
        };
        let cache_bytes = match take("cache-bytes") {
            None => DEFAULT_CACHE,
            Some(v) => v
                .parse::<u64>()
                .ok()
                .filter(|n| *n <= limits::MAX_CACHE)
                .ok_or_else(|| {
                    SettingsError::invalid(
                        &format!("{own}cache-bytes"),
                        &v,
                        "a number of bytes, at most 67108864",
                    )
                })?,
        };
        let instance = take("instance").or_else(|| replica.clone());
        if let Some(i) = &instance
            && (i.is_empty() || i.len() > 128 || !i.bytes().all(|b| b.is_ascii_graphic()))
        {
            return Err(SettingsError::invalid(
                &format!("{own}instance"),
                i,
                "1 to 128 printable ASCII characters",
            ));
        }
        if let Some(key) = keys.into_keys().next() {
            return Err(SettingsError(format!("{own}{key}: not a key of Pages")));
        }
        Ok(Settings {
            store,
            app,
            replica,
            node,
            bucket,
            prefix,
            listen,
            index,
            not_found,
            cache_bytes,
            instance,
            key: key_id.zip(secret).map(|(id, secret)| Key { id, secret }),
        })
    }
}

const ADDR: &str = "a socket address like [fd00:1a::1]:8080";

/// A setting that cannot be used. Pages prints it and `run` returns an error, so the app host
/// sees the replica's program end and reports it failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsError(String);

impl SettingsError {
    fn missing(key: &str) -> Self {
        SettingsError(format!("{key}: required"))
    }

    fn invalid(key: &str, value: &str, expected: &str) -> Self {
        SettingsError(format!("{key}={value:?}: expected {expected}"))
    }
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "config {}", self.0)
    }
}

impl std::error::Error for SettingsError {}

/// One event as a line for stdout: `<kind> <key>=<value> ...` and a newline. Every byte of a
/// value outside printable ASCII, and every backslash, is written as `\xNN`, so the line splits
/// on spaces.
pub fn event_line(kind: &str, fields: &[(&str, String)]) -> String {
    let mut line = String::from(kind);
    for (key, value) in fields {
        line.push(' ');
        line.push_str(key);
        line.push('=');
        for b in value.bytes() {
            if b.is_ascii_graphic() && b != b'\\' {
                line.push(char::from(b));
            } else {
                line.push_str(&format!("\\x{b:02x}"));
            }
        }
    }
    line.push('\n');
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(p: &[(&str, &str)]) -> Vec<(String, String)> {
        p.iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn the_host_tells_the_store_and_the_image_the_rest() {
        let s = Settings::from_config(pairs(&[
            ("ipv6", "fd44::1:0/96"),
            ("app.bramble.store", "[fd00:1a::1]:8080"),
            ("app.bramble.app", "pages"),
            ("app.bramble.replica", "pages-2-0"),
            ("app.bramble.node", "ab"),
            ("app.bramble.later", "a fact Pages does not know"),
            ("app.bramble-app-pages.bucket", "web"),
            ("app.http-server.listen", "[::]:80"),
        ]))
        .unwrap();
        assert_eq!(s.store, "[fd00:1a::1]:8080".parse().unwrap());
        assert_eq!(s.bucket, "web");
        assert_eq!(s.prefix, "");
        assert_eq!(s.listen, "[::]:8080".parse().unwrap());
        assert_eq!(s.index, "index.html");
        assert_eq!(s.not_found.as_deref(), Some("404.html"));
        assert_eq!(s.cache_bytes, DEFAULT_CACHE);
        assert_eq!(
            s.instance.as_deref(),
            Some("pages-2-0"),
            "the replica by default"
        );
        let s = Settings::from_config(pairs(&[
            ("app.bramble.store", "10.0.0.1:8080"),
            ("app.bramble-app-pages.bucket", "photos.example"),
            ("app.bramble-app-pages.prefix", "public/www/"),
            ("app.bramble-app-pages.listen", "[::]:80"),
            ("app.bramble-app-pages.index", "home.htm"),
            ("app.bramble-app-pages.not-found", ""),
            ("app.bramble-app-pages.cache-bytes", "0"),
            ("app.bramble-app-pages.instance", "a1-pages-2-0"),
        ]))
        .unwrap();
        assert_eq!(s.prefix, "public/www/");
        assert_eq!(s.not_found, None);
        assert_eq!(s.cache_bytes, 0);
        assert_eq!(s.instance.as_deref(), Some("a1-pages-2-0"));
    }

    #[test]
    fn errors_name_the_key() {
        let base = [
            ("app.bramble.store", "[fd00:1a::1]:8080"),
            ("app.bramble-app-pages.bucket", "web"),
        ];
        for (extra, needle) in [
            (("app.bramble-app-pages.colour", "red"), "colour: not a key"),
            (("app.bramble-app-pages.bucket", "W"), "bucket="),
            (("app.bramble-app-pages.prefix", "public"), "prefix="),
            (("app.bramble-app-pages.prefix", "../"), "prefix="),
            (("app.bramble-app-pages.prefix", "a//"), "prefix="),
            (("app.bramble-app-pages.index", "a/b.html"), "index="),
            (("app.bramble-app-pages.not-found", "a/../b"), "not-found="),
            (
                ("app.bramble-app-pages.cache-bytes", "lots"),
                "cache-bytes=",
            ),
            (
                ("app.bramble-app-pages.cache-bytes", "67108865"),
                "cache-bytes=",
            ),
            (("app.bramble-app-pages.listen", "80"), "listen="),
            (("app.bramble-app-pages.instance", "a b"), "instance="),
            (("app.bramble.store", "nowhere"), "app.bramble.store="),
        ] {
            let mut p = pairs(&base);
            p.retain(|(k, _)| k != extra.0);
            p.push((extra.0.to_owned(), extra.1.to_owned()));
            let err = Settings::from_config(p).unwrap_err().to_string();
            assert!(err.contains(needle), "{err:?} lacks {needle:?}");
        }
        let err = Settings::from_config(pairs(&[("app.bramble-app-pages.bucket", "web")]))
            .unwrap_err()
            .to_string();
        assert!(err.contains("app.bramble.store: required"), "{err}");
        let err = Settings::from_config(pairs(&[("app.bramble.store", "[::1]:1")]))
            .unwrap_err()
            .to_string();
        assert!(err.contains("bucket: required"), "{err}");
        let named = [
            ("app.bramble.store", "[::1]:1"),
            ("app.bramble.app", "site"),
        ];
        assert_eq!(Settings::from_config(pairs(&named)).unwrap().bucket, "site");
    }

    #[test]
    fn an_event_line_splits_on_spaces() {
        assert_eq!(
            event_line("pages", &[("path", "/a b\\".to_owned())]),
            "pages path=/a\\x20b\\x5c\n"
        );
    }
}
