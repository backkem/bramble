//! The component's face: a view as `bramble:screen` says, and the program behind it by `bramble:tty`.

// Generated bindings and `export!` need unsafe (raw ABI glue), and so does the allocator that counts for the feature
// `measure`; the rest of our own code here does not.
#![allow(unsafe_code)]

mod field;
mod gpu;
mod measure;
mod paces;
mod person;
mod plate;
mod speech;

mod bindings {
    #![allow(missing_docs, unreachable_pub)]
    wit_bindgen::generate!({
        world: "graphical",
        path: "../../wit/screen",
        generate_all,
    });
    use super::Face;
    export!(Face);
}

mod tty {
    #![allow(missing_docs, unreachable_pub)]
    wit_bindgen::generate!({
        world: "draws",
        path: "../../wit/tty",
        generate_all,
    });
    use super::Face;
    pub(super) use bramble::tty::{hearing, program};
    export!(Face);
}

mod microphone {
    #![allow(missing_docs, unreachable_pub)]
    wit_bindgen::generate!({
        world: "hears",
        path: "../../wit/microphone",
        generate_all,
    });
    pub(super) use bramble::microphone::microphone::{Trouble, listen};
}

mod text {
    #![allow(missing_docs, unreachable_pub)]
    wit_bindgen::generate!({
        world: "writes",
        path: "../../wit/text",
        generate_all,
    });
    use super::Face;
    pub(super) use bramble::text::{host, types};
    export!(Face);
}

mod clock {
    #![allow(missing_docs, unreachable_pub)]
    wit_bindgen::generate!({
        inline: "package bramble:vt-view; world clock { import wasi:clocks/monotonic-clock@0.3.0; }",
        path: "../../wit/deps/clocks",
        world: "bramble:vt-view/clock",
        generate_all,
    });
    pub(super) use wasi::clocks::monotonic_clock;
}

use crate::{
    Act, Board, Choice, Guess, HISTORY, Hand, Keys, Over, Reports, Room, Seen, Theme, choice,
    copied,
};
use bindings::bramble::screen::host;
use bindings::bramble::screen::types::{Input, Keys as Wanted, Setting, Uses};
use bindings::exports::bramble::screen::view::Guest;
use bindings::wasi::webgpu::webgpu::GpuTexture;
use bramble_vt::{Outside, Size, Terminal};
use clock::monotonic_clock::now;
use field::Writes;
use gpu::{Gpu, Held};
use person::{Mouse, Pressed};
use plate::Plate;
use speech::Speech;
use std::cell::RefCell;
use std::future::poll_fn;
use std::task::{Poll, Waker};
use tty::program;
use wit_bindgen::rt::async_support::StreamWriter;
use wit_bindgen::{StreamResult, spawn_local};

struct Face;

/// How much is taken of the program's words at once, and how much is read before the host has its turn.
const PIECE: usize = 32 << 10;
/// How much between two frames is no flood.
const TRICKLE: usize = 4 << 10;
/// How long a picture that was begun and not ended is waited for, in nanoseconds.
const PATIENCE: u64 = 200_000_000;
/// The number by which a program is told how long its echoes take: in the middle of the last ones and at the longest, in milliseconds.
const ECHOES: u16 = 7773;

/// The view once it is started.
struct View {
    terminal: Terminal,
    board: Board,
    gpu: Gpu,
    held: Held,
    setting: Setting,
    keys: Keys,
    seen: Seen,
    /// Where the first row begins when nothing is scrolled, and by how many pixels it is.
    top: i32,
    scrolled: f64,
    /// How far a finger or a wheel went where that is the program's to hear: less than a row.
    rolled: f64,
    /// How much was read since the last frame.
    read: usize,
    /// A frame was asked for and has not come.
    asked: bool,
    /// When a frame first found a picture that was begun and not ended.
    held_since: Option<u64>,
    /// The GPU was given nothing yet since it has new room.
    is_empty: bool,
    out: Out,
    /// What was typed and not echoed, and what of it lies over the terminal.
    guess: Guess,
    over: Option<Over>,
    /// The field that is written in, and how many there were.
    writes: Option<Writes>,
    fields: u32,
    /// A real keyboard or a mouse was used, and no finger since.
    is_real: bool,
    choice: Option<Choice>,
    hand: Hand,
    mouse: Mouse,
    /// What the program hears of the mouse, if it asked for that.
    reports: Reports,
    /// The row of keys, the one that is pressed, and whether Control waits for the next.
    strip: Option<Plate>,
    pressed: Option<Pressed>,
    is_control: bool,
    /// Whether the program can hear, and who is heard.
    can_hear: bool,
    speech: Speech,
    /// The way back down, once there was one.
    back: Option<Plate>,
    /// A line stands beside the picture.
    has_said: bool,
}

/// What goes to the program, until it is written.
#[derive(Default)]
struct Out {
    typed: Vec<u8>,
    wakes: Option<Waker>,
}

impl Outside for Out {
    fn answer(&mut self, bytes: &[u8]) {
        self.typed.extend_from_slice(bytes);
        self.wake();
    }

    fn told(&mut self, number: u16, said: &[u8]) {
        if paces::told(number, said) {
            return;
        }
        if number == 52
            && let Some(chosen) = copied(said)
        {
            text::host::copy(&chosen);
        }
        program::told(number, &String::from_utf8_lossy(said));
    }
}

impl Out {
    fn wake(&mut self) {
        if let Some(wakes) = self.wakes.take() {
            wakes.wake();
        }
    }
}

thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
}

fn with<T: Default>(job: impl FnOnce(&mut View) -> T) -> T {
    VIEW.with_borrow_mut(|view| view.as_mut().map(job).unwrap_or_default())
}

fn room(setting: &Setting) -> Room {
    let of = &setting.covered;
    Room {
        width: setting.width,
        height: setting.height,
        covered: [of.left, of.top, of.right, of.bottom],
        scale: setting.scale,
        strip: false,
    }
}

fn board(setting: &Setting) -> Board {
    Board::new(room(setting).letters(), Theme::DARK)
}

impl View {
    /// Tells the GPU what the terminal is now.
    fn tell(&mut self) {
        self.is_empty = false;
        let chosen = |choice: &Choice| choice.seen(&self.terminal, self.seen.up);
        self.seen.chosen = self.choice.as_ref().map_or((0, 0), chosen);
        let is_let = self.terminal.modes().guesses;
        self.over = (self.guess.look(&self.terminal, now())).filter(|_| is_let);
        if let Some((middle, longest)) = self.guess.echoes() {
            program::told(ECHOES, &format!("{middle} {longest}"));
        }
        self.board.tell_with(
            &mut self.terminal,
            &self.seen,
            self.over.as_ref(),
            &mut self.held,
        );
    }

    fn ask(&mut self) {
        if !self.asked {
            self.asked = true;
            measure::out(1, 0);
            host::ask_frame();
        }
    }

    fn read(&mut self, bytes: &[u8]) {
        measure::piece(bytes.len());
        self.read += bytes.len();
        let mut rest = bytes;
        while !rest.is_empty() {
            let was_held = self.terminal.is_held();
            let (gone, was_other) = (self.terminal.gone(), self.terminal.is_other());
            let read = self.terminal.read(rest, &mut self.out);
            self.stay(gone, was_other);
            rest = &rest[read..];
            if was_held && !self.terminal.is_held() {
                // A picture is whole. The next may be begun by the bytes after it, so this one is told now.
                self.tell();
                self.held_since = None;
                self.ask();
            }
        }
        // While a picture is being written frames go on, which see to it that it does not stay so.
        self.ask();
    }

    fn room(&self) -> Room {
        let is_soft = self.writes.as_ref().is_some_and(|writes| writes.is_soft);
        let room = room(&self.setting);
        Room {
            strip: is_soft && room.has_keyboard(),
            ..room
        }
    }

    fn change(&mut self, setting: Setting) {
        let was = std::mem::replace(&mut self.setting, setting);
        if was.scale != self.setting.scale {
            self.board = board(&self.setting);
            self.terminal.refresh();
            (self.strip, self.back) = (None, None);
        }
        if was.focused != self.setting.focused {
            if self.terminal.modes().focus {
                let is = if self.setting.focused {
                    b"\x1b[I"
                } else {
                    b"\x1b[O"
                };
                self.out.answer(is);
            }
            if !self.setting.focused {
                self.keys.release();
            } else if self.is_real {
                self.write(false);
            }
        }
        self.arrange(was.scale != self.setting.scale);
        self.asked = false;
        self.ask();
    }

    /// Gives everything its place; with `anew` the GPU is to hold it all anew.
    fn arrange(&mut self, anew: bool) {
        let room = self.room();
        let (size, seen) = room.lay((self.board.pen().width(), self.board.pen().height()));
        let is_other = size != self.terminal.size();
        if is_other {
            self.choice = None;
            self.terminal.resize(size);
            program::resize(sized(size));
        }
        if is_other || anew {
            self.hold();
        }
        let row = f64::from(self.board.pen().height());
        self.scrolled = self.scrolled.min(self.terminal.history() as f64 * row);
        self.top = seen.top;
        self.seen = Seen {
            focused: self.setting.focused,
            ..seen
        };
        self.look();
        let keys = room.keys();
        if self.strip.as_ref().map(|strip| strip.part) != keys {
            self.strip = keys.map(|part| Plate::new(&self.gpu, &room, part));
            (self.pressed, self.is_control) = (None, false);
            self.show_keys();
        }
        self.back.take_if(|back| back.part != room.way_back());
        self.show_back();
        self.ask();
    }

    /// The way back down, while there is one.
    fn show_back(&mut self) {
        if self.scrolled > 0.0 && self.back.is_none() {
            let room = self.room();
            let mut back = Plate::new(&self.gpu, &room, room.way_back());
            back.show("\x1b[?25l\x1b[1;97m\x1b[3G\u{2193}".as_bytes());
            self.back = Some(back);
        }
    }

    /// Rows left the screen, or another is seen now: what is looked at above it stays where it is.
    fn stay(&mut self, gone: u64, was_other: bool) {
        if was_other != self.terminal.is_other() {
            self.choice = None;
            self.scrolled = 0.0;
            self.look();
        } else if self.scrolled > 0.0 && gone != self.terminal.gone() {
            let row = f64::from(self.board.pen().height());
            let more = (self.terminal.gone() - gone) as f64;
            let most = self.terminal.history() as f64;
            self.scrolled = more.mul_add(row, self.scrolled).min(most * row);
            self.look();
        }
    }

    /// Takes room on the GPU and begins to fill it.
    fn hold(&mut self) {
        let (cells, tiles) = (self.terminal.cells(), self.board.tiles());
        self.held = self.gpu.hold(cells, self.board.pen(), tiles);
        self.board.refresh();
        self.is_empty = true;
        self.terminal.refresh();
    }

    /// By so many pixels towards what was before.
    fn scroll(&mut self, up: f64) {
        let row = f64::from(self.board.pen().height());
        let most = self.terminal.history() as f64 * row;
        let next = (self.scrolled + up).clamp(0.0, most);
        if next != self.scrolled {
            self.scrolled = next;
            self.show_back();
            self.look();
            self.ask();
        }
    }

    /// The same by a finger or a wheel, over a program that may want to do it itself.
    fn roll(&mut self, up: f64, at: (f64, f64)) {
        if !self.hears_the_mouse() && !self.terminal.is_other() {
            return self.scroll(up);
        }
        let row = f64::from(self.board.pen().height());
        if self.rolled * up < 0.0 {
            // The other way now: what was left of a row is not taken from it.
            self.rolled = 0.0;
        }
        self.rolled += up;
        let rows = (self.rolled / row).trunc();
        self.rolled -= rows * row;
        if rows == 0.0 {
            return;
        }
        let is_up = rows > 0.0;
        let place = if is_up { "ArrowUp" } else { "ArrowDown" };
        let modes = *self.terminal.modes();
        for _ in 0..rows.abs().min(100.0) as u32 {
            if self.hears_the_mouse() {
                self.report(Act::Wheel(is_up), at);
            } else {
                Keys::default().say(place, None, &modes, &mut self.out.typed);
            }
        }
        self.out.wake();
    }

    /// Which rows are seen, and where the first of them begins: above the edge when it is seen in part.
    fn look(&mut self) {
        let row = f64::from(self.board.pen().height());
        let up = (self.scrolled / row).ceil();
        self.seen.up = up as usize;
        self.seen.top = self.top - (up * row - self.scrolled) as i32;
    }
}

fn sized(size: Size) -> program::Size {
    program::Size {
        columns: size.columns,
        rows: size.rows,
    }
}

/// What is said until a program that is joined has written something to be seen.
const STARTING: &str = "Starting";

/// Joins the program and reads it for as long as it writes; and joins it anew, for as long as there is one to join.
async fn runs() {
    loop {
        let (typed, reads) = tty::wit_stream::new();
        spawn_local(writes(typed));
        let Some(size) = with(|view| Some(view.terminal.size())) else {
            return;
        };
        let mut says = match program::join(sized(size), reads).await {
            Ok(says) => says,
            Err(why) => return host::say(&why),
        };
        // An empty screen, and nothing above it.
        with(|view| view.read(b"\x1bc\x1b[3J"));
        // A program may take long before it writes anything to be seen.
        let mut is_empty = true;
        host::say(STARTING);
        let (mut piece, mut read) = (Vec::with_capacity(PIECE), 0);
        loop {
            let (result, bytes) = says.read(piece).await;
            with(|view| view.read(&bytes));
            if is_empty && with(|view| choice::is_seen(&view.terminal)) {
                is_empty = false;
                host::say("");
            }
            read += bytes.len();
            piece = bytes;
            piece.clear();
            if !matches!(result, StreamResult::Complete(_)) {
                break;
            }
            if read >= PIECE {
                // So much without a pause: the host may want a picture.
                read = 0;
                wit_bindgen::yield_async().await;
            }
        }
    }
}

/// Writes what is typed, whenever there is some.
async fn writes(mut typed: StreamWriter<u8>) {
    let mut written = Vec::new();
    loop {
        poll_fn(|cx| {
            with(|view| {
                if view.out.typed.is_empty() {
                    view.out.wakes = Some(cx.waker().clone());
                    None
                } else {
                    // The two take turns, and keep the room they have.
                    std::mem::swap(&mut view.out.typed, &mut written);
                    Some(())
                }
            })
            .map_or(Poll::Pending, Poll::Ready)
        })
        .await;
        let (result, rest) = typed.write(written).await;
        written = rest.into_vec();
        // What the program did not take at once goes before what was typed since.
        with(|view| {
            view.out
                .typed
                .splice(0..0, written.drain(..))
                .for_each(drop);
        });
        if !matches!(result, StreamResult::Complete(_)) {
            // Whoever writes to the program when it is joined again has it.
            return with(|view| view.out.wake());
        }
    }
}

/// Begins anew with another device, as often as one is lost.
async fn mends() {
    while let Some(lost) = with(|view| view.gpu.lost()) {
        lost.await;
        // Without one the host ends the view.
        let Ok(gpu) = Gpu::open().await else { return };
        with(|view| {
            view.gpu = gpu;
            view.hold();
            view.asked = false;
            view.ask();
        });
    }
}

impl Guest for Face {
    async fn start(setting: Setting) -> Result<(), String> {
        let gpu = Gpu::open().await?;
        let board = board(&setting);
        let (size, seen) = room(&setting).lay((board.pen().width(), board.pen().height()));
        let terminal = Terminal::new(size, HISTORY);
        let held = gpu.hold(terminal.cells(), board.pen(), board.tiles());
        VIEW.set(Some(View {
            terminal,
            board,
            gpu,
            held,
            keys: Keys::default(),
            seen: Seen {
                focused: setting.focused,
                ..seen
            },
            setting,
            top: seen.top,
            scrolled: 0.0,
            rolled: 0.0,
            read: 0,
            asked: false,
            held_since: None,
            is_empty: true,
            out: Out::default(),
            guess: Guess::default(),
            over: None,
            writes: None,
            fields: 0,
            is_real: false,
            choice: None,
            hand: Hand::default(),
            mouse: Mouse::default(),
            reports: Reports::default(),
            strip: None,
            pressed: None,
            is_control: false,
            can_hear: false,
            speech: Speech::default(),
            back: None,
            has_said: false,
        }));
        host::use_input(&Uses {
            keys: Wanted::All,
            scroll: true,
        });
        spawn_local(runs());
        spawn_local(mends());
        spawn_local(speech::hears());
        paces::begins();
        Ok(())
    }

    fn change(setting: Setting) {
        with(|view| view.change(setting));
    }

    fn take(input: Input) {
        if paces::takes(&input) {
            with(|view| view.ask());
        }
        with(|view| match input {
            Input::Key(key) => view.key(&key),
            Input::Scroll(scroll) => view.roll(-scroll.down, (scroll.x, scroll.y)),
            Input::Pointer(pointer) => view.point(&pointer),
        });
    }

    fn frame(now: u64, picture: GpuTexture) {
        measure::frame(|| {
            paces::frame(now);
            with(|view| {
                view.asked = false;
                view.goes_on(now);
                if view.terminal.is_held() {
                    // The last whole one is shown again, but not for ever.
                    let since = *view.held_since.get_or_insert(now);
                    if now.saturating_sub(since) > PATIENCE {
                        view.terminal.release();
                        view.held_since = None;
                    } else {
                        view.ask();
                    }
                }
                if !view.terminal.is_held() || view.is_empty {
                    view.tell();
                }
                let back = view.back.as_ref().filter(|_| view.scrolled > 0.0);
                view.gpu
                    .draw(&view.held, [view.strip.as_ref(), back], &picture);
                paces::drawn(&view.gpu);
                if view.is_busy() {
                    view.ask();
                }
                // Numbers of what is no longer there are taken back while little comes, not in the middle of a flood.
                if std::mem::take(&mut view.read) < TRICKLE {
                    view.terminal.tidy();
                }
            });
        });
        if paces::is_over() {
            with(|view| {
                // What it came to is at the end: the finger's push does not go on.
                view.hand = Hand::default();
                view.scroll(f64::MIN);
            });
        }
    }

    /// With a real keyboard this is its Escape. A finger that wants back is not to stop what a program does.
    fn back() -> bool {
        with(|view| {
            if view.is_real {
                view.press("Escape", false);
            }
            view.is_real
        })
    }

    async fn close() {
        VIEW.take();
    }
}

impl text::exports::bramble::text::typing::Guest for Face {
    fn hear(field: u32, word: text::types::Word) {
        with(|view| view.hear(field, &word));
    }
}

impl tty::exports::bramble::tty::seen::Guest for Face {
    fn text() -> String {
        with(|view| choice::rows(&view.terminal, view.seen.up, view.over.as_ref()))
    }

    fn links() -> Vec<String> {
        with(|view| choice::links(&view.terminal, view.seen.up))
    }
}
