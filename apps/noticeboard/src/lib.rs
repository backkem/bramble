//! A shared noticeboard kept in a Bramble mesh's store: an app replica that serves a board of
//! short notes and takes new ones, each note an object under its own key, read and written
//! through its own box's store interface (decision 0028).
//!
//! ```text
//!  a visitor ──▶ a layer 7 router ──▶ this replica ──list, GET, PUT /<bucket>/…──▶ its box's
//!            ◀──────────── the board, or the note as stored ◀─────────────────── store interface
//! ```
//!
//! The noticeboard holds nothing that matters: the notes are the store's, the list of them is
//! the store's index (a listing of the bucket), and whether a note is copied is the store's word
//! (`safe`). Two sides of a split can both add notes: each note has a key of its own, so after
//! the heal both are there and nothing is merged.
//!
//! **Who may write.** The noticeboard has no sign-in: anyone who can reach the app (through any
//! box's layer 7 router) can add a note. The bucket itself is the app's: the replica signs every
//! store request with the key its box issued it, for the bucket named as the app (decision
//! 0052), and a device on the LAN without the owner's key can read the bucket but not write it.
//! A noticeboard told to keep its board in another app's bucket is refused by the store
//! (`403`), and says so in every exchange it reports (`list:403`).
//!
//! # What a visitor can ask
//!
//! | Request | Answer |
//! |---|---|
//! | `GET /` | the board's page ([`board::PAGE`]), `text/html` |
//! | `GET /notes` | the board as JSON (below), `200`; `503` with `Retry-After` if the store cannot list it now |
//! | `PUT /notes/<id>` with the text (`text/plain`, UTF-8, up to 500 bytes) | `201` and the note as stored, with `x-bramble-ack: safe` (copied to a second box) or `stored` (saved on one box, not yet copied); the same note sent again is `200` with what is stored; another text under the same id `409`; `503` if the store did not take it (sending it again is safe) |
//! | anything else | `404`, or `405` with `Allow` |
//!
//! ```text
//!  {"board":1,"site":"cabin","notes":[
//!    {"id":"6f1c…","text":"Milk\nbread","site":"home","at":1767225610123,"copied":true}, …],
//!   "unavailable":0,"unread":0,"invalid":0,"more":false}
//! ```
//!
//! `site` is the site label of the box that served the board (or `null`); each note's `site` is
//! that of the box that took it, `at` when, in ms since the Unix epoch. Notes come in order of
//! `at`, then id. `copied` is false while the store has not said `safe` for the note. A note
//! the index names but that no box this one reaches can give now is not shown, and is counted in
//! `unavailable`; `unread` counts notes the store did not give in time, `invalid` objects that
//! are not notes; `more` says the bucket holds more than one listing's worth. The rules are in
//! [`board`], a note's bytes in [`note`].
//!
//! # What a replica is told
//!
//! | key | value | default |
//! |---|---|---|
//! | `app.bramble.store` | this box's store interface, `[address]:port` (told by the app host) | **required** |
//! | `app.bramble.site` | the site label its box states (told by the app host, decision 0028) | none |
//! | `app.bramble.app`, `app.bramble.replica`, `app.bramble.node` | told by the app host | none |
//! | `app.bramble.access-key-id`, `app.bramble.secret-access-key` | the key its box issued it for the app's bucket (decision 0052); every store request is signed with it | unsigned |
//! | `app.bramble-app-noticeboard.bucket` | the bucket the board is kept in | the one named as the app, which its key is for |
//! | `app.bramble-app-noticeboard.listen` | where it listens for visitors | `[::]:8080` |
//! | `app.bramble-app-noticeboard.instance` | a name sent in every answer as `x-instance` | `app.bramble.replica` |
//!
//! A key under `app.bramble-app-noticeboard.` the noticeboard does not know is an error; keys
//! under `app.bramble.` it does not know are facts it has no use for.
//!
//! # Bounds
//!
//! Every allocation a visitor drives is bounded ([`limits`]).

#![deny(unsafe_code)]

use std::fmt;
use std::net::SocketAddr;

pub mod board;
pub mod http;
pub mod note;

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;

/// The app's name: its config prefix (`app.<name>.`) and its export in a composed node
/// (`app-<name>`).
pub const APP: &str = "bramble-app-noticeboard";

/// The prefix of the keys the box's app host sets for every replica.
pub const HOST_PREFIX: &str = "app.bramble.";

/// The noticeboard's bounds. Each is a constant, so the most a visitor can make it hold is
/// stated here.
pub mod limits {
    /// The most visitor connections at once; one more is closed at once.
    pub const MAX_CONNECTIONS: usize = 64;
    /// The most bytes of a request head; more is `431` and the connection closed.
    pub const MAX_HEAD: usize = 8 * 1024;
    /// The most header fields of a request head.
    pub const MAX_FIELDS: usize = 32;
    /// The most bytes of a request body; more is `413` and the connection closed.
    pub const MAX_BODY: usize = 2 * 1024;
    /// How long a request head may take from its first byte, in ms: then `408`, closed.
    pub const HEAD_TIME: u64 = 10_000;
    /// How long a request body may take after its head, in ms: then `408`, closed.
    pub const BODY_TIME: u64 = 10_000;
    /// How long a connection may wait for its next request, in ms: then it is closed.
    pub const IDLE_TIME: u64 = 15_000;
    /// The most requests on one connection; the last is answered with `Connection: close`.
    pub const MAX_REQUESTS: u32 = 100;
    /// How long connecting to the store may take, in ms: then it is unreachable.
    pub const STORE_CONNECT: u64 = 500;
    /// How long one exchange with the store may take, connect included, in ms. Under the layer 7
    /// router's wait for an answer (10 s), so a slow store is a `503` the router can act on.
    pub const STORE_TIME: u64 = 5_000;
    /// How long a visitor's write waits for `safe` before it is answered `stored`, in ms.
    pub const WRITE_WAIT: u64 = 3_000;
    /// How long each write of a followed note waits for `safe`, in ms.
    pub const FOLLOW_WAIT: u64 = 30_000;
    /// How long a follow waits after the store could not be asked, in ms.
    pub const FOLLOW_BACKOFF: u64 = 5_000;
    /// The most notes one replica follows at once.
    pub const MAX_FOLLOW: usize = 16;
    /// A view follows a note without its mark once it was written this long ago, in ms.
    pub const ORPHAN_AFTER: u64 = 60_000;
    /// The most store `GET`s of one view at once.
    pub const MAX_STORE: usize = 8;
    /// The most notes on the board; more are left out and `more` says so.
    pub const MAX_NOTES: usize = 400;
    /// The largest answer read from the store: a listing of 1,000 keys, and a head.
    pub const MAX_STORE_ANSWER: usize = (1 << 20) + MAX_HEAD;
    /// How long an answer may take to be written to the visitor, in ms.
    pub const WRITE_TIME: u64 = 30_000;
    /// The most bytes written to a visitor in one write.
    pub const WRITE_CHUNK: usize = 64 * 1024;
    /// What `Retry-After` says on a `503`, in seconds.
    pub const RETRY_AFTER: u32 = 2;
}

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

/// What a replica is told: the host's facts and the noticeboard's own settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// This box's store interface.
    pub store: SocketAddr,
    /// The site label this box states, if it states one.
    pub site: Option<String>,
    /// The app, if the host said.
    pub app: Option<String>,
    /// This replica's name on its box, if the host said.
    pub replica: Option<String>,
    /// Its box's node id, if the host said.
    pub node: Option<String>,
    /// The bucket.
    pub bucket: String,
    /// Where to listen.
    pub listen: SocketAddr,
    /// The name sent as `x-instance`, if any.
    pub instance: Option<String>,
    /// The key its box issued it, if it was told one: its store requests are signed with it.
    pub key: Option<Key>,
}

impl Settings {
    /// The settings from a device's whole config.
    pub fn from_config(all: Vec<(String, String)>) -> Result<Settings, SettingsError> {
        let own = format!("app.{APP}.");
        let (mut store, mut site) = (None, None);
        let (mut app, mut replica, mut node) = (None, None, None);
        let (mut key_id, mut secret) = (None, None);
        let mut keys = std::collections::BTreeMap::new();
        for (key, value) in all {
            if let Some(k) = key.strip_prefix(HOST_PREFIX) {
                match k {
                    "store" => store = Some(value),
                    "site" => site = Some(value),
                    "app" => app = Some(value),
                    "replica" => replica = Some(value),
                    "node" => node = Some(value),
                    "access-key-id" => key_id = Some(value),
                    "secret-access-key" => secret = Some(value),
                    // A fact the noticeboard has no use for.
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
        if let Some(s) = &site
            && !note::is_site(s)
        {
            return Err(SettingsError::invalid(
                "app.bramble.site",
                s,
                "a site label: 1 to 63 of a-z 0-9 -, not starting or ending with -",
            ));
        }
        let mut take = |k: &str| keys.remove(k);
        // An app is given the key of the bucket of its own name: a file added under any name needs no more.
        let bucket = take("bucket")
            .or_else(|| app.clone())
            .unwrap_or_else(|| "board".to_owned());
        if !is_bucket(&bucket) {
            return Err(SettingsError::invalid(
                &format!("{own}bucket"),
                &bucket,
                "a bucket name: 3 to 63 of a-z 0-9 . -, a letter or digit at each end",
            ));
        }
        let listen = match take("listen") {
            None => SocketAddr::from(([0u16; 8], 8080)),
            Some(v) => v
                .parse()
                .map_err(|_| SettingsError::invalid(&format!("{own}listen"), &v, ADDR))?,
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
            return Err(SettingsError(format!(
                "{own}{key}: not a key of the noticeboard"
            )));
        }
        Ok(Settings {
            store,
            site,
            app,
            replica,
            node,
            bucket,
            listen,
            instance,
            key: key_id.zip(secret).map(|(id, secret)| Key { id, secret }),
        })
    }
}

/// Whether `name` is a bucket name as the store takes one (decision 0013): 3 to 63 of
/// `a-z 0-9 . -`, a letter or digit at each end, no `..`.
pub fn is_bucket(name: &str) -> bool {
    let b = name.as_bytes();
    let edge = |c: Option<&u8>| c.is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    (3..=63).contains(&b.len())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'.' || *c == b'-')
        && edge(b.first())
        && edge(b.last())
        && !name.contains("..")
}

const ADDR: &str = "a socket address like [fd00:1a::1]:8080";

/// A setting that cannot be used. The noticeboard prints it and `run` returns an error, so the
/// app host sees the replica's program end and reports it failed.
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
    fn the_host_tells_the_store_and_the_site() {
        let s = Settings::from_config(pairs(&[
            ("app.bramble.store", "[fd00:1a::1]:8080"),
            ("app.bramble.site", "cabin"),
            ("app.bramble.replica", "board-2-0"),
            ("app.bramble.later", "a fact the noticeboard does not know"),
        ]))
        .unwrap();
        assert_eq!(s.store, "[fd00:1a::1]:8080".parse().unwrap());
        assert_eq!(s.site.as_deref(), Some("cabin"));
        assert_eq!(s.bucket, "board");
        assert_eq!(s.listen, "[::]:8080".parse().unwrap());
        assert_eq!(s.instance.as_deref(), Some("board-2-0"));
        let s = Settings::from_config(pairs(&[
            ("app.bramble.store", "10.0.0.1:8080"),
            ("app.bramble-app-noticeboard.bucket", "notes.home"),
            ("app.bramble-app-noticeboard.listen", "[::]:80"),
            ("app.bramble-app-noticeboard.instance", "a1-board"),
        ]))
        .unwrap();
        assert_eq!((s.site, s.bucket.as_str()), (None, "notes.home"));
        assert_eq!(s.instance.as_deref(), Some("a1-board"));
        // One added under a name of its own keeps its notes in the bucket that its key is for.
        let named = [
            ("app.bramble.store", "[::1]:1"),
            ("app.bramble.app", "notes"),
        ];
        assert_eq!(
            Settings::from_config(pairs(&named)).unwrap().bucket,
            "notes"
        );
    }

    #[test]
    fn errors_name_the_key() {
        for (extra, needle) in [
            (
                ("app.bramble-app-noticeboard.colour", "red"),
                "colour: not a key",
            ),
            (("app.bramble-app-noticeboard.bucket", "B"), "bucket="),
            (("app.bramble-app-noticeboard.listen", "80"), "listen="),
            (("app.bramble-app-noticeboard.instance", "a b"), "instance="),
            (("app.bramble.site", "Home"), "app.bramble.site="),
            (("app.bramble.store", "nowhere"), "app.bramble.store="),
        ] {
            let mut p = pairs(&[("app.bramble.store", "[fd00:1a::1]:8080")]);
            p.retain(|(k, _)| k != extra.0);
            p.push((extra.0.to_owned(), extra.1.to_owned()));
            let err = Settings::from_config(p).unwrap_err().to_string();
            assert!(err.contains(needle), "{err:?} lacks {needle:?}");
        }
        let err = Settings::from_config(Vec::new()).unwrap_err().to_string();
        assert!(err.contains("app.bramble.store: required"), "{err}");
    }
}
