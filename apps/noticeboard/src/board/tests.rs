//! The rules against a store kept in memory, which answers as the store interface does and can
//! be told to answer `stored` instead of `safe`, to lose an object's bytes, or to be away.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::pin::pin;
use std::task::{Context, Waker};

use proptest::prelude::*;

use super::*;
use crate::http::{Head, read_head};

/// Runs a future that never waits on anything outside it to its end.
fn block_on<F: Future>(f: F) -> F::Output {
    let mut f = pin!(f);
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..1_000_000 {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
    panic!("the future never finished")
}

/// The store, in memory.
#[derive(Default)]
struct Fake {
    /// Key (without the bucket) to bytes.
    objects: RefCell<BTreeMap<String, Vec<u8>>>,
    /// Keys the index names whose bytes no box can give.
    lost: RefCell<BTreeSet<String>>,
    /// Puts of a note answered `stored` before one is `safe`.
    stored_first: Cell<u32>,
    /// The store's box is alone until then, by `wall`: a put is answered at once, stored and short.
    alone_until: Cell<u64>,
    /// The store cannot be reached.
    away: Cell<bool>,
    /// Notes the store has answered `safe` for.
    said_safe: RefCell<BTreeSet<String>>,
    /// Marks written without a `safe` before them.
    false_marks: RefCell<Vec<String>>,
    asks: RefCell<Vec<String>>,
    wall: Cell<u64>,
    slept: Cell<u64>,
}

fn answer(status: u16, body: Vec<u8>) -> Result<StoreAnswer, Failed> {
    Ok(StoreAnswer {
        status,
        etag: None,
        ack: None,
        short: false,
        unavailable: false,
        body,
    })
}

impl Env for Fake {
    async fn ask(&self, ask: StoreAsk) -> Result<StoreAnswer, Failed> {
        self.asks
            .borrow_mut()
            .push(format!("{} {}", ask.method, ask.path));
        if self.away.get() {
            return Err(Failed::Unreached);
        }
        if let Some(query) = ask.path.strip_prefix("/board?") {
            assert!(query.contains("list-type=2"));
            let mut xml = String::from("<ListBucketResult><IsTruncated>false</IsTruncated>");
            for key in self.objects.borrow().keys() {
                xml.push_str(&format!("<Contents><Key>{key}</Key></Contents>"));
            }
            xml.push_str("</ListBucketResult>");
            return answer(200, xml.into_bytes());
        }
        let key = ask.path.strip_prefix("/board/").expect("in the bucket");
        let held = self.objects.borrow().get(key).cloned();
        match ask.method {
            "HEAD" => match held {
                None => answer(404, Vec::new()),
                Some(b) => {
                    let mut a = answer(200, Vec::new())?;
                    a.etag = Some(format!("\"{}\"", sha256_hex(&b)));
                    Ok(a)
                }
            },
            "GET" => match held {
                None => answer(404, Vec::new()),
                Some(_) if self.lost.borrow().contains(key) => {
                    let mut a = answer(503, Vec::new())?;
                    a.unavailable = true;
                    Ok(a)
                }
                Some(b) => answer(200, b),
            },
            "PUT" => {
                self.objects
                    .borrow_mut()
                    .insert(key.to_owned(), ask.body.clone());
                if let Some(id) = key.strip_prefix("copied/") {
                    if !self.said_safe.borrow().contains(id) {
                        self.false_marks.borrow_mut().push(id.to_owned());
                    }
                    return answer(200, Vec::new());
                }
                let waits = ask
                    .fields
                    .iter()
                    .any(|(n, v)| *n == "x-bramble-wait" && v == "safe");
                assert!(waits, "a note is always written waiting for safe");
                let mut a = answer(200, Vec::new())?;
                if self.stored_first.get() > 0 {
                    self.stored_first.set(self.stored_first.get() - 1);
                    a.status = 202;
                    a.ack = Some("stored".to_owned());
                } else if self.wall.get() < self.alone_until.get() {
                    a.status = 202;
                    a.ack = Some("stored".to_owned());
                    a.short = true;
                } else {
                    let id = key.strip_prefix("notes/").unwrap_or(key);
                    self.said_safe.borrow_mut().insert(id.to_owned());
                    a.ack = Some("safe".to_owned());
                }
                Ok(a)
            }
            m => panic!("the rules never ask {m}"),
        }
    }

    async fn sleep(&self, ms: u64) {
        self.slept.set(self.slept.get() + ms);
        self.wall.set(self.wall.get() + ms);
        // Time passes between polls: a follow that waits gives the caller its turn.
        let mut once = false;
        poll_fn(|_| {
            if once {
                Poll::Ready(())
            } else {
                once = true;
                Poll::Pending
            }
        })
        .await;
    }

    fn wall_ms(&self) -> u64 {
        self.wall.get()
    }
}

fn settings(site: Option<&str>) -> Settings {
    let mut pairs = vec![
        (
            "app.bramble.store".to_owned(),
            "[fd00:1a::1]:8080".to_owned(),
        ),
        ("app.bramble.replica".to_owned(), "board-1-0".to_owned()),
    ];
    if let Some(s) = site {
        pairs.push(("app.bramble.site".to_owned(), s.to_owned()));
    }
    Settings::from_config(pairs).unwrap()
}

fn request(method: &str, target: &str, fields: &[(&str, &str)]) -> Request {
    Request {
        method: method.to_owned(),
        target: target.to_owned(),
        minor: 1,
        fields: fields
            .iter()
            .map(|(n, v)| ((*n).to_owned(), v.as_bytes().to_vec()))
            .collect(),
    }
}

fn put(board: &Board, env: &Fake, id: &str, text: &str) -> Answer {
    let r = request(
        "PUT",
        &format!("/notes/{id}"),
        &[("content-type", "text/plain")],
    );
    block_on(board.answer(env, &r, text.as_bytes())).0
}

fn view(board: &Board, env: &Fake) -> (u16, String) {
    let (a, _) = block_on(board.answer(env, &request("GET", "/notes", &[]), b""));
    (a.status, String::from_utf8(a.body).unwrap())
}

/// Runs every follow the board has queued to its end.
fn follow_all(board: &Board, env: &Fake) -> Vec<Followed> {
    board
        .take_follows()
        .into_iter()
        .map(|f| block_on(board.follow(env, f)).0)
        .collect()
}

const A: &str = "aaaaaaaa-0001";
const B: &str = "bbbbbbbb-0002";

#[test]
fn a_note_added_safe_is_copied_at_once() {
    let (board, env) = (Board::new(settings(Some("home"))), Fake::default());
    env.wall.set(1_767_225_600_000);
    let a = put(&board, &env, A, "  Milk\r\nbread ");
    assert_eq!(a.status, 201);
    assert_eq!(a.field("x-bramble-ack"), Some("safe"));
    assert_eq!(
        String::from_utf8(a.body).unwrap(),
        format!(
            "{{\"id\":\"{A}\",\"text\":\"Milk\\nbread\",\"site\":\"home\",\"at\":1767225600000,\"copied\":true}}\n"
        )
    );
    assert_eq!(
        env.asks.borrow().as_slice(),
        [
            format!("HEAD /board/notes/{A}"),
            format!("PUT /board/notes/{A}"),
            format!("PUT /board/copied/{A}"),
        ]
    );
    assert!(board.take_follows().is_empty());
    let (status, body) = view(&board, &env);
    assert_eq!(status, 200);
    assert_eq!(
        body,
        format!(
            "{{\"board\":1,\"site\":\"home\",\"notes\":[{{\"id\":\"{A}\",\"text\":\"Milk\\nbread\",\
             \"site\":\"home\",\"at\":1767225600000,\"copied\":true}}],\"unavailable\":0,\
             \"unread\":0,\"invalid\":0,\"more\":false}}\n"
        )
    );
}

#[test]
fn a_note_only_stored_is_shown_not_yet_copied_until_the_store_says_safe() {
    let (board, env) = (Board::new(settings(Some("cabin"))), Fake::default());
    env.stored_first.set(3);
    let a = put(&board, &env, A, "At the cabin");
    assert_eq!((a.status, a.field("x-bramble-ack")), (201, Some("stored")));
    assert!(
        String::from_utf8(a.body)
            .unwrap()
            .contains("\"copied\":false")
    );
    assert!(view(&board, &env).1.contains("\"copied\":false"));
    assert_eq!(board.following(), 1);
    // Followed: written again twice more answered `stored`, then `safe`, then the mark.
    assert_eq!(follow_all(&board, &env), vec![Followed::Marked]);
    assert_eq!(board.following(), 0);
    let puts = env
        .asks
        .borrow()
        .iter()
        .filter(|a| a.starts_with(&format!("PUT /board/notes/{A}")))
        .count();
    assert_eq!(puts, 4, "the first write and three of the follow's");
    assert!(view(&board, &env).1.contains("\"copied\":true"));
    assert!(env.false_marks.borrow().is_empty());
}

/// On a box alone the store does not wait, so the follow does: as many writes as if it had. When a
/// second box joins in the middle of a wait, the store gives it the note by itself
/// (`bramble-node`'s `a_box_alone_answers_a_put_that_waits_at_once`), and the board learns of it
/// when that wait is over: the note is then shown as copied.
#[test]
fn a_note_on_a_box_alone_is_shown_copied_within_one_wait_of_a_second_box_joining() {
    let (board, env) = (Board::new(settings(None)), Fake::default());
    let joins = 2 * FOLLOW_WAIT + FOLLOW_WAIT / 3;
    env.alone_until.set(joins);
    let a = put(&board, &env, A, "Alone");
    assert_eq!((a.status, a.field("x-bramble-ack")), (201, Some("stored")));
    assert_eq!(env.slept.get(), 0, "the visitor is answered at once");
    assert!(view(&board, &env).1.contains("\"copied\":false"));
    assert_eq!(follow_all(&board, &env), vec![Followed::Marked]);
    assert!(view(&board, &env).1.contains("\"copied\":true"));
    assert_eq!(env.slept.get(), 3 * FOLLOW_WAIT);
    assert!(
        env.wall.get() - joins < FOLLOW_WAIT,
        "learned within a wait"
    );
    let writes = env.asks.borrow();
    let writes = writes.iter().filter(|a| a.starts_with("PUT /board/notes/"));
    assert_eq!(writes.count(), 1 + 4, "one a wait");
    assert!(env.false_marks.borrow().is_empty());
}

#[test]
fn a_note_sent_again_is_the_same_note_and_another_under_its_id_a_conflict() {
    let (board, env) = (Board::new(settings(None)), Fake::default());
    env.wall.set(5);
    assert_eq!(put(&board, &env, A, "hello").status, 201);
    env.wall.set(9);
    let again = put(&board, &env, A, "hello");
    assert_eq!(again.status, 200);
    let body = String::from_utf8(again.body).unwrap();
    assert!(body.contains("\"at\":5,\"copied\":true"), "{body}");
    assert_eq!(put(&board, &env, A, "goodbye").status, 409);
    let notes = env
        .objects
        .borrow()
        .keys()
        .filter(|k| k.starts_with("notes/"))
        .count();
    assert_eq!(notes, 1);
}

#[test]
fn a_note_the_mesh_cannot_give_is_not_shown() {
    let (board, env) = (Board::new(settings(None)), Fake::default());
    env.stored_first.set(1);
    put(&board, &env, A, "only here");
    put(&board, &env, B, "safe");
    board.take_follows();
    env.lost.borrow_mut().insert(format!("notes/{A}"));
    let (status, body) = view(&board, &env);
    assert_eq!(status, 200);
    assert!(!body.contains("only here"), "{body}");
    assert!(body.contains("\"text\":\"safe\""));
    assert!(body.contains("\"unavailable\":1,"), "{body}");
}

/// A request and the status it gets: method, target, fields, body, status.
type Case<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)], &'a [u8], u16);

#[test]
fn what_is_refused_before_the_store_is_asked() {
    let (board, env) = (Board::new(settings(None)), Fake::default());
    let cases: [Case; 9] = [
        ("PUT", "/notes/short", &[], b"x", 400),
        ("PUT", "/notes/UPPER-CASE-1", &[], b"x", 400),
        (
            "PUT",
            &format!("/notes/{A}"),
            &[("content-type", "text/html")],
            b"x",
            415,
        ),
        (
            "PUT",
            &format!("/notes/{A}"),
            &[("content-type", "text/plain; charset=latin1")],
            b"x",
            415,
        ),
        ("PUT", &format!("/notes/{A}"), &[], b"   ", 400),
        ("PUT", &format!("/notes/{A}"), &[], &[b'x'; 501], 400),
        ("GET", &format!("/notes/{A}"), &[], b"", 405),
        ("POST", "/notes", &[], b"x", 405),
        ("GET", "/elsewhere", &[], b"", 404),
    ];
    for (method, target, fields, body, status) in cases {
        let (a, _) = block_on(board.answer(&env, &request(method, target, fields), body));
        assert_eq!(a.status, status, "{method} {target}");
    }
    assert!(env.asks.borrow().is_empty());
    let (page, _) = block_on(board.answer(&env, &request("GET", "/", &[]), b""));
    assert_eq!(page.field("content-type"), Some("text/html; charset=utf-8"));
    let (head, _) = block_on(board.answer(&env, &request("HEAD", "/", &[]), b""));
    assert!(head.body.is_empty());
    assert_eq!(head.length, PAGE.len() as u64);
}

#[test]
fn a_store_away_is_a_503_and_a_follow_waits_for_it() {
    let (board, env) = (Board::new(settings(None)), Fake::default());
    env.away.set(true);
    let a = put(&board, &env, A, "hello");
    assert_eq!((a.status, a.field("retry-after")), (503, Some("2")));
    assert_eq!(view(&board, &env).0, 503);
    env.away.set(false);
    env.stored_first.set(1);
    assert_eq!(put(&board, &env, A, "hello").status, 201);
    let mut follows = board.take_follows();
    assert_eq!(follows.len(), 1);
    // The store goes away while the note is followed: the follow waits and asks again.
    env.away.set(true);
    let f = follows.pop().unwrap();
    let mut fut = pin!(board.follow(&env, f));
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..3 {
        assert!(fut.as_mut().poll(&mut cx).is_pending() || env.slept.get() > 0);
    }
    env.away.set(false);
    let (end, _) = block_on(fut);
    assert_eq!(end, Followed::Marked);
    assert!(env.slept.get() >= FOLLOW_BACKOFF);
}

#[test]
fn a_view_follows_an_orphaned_note_and_a_mark_found_ends_a_follow() {
    let (board, env) = (Board::new(settings(None)), Fake::default());
    env.stored_first.set(1);
    put(&board, &env, A, "left behind");
    // Its writer is gone: its follow is dropped. A minute later another replica's view finds it.
    board.take_follows();
    board.following.borrow_mut().clear();
    let other = Board::new(settings(None));
    view(&other, &env);
    assert!(other.take_follows().is_empty(), "too young to be an orphan");
    env.wall.set(ORPHAN_AFTER + 1);
    view(&other, &env);
    let follows = other.take_follows();
    assert_eq!(follows.len(), 1);
    // Meanwhile a third replica marked it.
    env.said_safe.borrow_mut().insert(A.to_owned());
    env.objects
        .borrow_mut()
        .insert(format!("copied/{A}"), Vec::new());
    let (end, _) = block_on(other.follow(&env, follows[0].clone()));
    assert_eq!(end, Followed::Found);
}

#[test]
fn a_view_counts_what_it_cannot_read() {
    let (board, env) = (Board::new(settings(None)), Fake::default());
    put(&board, &env, A, "fine");
    env.objects
        .borrow_mut()
        .insert(format!("notes/{B}"), b"not a note".to_vec());
    env.objects
        .borrow_mut()
        .insert("other/thing".to_owned(), b"x".to_vec());
    let body = view(&board, &env).1;
    assert!(body.contains("\"invalid\":1,"), "{body}");
    assert!(body.contains("\"text\":\"fine\""));
}

/// What one step of the property below does.
#[derive(Clone, Debug)]
enum Step {
    Add(u8, u8),
    Stored(u8),
    Lose(u8),
    View,
    Follow,
    Away(bool),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (0u8..4, 0u8..3).prop_map(|(i, t)| Step::Add(i, t)),
        (0u8..4).prop_map(Step::Stored),
        (0u8..4).prop_map(Step::Lose),
        Just(Step::View),
        Just(Step::Follow),
        any::<bool>().prop_map(Step::Away),
    ]
}

proptest! {
    /// Whatever the store answers, and in whatever order notes are added, viewed and followed:
    /// a note is shown copied only if the store said `safe` for it, no note the store cannot
    /// give is shown, and each id is one note.
    #[test]
    fn copied_is_only_ever_the_stores_word(steps in prop::collection::vec(step(), 1..40)) {
        let (board, env) = (Board::new(settings(Some("home"))), Fake::default());
        let ids = ["note-0000", "note-0001", "note-0002", "note-0003"];
        for s in steps {
            env.wall.set(env.wall.get() + 1_000);
            match s {
                Step::Add(i, t) => {
                    let a = put(&board, &env, ids[usize::from(i)], &format!("text {t}"));
                    prop_assert!(matches!(a.status, 200 | 201 | 409 | 503), "{}", a.status);
                }
                Step::Stored(n) => env.stored_first.set(u32::from(n)),
                Step::Lose(i) => {
                    env.lost.borrow_mut().insert(format!("notes/{}", ids[usize::from(i)]));
                }
                Step::View => {
                    let (status, body) = view(&board, &env);
                    if status != 200 {
                        continue;
                    }
                    for id in ids {
                        let shown = body.contains(&format!("\"id\":\"{id}\""));
                        let lost = env.lost.borrow().contains(&format!("notes/{id}"));
                        prop_assert!(!(shown && lost), "{id} shown though lost");
                        let copied = body.contains(&format!("\"id\":\"{id}\",\"text\""))
                            && body.split(&format!("\"id\":\"{id}\"")).nth(1)
                                .is_some_and(|rest| rest.split('}').next()
                                    .is_some_and(|n| n.contains("\"copied\":true")));
                        if copied {
                            prop_assert!(env.said_safe.borrow().contains(id));
                        }
                    }
                }
                Step::Follow => {
                    if !env.away.get() {
                        follow_all(&board, &env);
                    }
                }
                Step::Away(a) => env.away.set(a),
            }
            prop_assert!(env.false_marks.borrow().is_empty());
        }
    }

    /// No request makes the rules panic, and every answer is one the noticeboard gives.
    #[test]
    fn no_request_panics(head in prop::collection::vec(any::<u8>(), 0..200),
                         target in "/[a-z0-9/%?.-]{0,80}",
                         body in prop::collection::vec(any::<u8>(), 0..600)) {
        let (board, env) = (Board::new(settings(None)), Fake::default());
        if let Head::Complete(r, _) = read_head(&head) {
            let (a, _) = block_on(board.answer(&env, &r, &body));
            prop_assert!(a.status >= 200);
        }
        for method in ["GET", "PUT", "HEAD", "DELETE"] {
            let (a, _) = block_on(board.answer(&env, &request(method, &target, &[]), &body));
            prop_assert!(matches!(a.status, 200 | 201 | 400 | 404 | 405 | 409 | 413 | 415 | 503));
        }
    }
}
