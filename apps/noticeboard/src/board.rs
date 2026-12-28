//! The noticeboard's rules: what a visitor's request asks of the store, and what the store's
//! answers make of it. No I/O: the rules are written against [`Env`], which carries an ask to
//! the store interface and back and keeps time; the glue (`component.rs`) is one `Env`, the tests
//! below are another.
//!
//! ```text
//!  GET /notes       ──list /<bucket>──▶ keys ──GET each note (8 at once)──▶ the board, as JSON
//!  PUT /notes/<id>  ──HEAD the key──▶ none ──PUT the note, waiting for safe──▶ safe: PUT the mark
//!                                                                         └─▶ stored: follow it
//!  a note followed  ──PUT it again, waiting for safe (30 s)──▶ … ──safe──▶ PUT the mark
//! ```
//!
//! # Keys
//!
//! In the bucket `<bucket>`: a note under `notes/<id>`, its bytes as [`crate::note`] writes
//! them; and once the store has answered `safe` to a write of it, an empty object under
//! `copied/<id>`, its **mark**. The id is the visitor's ([`is_id`]), so a note sent twice names
//! one key. Nothing else is written.
//!
//! # What the board says of a note
//!
//! - **Shown**, if the store gave its bytes now and they are a note. A note the index names but
//!   no box this one reaches can give (`503`, `x-bramble-unavailable`) is not shown: it is
//!   counted in `unavailable`. One the store did not give in time, or was too busy to, is
//!   counted in `unread`; bytes that are not a note, in `invalid`.
//! - **`copied`**: its mark is listed. The mark is written only after the store answered `safe`
//!   to a write of that note, so `copied: false` means exactly "the store has not yet said
//!   `safe` for this note": saved, not yet copied to a second box. The noticeboard never decides
//!   it otherwise.
//!
//! # Following a note
//!
//! A write the store answered `stored`, not `safe`, within [`WRITE_WAIT`] is **followed**: the
//! replica writes the same bytes to the same key again, asking the store to wait up to
//! [`FOLLOW_WAIT`] for `safe`, until it says `safe`; then it writes the mark. Writing the same
//! bytes again is the only way the store interface lets an app wait for `safe` once its first
//! wait is over; it is a new version of the key, and moves no bytes. Where the store answers at
//! once that too few boxes could hold the note (a mesh of one box), the replica waits as long
//! itself before it writes again. A box that joins meanwhile is given the note by the store; the
//! board learns of it at that next write. A view that finds a note without its mark, written more
//! than [`ORPHAN_AFTER`] ago, follows it too, so a note whose writer is gone is still marked once
//! it is safe. At most [`MAX_FOLLOW`] notes are followed at once by one replica.
//!
//! [`WRITE_WAIT`]: crate::limits::WRITE_WAIT
//! [`FOLLOW_WAIT`]: crate::limits::FOLLOW_WAIT
//! [`ORPHAN_AFTER`]: crate::limits::ORPHAN_AFTER
//! [`MAX_FOLLOW`]: crate::limits::MAX_FOLLOW

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::future::poll_fn;
use std::pin::Pin;
use std::task::Poll;

use crate::Settings;
use crate::http::{Answer, Request, StoreAnswer, read_listing};
use crate::limits::{
    FOLLOW_BACKOFF, FOLLOW_WAIT, MAX_BODY, MAX_FOLLOW, MAX_NOTES, MAX_STORE, ORPHAN_AFTER,
    RETRY_AFTER, STORE_TIME, WRITE_WAIT,
};
use crate::note::{self, Note, is_id};

/// The page a browser gets at `/`.
pub const PAGE: &str = include_str!("page.html");

/// One exchange the rules ask of the store interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreAsk {
    /// `GET`, `HEAD` or `PUT`.
    pub method: &'static str,
    /// The request target, from `/<bucket>`.
    pub path: String,
    /// Header fields to send.
    pub fields: Vec<(&'static str, String)>,
    /// The body of a `PUT`.
    pub body: Vec<u8>,
    /// How long the whole exchange may take, in ms.
    pub time: u64,
}

/// Why an exchange with the store gave no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Failed {
    /// No connection to it.
    Unreached,
    /// No whole answer in time, or one that could not be read.
    Late,
}

/// What the rules need from the world: the store interface, time to wait, and the wall clock.
pub trait Env {
    /// One exchange with the store interface.
    fn ask(&self, ask: StoreAsk) -> impl Future<Output = Result<StoreAnswer, Failed>>;
    /// Ready after `ms`.
    fn sleep(&self, ms: u64) -> impl Future<Output = ()>;
    /// The wall clock, in ms since the Unix epoch.
    fn wall_ms(&self) -> u64;
}

/// A note to follow until the store says it is safe: its id and its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Follow {
    /// The note's id.
    pub id: String,
    /// Its bytes, exactly as stored.
    pub bytes: Vec<u8>,
}

/// How following a note ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Followed {
    /// The store said `safe`, and the mark is written.
    Marked,
    /// The mark was there already: another replica wrote it.
    Found,
    /// The note is gone, or its key names other bytes now.
    Gone,
    /// The store refused the write (a `4xx`).
    Refused,
}

impl Followed {
    /// How it ended, as a word for the log.
    pub fn word(self) -> &'static str {
        match self {
            Followed::Marked => "marked",
            Followed::Found => "found",
            Followed::Gone => "gone",
            Followed::Refused => "refused",
        }
    }
}

/// The board of one replica: its settings, and the notes it follows.
pub struct Board {
    settings: Settings,
    following: RefCell<BTreeSet<String>>,
    to_follow: RefCell<Vec<Follow>>,
}

/// What the store was asked for a request, for its log line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trail {
    /// The store exchanges, in order: `list`, `get`, `head`, `put`, each with its status.
    pub asked: Vec<String>,
}

impl Trail {
    fn note(&mut self, what: &str, result: &Result<StoreAnswer, Failed>) {
        let outcome = match result {
            Ok(a) => match &a.ack {
                Some(ack) => format!("{what}:{}:{ack}", a.status),
                None => format!("{what}:{}", a.status),
            },
            Err(Failed::Unreached) => format!("{what}:unreached"),
            Err(Failed::Late) => format!("{what}:late"),
        };
        self.asked.push(outcome);
    }

    /// The trail as one word: the exchanges joined by `,`.
    pub fn word(&self) -> String {
        if self.asked.is_empty() {
            "-".to_owned()
        } else {
            self.asked.join(",")
        }
    }
}

impl Board {
    /// The board of a replica with these settings.
    pub fn new(settings: Settings) -> Board {
        Board {
            settings,
            following: RefCell::new(BTreeSet::new()),
            to_follow: RefCell::new(Vec::new()),
        }
    }

    /// The notes to start following now; each is followed by [`Board::follow`].
    pub fn take_follows(&self) -> Vec<Follow> {
        std::mem::take(&mut *self.to_follow.borrow_mut())
    }

    /// How many notes this replica follows now.
    pub fn following(&self) -> usize {
        self.following.borrow().len()
    }

    /// Follows `id` with `bytes`, unless it is followed already or [`MAX_FOLLOW`] are.
    fn queue_follow(&self, id: &str, bytes: &[u8]) {
        let mut following = self.following.borrow_mut();
        if following.contains(id) || following.len() >= MAX_FOLLOW {
            return;
        }
        following.insert(id.to_owned());
        self.to_follow.borrow_mut().push(Follow {
            id: id.to_owned(),
            bytes: bytes.to_vec(),
        });
    }

    fn key(&self, what: &str, id: &str) -> String {
        format!("/{}/{what}/{id}", self.settings.bucket)
    }

    fn fields(&self, mut fields: Vec<(&'static str, String)>) -> Vec<(&'static str, String)> {
        fields.push(("Cache-Control", "no-store".to_owned()));
        if let Some(i) = &self.settings.instance {
            fields.push(("x-instance", i.clone()));
        }
        fields
    }

    fn json(&self, status: u16, body: String, mut extra: Vec<(&'static str, String)>) -> Answer {
        let mut fields = vec![("Content-Type", "application/json".to_owned())];
        fields.append(&mut extra);
        Answer::new(status, self.fields(fields), body.into_bytes())
    }

    fn plain(&self, status: u16, why: &str) -> Answer {
        let mut a = Answer::text(status, why);
        if let Some(i) = &self.settings.instance {
            a.fields.push(("x-instance", i.clone()));
        }
        a
    }

    fn unavailable(&self, why: &str) -> Answer {
        let mut a = self.plain(503, why);
        a.fields.push(("Retry-After", RETRY_AFTER.to_string()));
        a
    }

    /// The answer to one request, whose body (at most [`MAX_BODY`] bytes) has been read.
    pub async fn answer<E: Env>(&self, env: &E, req: &Request, body: &[u8]) -> (Answer, Trail) {
        let mut trail = Trail::default();
        let path = req.path();
        let head = req.method == "HEAD";
        let answer = match (req.method.as_str(), path) {
            ("GET" | "HEAD", "/") => {
                let fields = vec![
                    ("Content-Type", "text/html; charset=utf-8".to_owned()),
                    ("X-Content-Type-Options", "nosniff".to_owned()),
                ];
                Answer::new(200, self.fields(fields), PAGE.as_bytes().to_vec())
            }
            ("GET" | "HEAD", "/notes") => self.view(env, &mut trail).await,
            (_, "/" | "/notes") => {
                let mut a = self.plain(405, "this path takes GET and HEAD");
                a.fields.push(("Allow", "GET, HEAD".to_owned()));
                a
            }
            ("PUT", p) if p.starts_with("/notes/") => {
                self.write(env, req, &p["/notes/".len()..], body, &mut trail)
                    .await
            }
            (_, p) if p.starts_with("/notes/") => {
                let mut a = self.plain(405, "a note is added with PUT");
                a.fields.push(("Allow", "PUT".to_owned()));
                a
            }
            _ => self.plain(404, "nothing here: the board is at / and /notes"),
        };
        let answer = if head { answer.without_body() } else { answer };
        (answer, trail)
    }

    /// The board: every note listed, read and shown as the store gives it now.
    async fn view<E: Env>(&self, env: &E, trail: &mut Trail) -> Answer {
        let list = StoreAsk {
            method: "GET",
            path: format!(
                "/{}?list-type=2&encoding-type=url&max-keys=1000",
                self.settings.bucket
            ),
            fields: Vec::new(),
            body: Vec::new(),
            time: STORE_TIME,
        };
        let listed = env.ask(list).await;
        trail.note("list", &listed);
        let listing = match &listed {
            Ok(a) if a.status == 200 => read_listing(&a.body),
            _ => None,
        };
        let Some(listing) = listing else {
            return self.unavailable("the store cannot list the board now");
        };
        let mut ids = Vec::new();
        let mut marked = BTreeSet::new();
        for key in &listing.keys {
            if let Some(id) = key.strip_prefix("notes/").filter(|id| is_id(id)) {
                ids.push(id.to_owned());
            } else if let Some(id) = key.strip_prefix("copied/").filter(|id| is_id(id)) {
                marked.insert(id.to_owned());
            }
        }
        let more = listing.truncated || ids.len() > MAX_NOTES;
        ids.truncate(MAX_NOTES);
        let asks: Vec<_> = ids
            .iter()
            .map(|id| {
                env.ask(StoreAsk {
                    method: "GET",
                    path: self.key("notes", id),
                    fields: Vec::new(),
                    body: Vec::new(),
                    time: STORE_TIME,
                })
            })
            .collect();
        let got = bounded(asks, MAX_STORE).await;
        let now = env.wall_ms();
        let (mut unavailable, mut unread, mut invalid) = (0u32, 0u32, 0u32);
        let mut shown = Vec::new();
        for (id, result) in ids.iter().zip(got) {
            trail.note("get", &result);
            match result {
                Ok(a) if a.status == 200 => match Note::decode(&a.body) {
                    Ok(n) => {
                        let copied = marked.contains(id);
                        if !copied && now.saturating_sub(n.at()) > ORPHAN_AFTER {
                            self.queue_follow(id, &a.body);
                        }
                        shown.push((n, id.clone(), copied));
                    }
                    Err(_) => invalid += 1,
                },
                // Deleted since the listing: not on the board.
                Ok(a) if a.status == 404 => {}
                Ok(a) if a.status == 503 && a.unavailable => unavailable += 1,
                _ => unread += 1,
            }
        }
        shown.sort_by(|a, b| (a.0.at(), &a.1).cmp(&(b.0.at(), &b.1)));
        let mut body = String::from("{\"board\":1,\"site\":");
        body.push_str(&json_opt(self.settings.site.as_deref()));
        body.push_str(",\"notes\":[");
        for (k, (n, id, copied)) in shown.iter().enumerate() {
            if k > 0 {
                body.push(',');
            }
            body.push_str(&note_json(id, n, *copied));
        }
        body.push_str(&format!(
            "],\"unavailable\":{unavailable},\"unread\":{unread},\"invalid\":{invalid},\"more\":{more}}}\n"
        ));
        self.json(200, body, Vec::new())
    }

    /// Adds the note `id` with the text in `body`.
    async fn write<E: Env>(
        &self,
        env: &E,
        req: &Request,
        id: &str,
        body: &[u8],
        trail: &mut Trail,
    ) -> Answer {
        if !is_id(id) {
            return self.plain(
                400,
                "not a note's id: 8 to 64 of a-z 0-9 -, not starting or ending with -",
            );
        }
        if !is_text_plain(req) {
            return self.plain(415, "a note is text/plain, in UTF-8");
        }
        if body.len() > MAX_BODY {
            return self.plain(413, "a note is at most 500 bytes");
        }
        let text = match note::text_from(body) {
            Ok(t) => t,
            Err(e) => return self.plain(400, &e.to_string()),
        };
        // Sent before? Then this is the same note again, or another under its id.
        let head = env.ask(self.ask("HEAD", self.key("notes", id))).await;
        trail.note("head", &head);
        match head {
            Ok(a) if a.status == 404 => {}
            Ok(a) if a.status == 200 => return self.again(env, id, &text, trail).await,
            _ => return self.unavailable("the store cannot take a note now"),
        }
        let note = match Note::new(env.wall_ms(), self.settings.site.as_deref(), &text) {
            Ok(n) => n,
            Err(e) => return self.plain(400, &e.to_string()),
        };
        let bytes = note.encode();
        let put = env
            .ask(StoreAsk {
                method: "PUT",
                path: self.key("notes", id),
                fields: put_fields(WRITE_WAIT),
                body: bytes.clone(),
                time: STORE_TIME,
            })
            .await;
        trail.note("put", &put);
        let safe = match &put {
            Ok(a) if a.status == 200 && a.ack.as_deref() == Some("safe") => true,
            Ok(a) if matches!(a.status, 200 | 202) => false,
            // The store did not take it, or it is not known whether it did: sending the note
            // again is safe, since it names the same key.
            _ => return self.unavailable("the store did not take the note"),
        };
        let copied = safe && self.mark(env, id, trail).await;
        if !copied {
            self.queue_follow(id, &bytes);
        }
        let ack = if safe { "safe" } else { "stored" };
        self.json(
            201,
            format!("{}\n", note_json(id, &note, copied)),
            vec![
                ("Location", format!("/notes/{id}")),
                ("x-bramble-ack", ack.to_owned()),
            ],
        )
    }

    /// A note sent again: answered with what is stored, if it says the same.
    async fn again<E: Env>(&self, env: &E, id: &str, text: &str, trail: &mut Trail) -> Answer {
        let got = env.ask(self.ask("GET", self.key("notes", id))).await;
        trail.note("get", &got);
        let stored = match &got {
            Ok(a) if a.status == 200 => Note::decode(&a.body).ok().map(|n| (n, a.body.clone())),
            Ok(a) if a.status == 503 && a.unavailable => {
                return self.unavailable("a note with this id exists, and cannot be read now");
            }
            _ => return self.unavailable("the store cannot take a note now"),
        };
        let Some((note, bytes)) = stored.filter(|(n, _)| n.text() == text) else {
            return self.plain(409, "another note has this id");
        };
        let mark = env.ask(self.ask("HEAD", self.key("copied", id))).await;
        trail.note("head", &mark);
        let copied = matches!(&mark, Ok(a) if a.status == 200);
        if !copied {
            self.queue_follow(id, &bytes);
        }
        let ack = if copied { "safe" } else { "stored" };
        self.json(
            200,
            format!("{}\n", note_json(id, &note, copied)),
            vec![("x-bramble-ack", ack.to_owned())],
        )
    }

    fn ask(&self, method: &'static str, path: String) -> StoreAsk {
        StoreAsk {
            method,
            path,
            fields: Vec::new(),
            body: Vec::new(),
            time: STORE_TIME,
        }
    }

    /// Writes `id`'s mark: the store said `safe`. True once it is stored.
    async fn mark<E: Env>(&self, env: &E, id: &str, trail: &mut Trail) -> bool {
        let put = env
            .ask(StoreAsk {
                method: "PUT",
                path: self.key("copied", id),
                fields: Vec::new(),
                body: Vec::new(),
                time: STORE_TIME,
            })
            .await;
        trail.note("mark", &put);
        matches!(&put, Ok(a) if matches!(a.status, 200 | 202))
    }

    /// Follows a note until the store says `safe` and its mark is written, or it is gone.
    pub async fn follow<E: Env>(&self, env: &E, f: Follow) -> (Followed, Trail) {
        let mut trail = Trail::default();
        let end = loop {
            let mark = env.ask(self.ask("HEAD", self.key("copied", &f.id))).await;
            trail.note("head", &mark);
            if matches!(&mark, Ok(a) if a.status == 200) {
                break Followed::Found;
            }
            let held = env.ask(self.ask("HEAD", self.key("notes", &f.id))).await;
            trail.note("head", &held);
            match &held {
                Ok(a) if a.status == 404 => break Followed::Gone,
                Ok(a) if a.status == 200 => {
                    let hash = sha256_hex(&f.bytes);
                    if a.etag.as_deref().map(|e| e.trim_matches('"')) != Some(hash.as_str()) {
                        break Followed::Gone;
                    }
                }
                _ => {
                    env.sleep(FOLLOW_BACKOFF).await;
                    continue;
                }
            }
            let put = env
                .ask(StoreAsk {
                    method: "PUT",
                    path: self.key("notes", &f.id),
                    fields: put_fields(FOLLOW_WAIT),
                    body: f.bytes.clone(),
                    time: FOLLOW_WAIT + STORE_TIME,
                })
                .await;
            trail.note("put", &put);
            match &put {
                Ok(a) if a.status == 200 && a.ack.as_deref() == Some("safe") => {
                    if self.mark(env, &f.id, &mut trail).await {
                        break Followed::Marked;
                    }
                    env.sleep(FOLLOW_BACKOFF).await;
                }
                // It did not wait, since no box could take a copy: one may join.
                Ok(a) if a.status == 202 && a.short => env.sleep(FOLLOW_WAIT).await,
                // It waited, and it is not safe yet: ask again at once.
                Ok(a) if a.status == 202 => {}
                Ok(a) if (400..500).contains(&a.status) => break Followed::Refused,
                _ => env.sleep(FOLLOW_BACKOFF).await,
            }
        };
        self.following.borrow_mut().remove(&f.id);
        (end, trail)
    }
}

/// The fields of a note's `PUT`: its type, and a wait for `safe` of `ms`.
fn put_fields(ms: u64) -> Vec<(&'static str, String)> {
    vec![
        ("Content-Type", note::CONTENT_TYPE.to_owned()),
        ("x-bramble-wait", "safe".to_owned()),
        ("x-bramble-wait-ms", ms.to_string()),
    ]
}

/// Whether the request's `Content-Type` is absent, or `text/plain` with no charset or UTF-8.
fn is_text_plain(req: &Request) -> bool {
    let mut types = req.all("content-type");
    let Some(v) = types.next() else {
        return true;
    };
    if types.next().is_some() {
        return false;
    }
    let Ok(v) = std::str::from_utf8(v) else {
        return false;
    };
    let mut parts = v.split(';');
    if !parts
        .next()
        .is_some_and(|t| t.trim().eq_ignore_ascii_case("text/plain"))
    {
        return false;
    }
    parts.all(|p| match p.split_once('=') {
        Some((name, value)) if name.trim().eq_ignore_ascii_case("charset") => {
            value.trim().trim_matches('"').eq_ignore_ascii_case("utf-8")
        }
        _ => true,
    })
}

/// One note as the board's JSON writes it.
fn note_json(id: &str, n: &Note, copied: bool) -> String {
    format!(
        "{{\"id\":{},\"text\":{},\"site\":{},\"at\":{},\"copied\":{copied}}}",
        json_str(id),
        json_str(n.text()),
        json_opt(n.site()),
        n.at()
    )
}

fn json_opt(s: Option<&str>) -> String {
    s.map_or_else(|| "null".to_owned(), json_str)
}

/// `s` as a JSON string: `"` and `\` escaped, every control character as `\uXXXX` (a note's
/// line feed as `\n`).
fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if c.is_control() || c == '\u{2028}' || c == '\u{2029}' => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Runs `futures` at most `limit` at a time and gives their outputs in their order.
async fn bounded<F: Future>(futures: Vec<F>, limit: usize) -> Vec<F::Output> {
    let mut waiting: Vec<Option<Pin<Box<F>>>> =
        futures.into_iter().map(|f| Some(Box::pin(f))).collect();
    let mut outputs: Vec<Option<F::Output>> = waiting.iter().map(|_| None).collect();
    poll_fn(|cx| {
        let mut running = 0;
        for (slot, out) in waiting.iter_mut().zip(outputs.iter_mut()) {
            if running >= limit.max(1) {
                break;
            }
            if let Some(f) = slot {
                if let Poll::Ready(v) = f.as_mut().poll(cx) {
                    *out = Some(v);
                    *slot = None;
                } else {
                    running += 1;
                }
            }
        }
        if waiting.iter().all(Option::is_none) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    outputs.into_iter().flatten().collect()
}

/// SHA-256 of `bytes`, in lower-case hex: what the store's `ETag` names.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests;
