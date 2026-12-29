//! The glue: `bramble:tty` over sockets. Compiled for wasm only.
//!
//! What the view says by plain calls (a size, a link, a sound that begins) is put into [`Link`]; tasks that the first `join`
//! begins do what is to be done of it, for as long as the terminal is there.

// The bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

mod bindings {
    #![allow(missing_docs, unreachable_pub)]
    wit_bindgen::generate!({ world: "reaches", path: "../../wit/tty", generate_all });
    use super::Far;
    export!(Far);
}

use crate::{LISTENS, Link, PIECE, TENTH, request};
use bindings::bramble::tty::around::{self, Word};
use bindings::exports::bramble::tty::hearing;
use bindings::exports::bramble::tty::program::{Guest, Size};
use bramble_http_wire::{Answer, Asked, answer};
use std::cell::{Cell, RefCell};
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::task::{Poll, Waker};
use wasip3::clocks::monotonic_clock::wait_for;
use wasip3::sockets::types::{IpAddressFamily, IpSocketAddress, Ipv4SocketAddress, TcpSocket};
use wit_bindgen::rt::async_support::{StreamReader, StreamWriter};
use wit_bindgen::{StreamResult, spawn_local};

/// How long until a program that did not answer is asked again, in nanoseconds, and until keys that did not arrive go again.
const AGAIN: u64 = 1_000_000_000;
const SOON: u64 = 300_000_000;
/// How often a program that listens hears that somebody is there, though nothing is said.
const SIGN: u64 = 1_000_000_000;
/// So much of what a host says for itself is passed on.
const WORDS: usize = 500;

struct Far;

thread_local! {
    static LINK: RefCell<Link> = RefCell::default();
    /// What is said, from when the view gives it until it is taken up.
    static SOUND: Cell<Option<StreamReader<i16>>> = const { Cell::new(None) };
    static BEGUN: Cell<bool> = const { Cell::new(false) };
    /// Who waits for anything of it to change.
    static WAKES: RefCell<Vec<Waker>> = const { RefCell::new(Vec::new()) };
}

/// Changes something that a task may wait for.
fn change<T>(does: impl FnOnce(&mut Link) -> T) -> T {
    let done = LINK.with_borrow_mut(does);
    WAKES.take().into_iter().for_each(Waker::wake);
    done
}

/// Waits until there is something of it.
async fn until<T>(mut has: impl FnMut(&mut Link) -> Option<T>) -> T {
    poll_fn(|cx| match LINK.with_borrow_mut(&mut has) {
        Some(has) => Poll::Ready(has),
        None => {
            WAKES.with_borrow_mut(|wakes| {
                if !wakes.iter().any(|one| one.will_wake(cx.waker())) {
                    wakes.push(cx.waker().clone());
                }
            });
            Poll::Pending
        }
    })
    .await
}

/// Waits for whichever is first; the other goes.
async fn first<T>(one: impl Future<Output = T>, other: impl Future<Output = T>) -> T {
    let (mut one, mut other) = (pin!(one), pin!(other));
    poll_fn(|cx| match one.as_mut().poll(cx) {
        Poll::Ready(is) => Poll::Ready(is),
        Poll::Pending => other.as_mut().poll(cx),
    })
    .await
}

// ---- requests ----

/// A connection on which a request went.
struct Asks {
    says: StreamReader<u8>,
    /// They stand as long as the answer comes: a host may take their end for ours.
    _to: StreamWriter<u8>,
    _socket: TcpSocket,
    /// What came of the answer.
    read: Vec<u8>,
}

impl Asks {
    /// Asks the program's host, wherever that is now.
    async fn new(method: &str, path: &str, body: &[u8]) -> Option<Self> {
        let place = around::at()?;
        let socket = TcpSocket::create(IpAddressFamily::Ipv4).ok()?;
        let at = Ipv4SocketAddress {
            port: place.port,
            address: (127, 0, 0, 1),
        };
        socket.connect(IpSocketAddress::Ipv4(at)).await.ok()?;
        let (mut to, sent) = wasip3::wit_stream::new();
        let _sent = socket.send(sent);
        let (says, _got) = socket.receive();
        let asks = request(method, &place.host, place.key.as_deref(), path, body);
        to.write_all(asks).await.is_empty().then_some(Self {
            says,
            _to: to,
            _socket: socket,
            read: Vec::new(),
        })
    }

    /// Reads on until the answer is there, as far as `asked` says that one goes. What is left of `read` came after it.
    async fn answer(&mut self, asked: Asked) -> Option<Answer> {
        loop {
            let (result, bytes) = self.says.read(Vec::with_capacity(PIECE)).await;
            self.read.extend_from_slice(&bytes);
            let ended = !matches!(result, StreamResult::Complete(_));
            match answer(&self.read, ended, asked) {
                Ok(Some((answer, end))) => {
                    self.read.drain(..end);
                    return Some(answer);
                }
                Ok(None) if !ended => {}
                _ => return None,
            }
        }
    }
}

/// One request and its answer; none if nobody answers.
async fn ask(method: &str, path: &str, body: &[u8]) -> Option<Answer> {
    Asks::new(method, path, body)
        .await?
        .answer(Asked::Request)
        .await
}

async fn post(path: &str, body: &[u8]) -> bool {
    let answer = ask("POST", path, body).await;
    answer.is_some_and(|answer| (200..300).contains(&answer.status))
}

// ---- the program ----

impl Guest for Far {
    async fn join(size: Size, typed: StreamReader<u8>) -> Result<StreamReader<u8>, String> {
        change(|link| link.resize(size.columns, size.rows));
        if !BEGUN.replace(true) {
            spawn_local(keys());
            spawn_local(sizes());
            spawn_local(sounds());
        }
        spawn_local(passes(typed));
        let screen = loop {
            let words = match screen().await {
                Ok(screen) => break screen,
                Err(words) => words,
            };
            around::say(&Word::Joins(words));
            wait_for(AGAIN).await;
        };
        change(Link::joins);
        around::say(&Word::Joined);
        let (says, reads) = bindings::wit_stream::new();
        spawn_local(shows(screen, says));
        Ok(reads)
    }

    fn resize(size: Size) {
        change(|link| link.resize(size.columns, size.rows));
    }

    fn told(number: u16, text: String) {
        if number == LISTENS {
            change(|link| link.told(number, &text));
        }
        around::say(&Word::Told((number, text)));
    }

    fn follow(address: String) {
        around::say(&Word::Follow(address));
    }
}

/// What the program writes, from now on; or why there is none. Whoever stands before the program may know.
async fn screen() -> Result<Asks, String> {
    let nobody = || "Connecting".to_owned();
    let mut asks = Asks::new("GET", "/screen", &[]).await.ok_or_else(nobody)?;
    // Its head alone, as before a tunnel: what comes after it does not end.
    let answer = asks.answer(Asked::Tunnel).await.ok_or_else(nobody)?;
    if (200..300).contains(&answer.status) {
        return Ok(asks);
    }
    let words = words(&answer.body);
    Err(if words.is_empty() { nobody() } else { words })
}

/// What a host says for itself, and no more than is to be read at a glance.
fn words(body: &[u8]) -> String {
    let body = String::from_utf8_lossy(body);
    body.trim().chars().take(WORDS).collect()
}

async fn shows(mut screen: Asks, mut says: StreamWriter<u8>) {
    let mut piece = std::mem::take(&mut screen.read);
    loop {
        if !piece.is_empty() {
            piece = says.write_all(piece).await;
            if !piece.is_empty() {
                break;
            }
        }
        piece.reserve(PIECE);
        let (result, read) = screen.says.read(piece).await;
        piece = read;
        if !matches!(result, StreamResult::Complete(_)) {
            // What came with the end is of it.
            says.write_all(piece).await;
            break;
        }
    }
    // Before the view sees the end, and joins it anew.
    change(Link::loses);
}

async fn passes(mut typed: StreamReader<u8>) {
    let mut piece = Vec::with_capacity(256);
    loop {
        let (result, read) = typed.read(piece).await;
        if !read.is_empty() {
            change(|link| link.types(&read));
        }
        if !matches!(result, StreamResult::Complete(_)) {
            return;
        }
        piece = read;
        piece.clear();
    }
}

async fn keys() {
    loop {
        let keys = until(Link::keys).await;
        if !post("/keys", &keys).await {
            change(|link| link.puts_back(keys));
            wait_for(SOON).await;
        }
    }
}

async fn sizes() {
    loop {
        let (columns, rows) = until(Link::says_size).await;
        if !post("/size", format!("{columns} {rows}").as_bytes()).await {
            change(Link::misses_size);
            wait_for(SOON).await;
        }
    }
}

// ---- what it hears ----

impl hearing::Guest for Far {
    async fn offered() -> bool {
        loop {
            until(|link| link.is_joined().then_some(())).await;
            match ask("GET", "/hears", &[]).await {
                // Whoever stands before the program did not reach it: it has not said.
                Some(answer) if answer.status >= 500 => wait_for(AGAIN).await,
                Some(answer) => {
                    let can = (200..300).contains(&answer.status);
                    if can {
                        around::say(&Word::Hears(words(&answer.body)));
                    }
                    return can;
                }
                None => wait_for(AGAIN).await,
            }
        }
    }

    async fn wanted() {
        until(|link| link.is_wanted().then_some(())).await;
    }

    fn hear(sound: StreamReader<i16>) {
        SOUND.set(Some(sound));
        change(|_| ());
    }
}

async fn sounds() {
    loop {
        let sound = until(|_| SOUND.take()).await;
        // A program that listened and does no more hears nothing: its stream ends here.
        if let Some(count) = LINK.with_borrow(Link::listens) {
            speaks(count, sound).await;
        }
    }
}

/// Passes on what is said, for as long as the program of this number listens.
async fn speaks(count: u32, mut sound: StreamReader<i16>) {
    let said = RefCell::new(Vec::new());
    let done = Cell::new(false);
    let hears = async {
        let mut piece = Vec::with_capacity(TENTH / 2);
        loop {
            let (result, heard) = sound.read(piece).await;
            let bytes = heard.iter().flat_map(|sample| sample.to_le_bytes());
            said.borrow_mut().extend(bytes);
            done.set(!matches!(result, StreamResult::Complete(_)));
            change(|_| ());
            if done.get() {
                return std::future::pending().await;
            }
            piece = heard;
            piece.clear();
        }
    };
    let path = format!("/hears/{count}");
    let listens = |link: &Link| link.listens() == Some(count);
    let sends = async {
        // The first at once, with nothing in it: somebody is here, though the microphone may not be open yet.
        while LINK.with_borrow(listens) {
            let mut piece = said.take();
            if piece.len() > PIECE {
                said.replace(piece.split_off(PIECE));
            }
            if !post(&path, &piece).await {
                return;
            }
            let rests = said.borrow().is_empty();
            if rests && done.get() {
                ask("DELETE", &path, &[]).await;
                return;
            }
            let more = until(|link| {
                let enough = done.get() || said.borrow().len() >= TENTH;
                (enough || !listens(link)).then_some(())
            });
            first(more, wait_for(SIGN)).await;
        }
    };
    first(sends, hears).await;
}
