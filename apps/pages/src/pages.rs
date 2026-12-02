//! Pages' rules: what a visitor's request asks of the store, and what the store's answers
//! make of it. No I/O: the glue reads the visitor's head, carries each [`StoreAsk`] to the store
//! interface and back, and writes the [`Answer`].
//!
//! ```text
//!  visitor's head ──Pages::start──▶ an answer now (400, 405, 503 while the store is away …)
//!                              └─▶ an Exchange ──ask──▶ HEAD or GET to the store ──answered──▶ ask again, or the answer
//! ```
//!
//! # One request
//!
//! A `GET` of a key that the cache does not hold, from a visitor that names no `ETag`, is one
//! store `GET`. Otherwise the store is asked a `HEAD` first, which it answers from its index
//! alone (no object bytes are read or fetched), and then:
//!
//! - the visitor's `If-None-Match` names the current hash: `304`;
//! - a `HEAD` from the visitor: answered from the store's `HEAD`;
//! - the cache holds the current hash's bytes: served from the cache;
//! - otherwise a store `GET`.
//!
//! A store `404` turns the request into one for the not-found document, served with status
//! `404`; when that is missing too, or cannot be had, the answer is a plain `404`. A store `503`
//! (it names the object but cannot give it now, or it is busy) is the visitor's `503`, as is a
//! store that cannot be reached or does not answer in time.
//!
//! # The cache, and why it is never stale
//!
//! [`Cache`] keeps recently served objects by key and hash, within its bytes. An entry is served
//! only after the store's `HEAD` named that very hash for that key, in this request; the bytes
//! of a hash never change (the store names objects by their SHA-256), so a cached answer is
//! exactly what a `GET` would have given, and its `ETag` names its bytes. A changed file is
//! served changed as soon as this box's index names the new hash: the bound is the time the
//! change takes to reach this box's shared map, nothing of the cache's own. Every answer's body
//! and `ETag` come from one store answer, or from one `HEAD` and the bytes of the hash it named:
//! never an old body under a new `ETag`.

use std::collections::BTreeMap;
use std::rc::Rc;

use crate::Settings;
use crate::http::{Answer, Request, StoreAnswer};
use crate::limits::{RETRY_AFTER, STORE_BACKOFF};
use crate::path::{self, Refused};

/// The methods Pages serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Method {
    /// `GET`.
    Get,
    /// `HEAD`.
    Head,
}

/// What a request comes to at first.
#[derive(Debug)]
#[non_exhaustive]
pub enum Start {
    /// An answer now, without the store.
    Answer(Answer),
    /// The store must be asked.
    Ask(Exchange),
}

/// What is asked of the store next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// A `HEAD`: the key's current hash, type and size, from the store's index.
    Check,
    /// A `GET`: the bytes.
    Fetch,
}

/// What the cache did for a request, for its log line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Cached {
    /// Not asked: no cache, or nothing to serve from it.
    No,
    /// The cache held no bytes of the key.
    Miss,
    /// It held the bytes of another hash: dropped, and the new ones fetched.
    Stale,
    /// Served from the cache.
    Hit,
}

impl Cached {
    /// The word for a log line.
    pub fn word(self) -> &'static str {
        match self {
            Cached::No => "no",
            Cached::Miss => "miss",
            Cached::Stale => "stale",
            Cached::Hit => "hit",
        }
    }
}

/// One request to the store interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreAsk {
    /// `GET` or `HEAD`.
    pub method: &'static str,
    /// The path: `/<bucket>/<key>`, percent-encoded.
    pub path: String,
}

impl StoreAsk {
    /// Whether the answer has no body.
    pub fn head_only(&self) -> bool {
        self.method == "HEAD"
    }
}

/// A request under way: what it asked, and what it has learnt.
#[derive(Debug)]
pub struct Exchange {
    method: Method,
    /// The key asked of the store now: the one the path named, or the not-found document's.
    key: String,
    /// Serving the not-found document: answered `404`.
    missing: bool,
    /// The visitor's `If-None-Match`.
    tags: Vec<String>,
    stage: Stage,
    /// What was asked of the store, in order.
    trail: Vec<&'static str>,
    cached: Cached,
}

/// Pages: its settings, its cache, and whether the store was reachable lately.
#[derive(Debug)]
pub struct Pages {
    settings: Settings,
    cache: Cache,
    /// Until when (ms) the store is taken as unreachable.
    away_until: u64,
}

impl Pages {
    /// A Pages replica with these settings and an empty cache.
    pub fn new(settings: Settings) -> Pages {
        let cache = Cache::new(settings.cache_bytes);
        Pages {
            settings,
            cache,
            away_until: 0,
        }
    }

    /// Its settings.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Its cache.
    pub fn cache(&self) -> &Cache {
        &self.cache
    }

    /// A visitor's request, whose whole head is `request`, at `now` ms.
    pub fn start(&mut self, request: &Request, now: u64) -> Start {
        let head_only = request.method == "HEAD";
        let answer = |a: Answer| Start::Answer(if head_only { without_body(a) } else { a });
        // A body is never read: a request that has one is refused, and the connection closed.
        if request.all("transfer-encoding").next().is_some() {
            return answer(closing(
                self.plain(501, "Transfer-Encoding is not supported"),
            ));
        }
        let lengths: Vec<&[u8]> = request.all("content-length").collect();
        match lengths.as_slice() {
            [] | [b"0"] => {}
            [one] if std::str::from_utf8(one).is_ok_and(|v| v.trim().parse::<u64>().is_ok()) => {
                return answer(closing(self.plain(413, "a request with a body")));
            }
            _ => {
                return answer(closing(
                    self.plain(400, "a Content-Length that is no length"),
                ));
            }
        }
        let method = match request.method.as_str() {
            "GET" => Method::Get,
            "HEAD" => Method::Head,
            _ => return answer(self.plain(405, "Pages answers GET and HEAD")),
        };
        let key = match path::name(&request.target, &self.settings.prefix, &self.settings.index) {
            Ok(key) => key,
            Err(Refused::TooLong) => return answer(self.plain(414, "the target is too long")),
            Err(Refused::BadRequest(why)) => return answer(self.plain(400, why)),
        };
        if now < self.away_until {
            return answer(self.unavailable());
        }
        let mut ex = Exchange {
            method,
            key,
            missing: false,
            tags: request.if_none_match(),
            stage: Stage::Fetch,
            trail: Vec::new(),
            cached: Cached::No,
        };
        if !path::fits(&self.settings.bucket, &ex.key) {
            // No such key can be stored: it is missing.
            return match ex.not_found(self) {
                Some(a) => answer(a),
                None => Start::Ask(ex),
            };
        }
        ex.stage = ex.first_stage(self);
        Start::Ask(ex)
    }

    /// A plain answer of Pages' own: `text` and a line end.
    fn plain(&self, status: u16, text: &str) -> Answer {
        let mut fields = vec![
            ("Content-Type", "text/plain; charset=utf-8".to_owned()),
            (
                "Cache-Control",
                if status == 503 {
                    "no-store"
                } else {
                    "no-cache"
                }
                .to_owned(),
            ),
        ];
        if status == 503 {
            fields.push(("Retry-After", RETRY_AFTER.to_string()));
        }
        if status == 405 {
            fields.push(("Allow", "GET, HEAD".to_owned()));
        }
        Answer::new(
            status,
            self.signed(fields),
            Rc::from(format!("{text}\n").as_bytes()),
        )
    }

    /// `503`: the page cannot be had now; try again, here or at another replica.
    fn unavailable(&self) -> Answer {
        self.plain(503, "this page cannot be had from the store now; try again")
    }

    /// An object: `status` (`200`, or `404` for the not-found document), its type, its `ETag`.
    fn object(
        &self,
        status: u16,
        etag: &str,
        content_type: Option<&str>,
        length: u64,
        body: Rc<[u8]>,
    ) -> Answer {
        let fields = vec![
            (
                "Content-Type",
                content_type
                    .unwrap_or("application/octet-stream")
                    .to_owned(),
            ),
            ("ETag", etag.to_owned()),
            ("Cache-Control", "no-cache".to_owned()),
            ("X-Content-Type-Options", "nosniff".to_owned()),
        ];
        Answer {
            status,
            fields: self.signed(fields),
            body,
            length,
            close: false,
        }
    }

    fn not_modified(&self, etag: &str) -> Answer {
        let fields = vec![
            ("ETag", etag.to_owned()),
            ("Cache-Control", "no-cache".to_owned()),
        ];
        Answer::new(304, self.signed(fields), Rc::from(&[][..]))
    }

    /// `fields`, and `x-instance` if Pages has a name.
    fn signed(&self, mut fields: Vec<(&'static str, String)>) -> Vec<(&'static str, String)> {
        if let Some(i) = &self.settings.instance {
            fields.push(("x-instance", i.clone()));
        }
        fields
    }
}

impl Exchange {
    /// What to ask the store now.
    pub fn ask(&mut self, pages: &Pages) -> StoreAsk {
        let method = match self.stage {
            Stage::Check => "HEAD",
            Stage::Fetch => "GET",
        };
        self.trail.push(match self.stage {
            Stage::Check => "head",
            Stage::Fetch => "get",
        });
        StoreAsk {
            method,
            path: path::store_path(&pages.settings.bucket, &self.key),
        }
    }

    /// The store answered the last ask: the visitor's answer, or `None` to ask again.
    pub fn answered(&mut self, pages: &mut Pages, a: StoreAnswer) -> Option<Answer> {
        let answer = match a.status {
            200 => self.found(pages, a)?,
            404 => self.not_found(pages)?,
            503 if !self.missing => pages.unavailable(),
            _ if self.missing => pages.plain(404, "not found"),
            _ => pages.plain(502, "the store gave an answer Pages cannot use"),
        };
        Some(self.finish(answer))
    }

    /// The store could not be asked: it could not be reached (`unreachable`), or it did not
    /// answer whole in time. The visitor's answer.
    pub fn failed(&mut self, pages: &mut Pages, now: u64, unreachable: bool) -> Answer {
        if unreachable {
            pages.away_until = now.saturating_add(STORE_BACKOFF);
        }
        let answer = if self.missing {
            pages.plain(404, "not found")
        } else {
            pages.unavailable()
        };
        self.finish(answer)
    }

    /// The key asked of the store last.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// What was asked of the store, in order (`head,get`).
    pub fn trail(&self) -> String {
        self.trail.join(",")
    }

    /// What the cache did.
    pub fn cached(&self) -> Cached {
        self.cached
    }

    /// The first ask for the key: a `HEAD` when it may spare the bytes (the visitor names an
    /// `ETag`, the cache holds the key, or the visitor asks only a `HEAD`), else a `GET`.
    fn first_stage(&mut self, pages: &Pages) -> Stage {
        let held = pages.cache.has(&self.key);
        if pages.cache.max() > 0 {
            self.cached = if held { Cached::Hit } else { Cached::Miss };
        }
        let tags = !self.missing && !self.tags.is_empty();
        if self.method == Method::Head || tags || held {
            Stage::Check
        } else {
            Stage::Fetch
        }
    }

    /// The store answered `200`.
    fn found(&mut self, pages: &mut Pages, a: StoreAnswer) -> Option<Answer> {
        let Some(etag) = a.etag else {
            return Some(pages.plain(502, "the store named no ETag"));
        };
        if !self.missing && self.tags.iter().any(|t| t == "*" || *t == etag) {
            return Some(pages.not_modified(&etag));
        }
        let status = if self.missing { 404 } else { 200 };
        let kind = a.content_type.as_deref();
        match self.stage {
            Stage::Check if self.method == Method::Head => {
                Some(pages.object(status, &etag, kind, a.length, Rc::from(&[][..])))
            }
            Stage::Check => {
                if let Some(body) = pages.cache.get(&self.key, &etag) {
                    self.cached = Cached::Hit;
                    let length = body.len() as u64;
                    return Some(pages.object(status, &etag, kind, length, body));
                }
                if pages.cache.has(&self.key) {
                    self.cached = Cached::Stale;
                    pages.cache.remove(&self.key);
                } else if pages.cache.max() > 0 {
                    self.cached = Cached::Miss;
                }
                self.stage = Stage::Fetch;
                None
            }
            Stage::Fetch => {
                pages.cache.put(&self.key, &etag, a.body.clone());
                Some(pages.object(status, &etag, kind, a.length, a.body))
            }
        }
    }

    /// The store names no such key: the not-found document next, or a plain `404`.
    fn not_found(&mut self, pages: &Pages) -> Option<Answer> {
        let plain = || Some(pages.plain(404, "not found"));
        if self.missing {
            return plain();
        }
        let Some(document) = &pages.settings.not_found else {
            return plain();
        };
        let key = format!("{}{document}", pages.settings.prefix);
        if key == self.key || !path::fits(&pages.settings.bucket, &key) {
            return plain();
        }
        self.missing = true;
        self.key = key;
        self.stage = self.first_stage(pages);
        None
    }

    /// The answer as the visitor's method wants it.
    fn finish(&self, answer: Answer) -> Answer {
        match self.method {
            Method::Head => without_body(answer),
            Method::Get => answer,
        }
    }
}

/// `a` without its body, stating the length it would have had.
fn without_body(mut a: Answer) -> Answer {
    a.body = Rc::from(&[][..]);
    a
}

/// `a`, closing the connection after it.
fn closing(mut a: Answer) -> Answer {
    a.close = true;
    a
}

/// What an entry costs the cache besides its key, tag and bytes.
const ENTRY_COST: u64 = 64;

/// Recently served objects, by key and hash, within a number of bytes: the least recently used
/// go first. An object larger than a quarter of the cache is not kept.
#[derive(Debug)]
pub struct Cache {
    max: u64,
    used: u64,
    entries: BTreeMap<String, Entry>,
    /// Keys by when they were last used.
    order: BTreeMap<u64, String>,
    tick: u64,
}

#[derive(Debug)]
struct Entry {
    etag: String,
    body: Rc<[u8]>,
    at: u64,
}

impl Cache {
    /// An empty cache of at most `max` bytes; `0` keeps nothing.
    pub fn new(max: u64) -> Cache {
        Cache {
            max,
            used: 0,
            entries: BTreeMap::new(),
            order: BTreeMap::new(),
            tick: 0,
        }
    }

    /// Its bound, in bytes.
    pub fn max(&self) -> u64 {
        self.max
    }

    /// The bytes it holds, keys, tags and a fixed cost per entry included.
    pub fn used(&self) -> u64 {
        self.used
    }

    /// How many objects it holds.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether it holds nothing.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether it holds bytes of `key`, of any hash.
    pub fn has(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    /// The bytes of `key` if they are those of `etag`; marks them used.
    pub fn get(&mut self, key: &str, etag: &str) -> Option<Rc<[u8]>> {
        self.tick += 1;
        let e = self.entries.get_mut(key).filter(|e| e.etag == etag)?;
        self.order.remove(&e.at);
        e.at = self.tick;
        self.order.insert(e.at, key.to_owned());
        Some(e.body.clone())
    }

    /// Keeps `body` as the bytes of `key` with `etag`, in place of any it held, making room by
    /// dropping the least recently used.
    pub fn put(&mut self, key: &str, etag: &str, body: Rc<[u8]>) {
        self.remove(key);
        let need = cost(key, etag, body.len());
        if need > self.max / 4 {
            return;
        }
        while self.used + need > self.max {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            if let Some(e) = self.entries.remove(&oldest) {
                self.used -= cost(&oldest, &e.etag, e.body.len());
            }
        }
        self.tick += 1;
        self.order.insert(self.tick, key.to_owned());
        self.entries.insert(
            key.to_owned(),
            Entry {
                etag: etag.to_owned(),
                body,
                at: self.tick,
            },
        );
        self.used += need;
    }

    /// Drops what it holds of `key`.
    pub fn remove(&mut self, key: &str) {
        if let Some(e) = self.entries.remove(key) {
            self.order.remove(&e.at);
            self.used -= cost(key, &e.etag, e.body.len());
        }
    }
}

fn cost(key: &str, etag: &str, len: usize) -> u64 {
    (key.len() + etag.len() + len) as u64 + ENTRY_COST
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{Head, read_head};
    use proptest::prelude::*;

    fn settings(cache: u64) -> Settings {
        Settings::from_config(vec![
            (
                "app.bramble.store".to_owned(),
                "[fd00:1a::1]:8080".to_owned(),
            ),
            ("app.bramble.replica".to_owned(), "pages-2-0".to_owned()),
            ("app.bramble-app-pages.bucket".to_owned(), "web".to_owned()),
            (
                "app.bramble-app-pages.cache-bytes".to_owned(),
                cache.to_string(),
            ),
        ])
        .unwrap()
    }

    /// The store, as Pages sees it: each key's current version and type, and the bytes of
    /// each version. A version's `ETag` is `"v<n>"`, and its bytes say `<key> v<n>`.
    #[derive(Default)]
    struct Store {
        keys: BTreeMap<String, (u32, String)>,
        next: u32,
        /// Keys whose bytes no reachable box holds: `503`.
        unavailable: Vec<String>,
        /// Not reachable at all.
        away: bool,
        /// Every ask, in order.
        asked: Vec<String>,
    }

    impl Store {
        fn put(&mut self, key: &str, kind: &str) -> u32 {
            self.next += 1;
            self.keys
                .insert(key.to_owned(), (self.next, kind.to_owned()));
            self.next
        }

        fn bytes(key: &str, v: u32) -> Vec<u8> {
            format!("{key} v{v}").into_bytes()
        }

        fn answer(&mut self, ask: &StoreAsk) -> Option<StoreAnswer> {
            self.asked.push(format!("{} {}", ask.method, ask.path));
            if self.away {
                return None;
            }
            let key = ask.path.strip_prefix("/web/").unwrap().replace("%20", " ");
            let none = || Rc::from(&[][..]);
            let Some((v, kind)) = self.keys.get(&key) else {
                return Some(StoreAnswer {
                    status: 404,
                    etag: None,
                    content_type: Some("application/xml".to_owned()),
                    length: 0,
                    body: none(),
                });
            };
            if self.unavailable.contains(&key) && !ask.head_only() {
                return Some(StoreAnswer {
                    status: 503,
                    etag: None,
                    content_type: None,
                    length: 0,
                    body: none(),
                });
            }
            let bytes = Store::bytes(&key, *v);
            Some(StoreAnswer {
                status: 200,
                etag: Some(format!("\"v{v}\"")),
                content_type: Some(kind.clone()),
                length: bytes.len() as u64,
                body: if ask.head_only() {
                    none()
                } else {
                    Rc::from(bytes)
                },
            })
        }
    }

    fn request(text: &str) -> Request {
        let text = format!("{text}\r\n\r\n");
        match read_head(text.as_bytes()) {
            Head::Complete(r, _) => r,
            other => panic!("{other:?}"),
        }
    }

    /// Plays one request through `pages` against `store`, as the glue does, at `now` ms.
    fn visit(pages: &mut Pages, store: &mut Store, head: &str, now: u64) -> (Answer, String) {
        let mut ex = match pages.start(&request(head), now) {
            Start::Answer(a) => return (a, String::new()),
            Start::Ask(ex) => ex,
        };
        loop {
            let ask = ex.ask(pages);
            let answer = match store.answer(&ask) {
                None => ex.failed(pages, now, true),
                Some(a) => match ex.answered(pages, a) {
                    Some(answer) => answer,
                    None => continue,
                },
            };
            return (answer, format!("{} {}", ex.trail(), ex.cached().word()));
        }
    }

    fn get(pages: &mut Pages, store: &mut Store, path: &str) -> (Answer, String) {
        visit(
            pages,
            store,
            &format!("GET {path} HTTP/1.1\r\nHost: pages"),
            0,
        )
    }

    fn body(a: &Answer) -> String {
        String::from_utf8_lossy(&a.body).into_owned()
    }

    #[test]
    fn index_documents_types_and_tags() {
        let mut store = Store::default();
        store.put("index.html", "text/html; charset=utf-8");
        store.put("css/pages.css", "text/css");
        store.put("docs/index.html", "text/html");
        let mut pages = Pages::new(settings(0));
        let (a, trail) = get(&mut pages, &mut store, "/");
        assert_eq!((a.status, body(&a).as_str()), (200, "index.html v1"));
        assert_eq!(a.field("Content-Type"), Some("text/html; charset=utf-8"));
        assert_eq!(a.field("ETag"), Some("\"v1\""));
        assert_eq!(a.field("Cache-Control"), Some("no-cache"));
        assert_eq!(a.field("x-instance"), Some("pages-2-0"));
        assert_eq!(trail, "get no", "without a cache: one GET");
        let (a, _) = get(&mut pages, &mut store, "/css/pages.css?v=9");
        assert_eq!((a.status, a.field("Content-Type")), (200, Some("text/css")));
        let (a, _) = get(&mut pages, &mut store, "/docs/");
        assert_eq!(body(&a), "docs/index.html v3");
        // The ETag again: 304 after a HEAD, no bytes asked.
        let (a, trail) = visit(
            &mut pages,
            &mut store,
            "GET / HTTP/1.1\r\nIf-None-Match: W/\"v1\"",
            0,
        );
        assert_eq!(
            (a.status, a.body.len(), trail.as_str()),
            (304, 0, "head no")
        );
        assert!(!String::from_utf8_lossy(&a.head()).contains("Content-Length"));
        // Another ETag: the page.
        let (a, trail) = visit(
            &mut pages,
            &mut store,
            "GET / HTTP/1.1\r\nIf-None-Match: \"v0\"",
            0,
        );
        assert_eq!((a.status, trail.as_str()), (200, "head,get no"));
    }

    #[test]
    fn missing_pages_get_the_not_found_document_or_a_plain_404() {
        let mut store = Store::default();
        let mut pages = Pages::new(settings(0));
        let (a, trail) = get(&mut pages, &mut store, "/nope.html");
        assert_eq!((a.status, body(&a).as_str()), (404, "not found\n"));
        assert_eq!(trail, "get,get no", "the page, then the not-found document");
        store.put("404.html", "text/html");
        let (a, _) = get(&mut pages, &mut store, "/nope.html");
        assert_eq!((a.status, body(&a).as_str()), (404, "404.html v1"));
        assert_eq!(a.field("Content-Type"), Some("text/html"));
        // A folder without its index, and the not-found document itself: never a loop.
        let (a, _) = get(&mut pages, &mut store, "/img/");
        assert_eq!(a.status, 404);
        let (a, _) = get(&mut pages, &mut store, "/404.html");
        assert_eq!((a.status, body(&a).as_str()), (200, "404.html v1"));
        store.keys.clear();
        let (a, trail) = get(&mut pages, &mut store, "/404.html");
        assert_eq!((a.status, trail.as_str()), (404, "get no"));
        // A key too long to be stored is missing without asking for it.
        store.put("404.html", "text/html");
        let long = format!("/{}", "a".repeat(250));
        let (a, trail) = get(&mut pages, &mut store, &long);
        assert_eq!((a.status, trail.as_str()), (404, "get no"));
        // If-None-Match does not turn a 404 into a 304.
        let (a, _) = visit(
            &mut pages,
            &mut store,
            "GET /x HTTP/1.1\r\nIf-None-Match: \"v2\"",
            0,
        );
        assert_eq!(a.status, 404);
    }

    #[test]
    fn head_requests_ask_the_index_only() {
        let mut store = Store::default();
        store.put("index.html", "text/html");
        store.put("404.html", "text/html");
        let mut pages = Pages::new(settings(4 << 20));
        let (a, trail) = visit(&mut pages, &mut store, "HEAD / HTTP/1.1", 0);
        assert_eq!((a.status, a.length, a.body.len()), (200, 13, 0));
        assert_eq!(trail, "head miss");
        let (a, trail) = visit(&mut pages, &mut store, "HEAD /x HTTP/1.1", 0);
        assert_eq!((a.status, a.length, a.body.len()), (404, 11, 0));
        assert_eq!(trail, "head,head miss");
        let (a, _) = visit(&mut pages, &mut store, "HEAD /%zz HTTP/1.1", 0);
        assert_eq!((a.status, a.body.len()), (400, 0));
    }

    #[test]
    fn the_cache_serves_only_the_hash_the_index_names_now() {
        let mut store = Store::default();
        store.put("index.html", "text/html");
        let mut pages = Pages::new(settings(4 << 20));
        let (a, trail) = get(&mut pages, &mut store, "/");
        assert_eq!(
            (body(&a).as_str(), trail.as_str()),
            ("index.html v1", "get miss")
        );
        let (a, trail) = get(&mut pages, &mut store, "/");
        assert_eq!(
            (body(&a).as_str(), trail.as_str()),
            ("index.html v1", "head hit")
        );
        // Changed in the store: the next answer is the new page, under the new tag.
        store.put("index.html", "text/html");
        let (a, trail) = get(&mut pages, &mut store, "/");
        assert_eq!(
            (body(&a).as_str(), trail.as_str()),
            ("index.html v2", "head,get stale")
        );
        assert_eq!(a.field("ETag"), Some("\"v2\""));
        // The type changed alone (same bytes, so the same hash): the new type.
        store
            .keys
            .insert("index.html".to_owned(), (2, "text/plain".to_owned()));
        let (a, trail) = get(&mut pages, &mut store, "/");
        assert_eq!(a.field("Content-Type"), Some("text/plain"));
        assert_eq!(trail, "head hit");
        // Deleted: the not-found answer, never the cached page.
        store.keys.clear();
        let (a, _) = get(&mut pages, &mut store, "/");
        assert_eq!(a.status, 404);
    }

    #[test]
    fn a_store_that_cannot_give_the_page_is_503_never_a_made_up_page() {
        let mut store = Store::default();
        store.put("index.html", "text/html");
        store.unavailable.push("index.html".to_owned());
        let mut pages = Pages::new(settings(0));
        let (a, _) = get(&mut pages, &mut store, "/");
        assert_eq!(a.status, 503);
        assert_eq!(a.field("Retry-After"), Some("2"));
        assert_eq!(a.field("Cache-Control"), Some("no-store"));
        // Unreachable: 503, and for a second every request is answered at once.
        store.unavailable.clear();
        store.away = true;
        let (a, _) = visit(&mut pages, &mut store, "GET / HTTP/1.1", 1_000);
        assert_eq!(a.status, 503);
        store.away = false;
        let asked = store.asked.len();
        let (a, _) = visit(&mut pages, &mut store, "GET / HTTP/1.1", 1_999);
        assert_eq!((a.status, store.asked.len()), (503, asked));
        let (a, _) = visit(&mut pages, &mut store, "GET / HTTP/1.1", 2_000);
        assert_eq!(a.status, 200);
        // A missing page whose not-found document cannot be had: a plain 404.
        store.put("404.html", "text/html");
        store.unavailable.push("404.html".to_owned());
        let (a, _) = visit(&mut pages, &mut store, "GET /x HTTP/1.1", 3_000);
        assert_eq!((a.status, body(&a).as_str()), (404, "not found\n"));
        // A cached page whose bytes the store cannot give now is still served: the index names
        // its hash, and the cache holds exactly those bytes.
        let mut pages = Pages::new(settings(4 << 20));
        store.unavailable.clear();
        get(&mut pages, &mut store, "/");
        store.unavailable.push("index.html".to_owned());
        let (a, trail) = get(&mut pages, &mut store, "/");
        assert_eq!((a.status, trail.as_str()), (200, "head hit"));
    }

    #[test]
    fn what_is_refused_before_the_store_is_asked() {
        let mut store = Store::default();
        let mut pages = Pages::new(settings(0));
        for (head, status, close) in [
            ("POST / HTTP/1.1", 405, false),
            ("DELETE / HTTP/1.1", 405, false),
            ("GET / HTTP/1.1\r\nContent-Length: 5", 413, true),
            ("GET / HTTP/1.1\r\nContent-Length: x", 400, true),
            (
                "GET / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 1",
                400,
                true,
            ),
            ("GET / HTTP/1.1\r\nTransfer-Encoding: chunked", 501, true),
            ("GET /a/../b HTTP/1.1", 400, false),
            ("GET http://pages/ HTTP/1.1", 400, false),
        ] {
            let (a, _) = visit(&mut pages, &mut store, head, 0);
            assert_eq!((a.status, a.close), (status, close), "{head}");
        }
        let (a, _) = visit(&mut pages, &mut store, "POST / HTTP/1.1", 0);
        assert_eq!(a.field("Allow"), Some("GET, HEAD"));
        let long = format!("GET /{} HTTP/1.1", "a".repeat(2048));
        assert_eq!(visit(&mut pages, &mut store, &long, 0).0.status, 414);
        assert!(store.asked.is_empty());
        let (a, _) = visit(
            &mut pages,
            &mut store,
            "GET / HTTP/1.1\r\nContent-Length: 0",
            0,
        );
        assert_eq!(a.status, 404);
    }

    #[test]
    fn the_cache_keeps_to_its_bytes_and_drops_the_oldest() {
        let mut c = Cache::new(1_000);
        let body = |n: usize| -> Rc<[u8]> { Rc::from(vec![b'x'; n]) };
        // Each costs 1 + 3 + 50 + 64 = 118 bytes: eight fit in 1,000, a ninth does not.
        for key in ["a", "b", "c", "d", "e", "f", "g", "h"] {
            c.put(key, "\"1\"", body(50));
        }
        assert_eq!((c.len(), c.used()), (8, 944));
        assert!(c.get("a", "\"1\"").is_some(), "a is now the most recent");
        assert!(c.get("a", "\"2\"").is_none(), "another hash is not served");
        c.put("i", "\"1\"", body(50));
        assert!(c.used() <= 1_000);
        assert!(!c.has("b"), "b was the oldest");
        assert!(c.has("a") && c.has("c") && c.has("i"));
        // The same key again replaces what it held.
        c.put("i", "\"2\"", body(50));
        assert_eq!(c.len(), 8);
        assert!(c.get("i", "\"1\"").is_none());
        c.put("e", "\"1\"", body(300));
        assert!(!c.has("e"), "more than a quarter is not kept");
        let mut none = Cache::new(0);
        none.put("a", "\"1\"", body(0));
        assert!(none.is_empty());
    }

    proptest! {
        /// Whatever the store does between requests, every answer with a body carries exactly the
        /// bytes of the version its ETag names, that version is the key's current one when the
        /// answer was made, and the cache stays within its bound.
        #[test]
        fn never_a_page_under_another_pages_tag(
            steps in proptest::collection::vec((0u8..6, 0u8..4, any::<bool>()), 1..80),
            cache in prop_oneof![Just(0u64), Just(200u64), Just(4096u64)],
        ) {
            let keys = ["index.html", "a.css", "img/b.png", "404.html"];
            let mut store = Store::default();
            let mut pages = Pages::new(settings(cache));
            for (what, k, flag) in steps {
                let key = keys[usize::from(k)];
                match what {
                    0 => { store.put(key, "text/html"); }
                    1 => { store.keys.remove(key); }
                    2 => {
                        if flag {
                            store.unavailable.push(key.to_owned());
                        } else {
                            store.unavailable.clear();
                        }
                    }
                    _ => {
                        let head = if flag {
                            format!("GET /{key} HTTP/1.1")
                        } else {
                            format!("GET /{key} HTTP/1.1\r\nIf-None-Match: \"v1\"")
                        };
                        let (a, _) = visit(&mut pages, &mut store, &head, 0);
                        if matches!(a.status, 200 | 404) && a.field("ETag").is_some() {
                            let tag = a.field("ETag").unwrap();
                            let v: u32 = tag.trim_matches('"').trim_start_matches('v').parse().unwrap();
                            let served = if a.status == 200 { key } else { "404.html" };
                            prop_assert_eq!(&a.body[..], &Store::bytes(served, v)[..]);
                            prop_assert_eq!(store.keys.get(served).map(|e| e.0), Some(v));
                        }
                        if a.status == 304 {
                            prop_assert_eq!(store.keys.get(key).map(|e| e.0), Some(1));
                        }
                        prop_assert!(pages.cache().used() <= cache);
                    }
                }
            }
        }
    }
}
