//! A program around the view: what it draws beside the view, where it has the view, and what it is told. Without one a
//! view has all of the window ([`crate::Program`]).

use crate::stage::{Held, Report};
use bramble_screen_host::terminal::{Program, Said};
use bramble_screen_host::{Deed, Glass, Press, Scroll, Spot, Tool};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// Where the view is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// In this part of the program's window.
    In(Spot),
    /// In all of it, and the window on the whole screen.
    Whole,
    /// In a window of its own.
    Apart,
}

/// Says where the program of a terminal is now, or that there is none; on any thread, and waits for nothing.
pub type Where = Arc<dyn Fn() -> Option<Program> + Send + Sync>;

/// What a program wants of its surroundings.
#[derive(Clone)]
pub enum Ask {
    /// A view is to be opened, instead of the one there is.
    Open {
        /// Its file.
        file: PathBuf,
        /// What it is called.
        name: String,
        /// What it keeps from one opening to the next goes by this: letters that may be in a file's name.
        place: String,
    },
    /// A terminal is to be opened, instead of the view there is, whose program is at the other end of a connection.
    Terminal {
        /// The view it is: one that connects by itself ([`bramble_screen_host::terminal`]).
        view: Arc<[u8]>,
        /// As of any view.
        name: String,
        /// The same.
        place: String,
        /// Where its program is.
        program: Where,
    },
    /// The microphone the view has open is to be closed.
    Deaf,
    /// The view is to end.
    Close,
    /// What was kept by this place goes, and nothing is kept there until a view is opened there again.
    Forget(String),
    /// The same of all places that begin so.
    ForgetAll(String),
    /// Its window is to be seen again, before the others.
    Show,
    /// The program is to end.
    End,
    /// This is to be on the clipboard.
    Copy(String),
    /// What is on the clipboard is to come by [`Front::pasted`].
    Paste,
    /// The mouse over the program is to look so, by the name CSS has for it.
    Cursor(&'static str),
    /// Somebody writes in the program: about here, in its window's pixels, from the left, the top, and how wide and high;
    /// or nobody does any more.
    Writes(Option<[f64; 4]>),
}

impl fmt::Debug for Ask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self {
            Self::Open { name, .. } => return write!(f, "Open({name})"),
            Self::Terminal { name, .. } => return write!(f, "Terminal({name})"),
            Self::Forget(place) => return write!(f, "Forget({place})"),
            Self::ForgetAll(begins) => return write!(f, "ForgetAll({begins})"),
            Self::Deaf => "Deaf",
            Self::Close => "Close",
            Self::Show => "Show",
            Self::End => "End",
            Self::Copy(_) => "Copy",
            Self::Paste => "Paste",
            Self::Cursor(_) => "Cursor",
            Self::Writes(_) => "Writes",
        };
        f.write_str(what)
    }
}

/// A thing on the program's screen that has a name, for the remote control.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// What it is by to the program.
    pub node: u64,
    /// What it is called.
    pub name: String,
    /// It can be pressed.
    pub pressed: bool,
    /// It takes text, and this is in it.
    pub text: Option<String>,
    /// Whether it is on, for what is on or off.
    pub on: Option<bool>,
    /// How many things with a name it is in.
    pub depth: usize,
    /// Where it is, in the window's pixels: from the left, from the top, its width and its height.
    pub at: [f64; 4],
    /// All of it can be seen.
    pub seen: bool,
}

/// A program around the view. All of it is called on the thread of the windows, and is to wait for nothing.
pub trait Front {
    /// Its window is of this size now, in pixels, with so many of them to a length for the eye.
    fn sized(&mut self, width: u32, height: u32, scale: f64);
    /// Its surroundings are dark or light.
    fn dark(&mut self, dark: bool);
    /// Keys come to it, or no longer.
    fn focused(&mut self, on: bool);
    /// A pointer did something outside the view.
    fn point(&mut self, id: u32, tool: Tool, deed: Deed, at: (f64, f64));
    /// The same of a wheel.
    fn scroll(&mut self, scroll: Scroll);
    /// A key, by its place on the keyboard, and what it types.
    fn key(&mut self, press: Press, place: &str, text: Option<&str>, held: Held);
    /// A text that no key typed. Whether anybody writes.
    fn write(&mut self, text: &str) -> bool;
    /// As [`Front::write`], of what a keyboard may still change.
    fn compose(&mut self, text: &str);
    /// What it asked for by [`Ask::Paste`].
    fn pasted(&mut self, text: String);
    /// A file was let fall on it.
    fn dropped(&mut self, path: &Path);
    /// The remote control opens the view in this file.
    ///
    /// # Errors
    /// It is none.
    fn open(&mut self, path: &Path) -> Result<(), String>;
    /// What there is to say of the view that was opened last.
    fn view(&mut self, report: &Report);
    /// There is something to say of the program of the terminal that is open.
    fn said(&mut self, said: &Said) {
        let _ = said;
    }
    /// Where the view is to be, if there is to be one.
    fn place(&self) -> Option<Place>;
    /// Where what it draws lies over the view.
    fn over(&self) -> Vec<Spot>;
    /// The person wants the view on the whole screen, or back from it.
    fn whole(&mut self, on: bool);
    /// What it wants, once for each time.
    fn asks(&mut self) -> Vec<Ask>;
    /// When it is to draw next, if ever.
    fn due(&self) -> Option<Instant>;
    /// Draws what is another than it was. Whether anything is.
    fn draw(&mut self, glass: &Glass) -> bool;
    /// What is on its screen that has a name.
    fn parts(&mut self) -> Vec<Part>;
    /// Scrolls until this one can be seen.
    fn seek(&mut self, node: u64);
    /// Where in the program one is, in a few words.
    fn at(&self) -> String;
    /// Its window's cross was pressed. Whether the program ends by that; else it goes on with no window.
    fn closes(&mut self) -> bool {
        true
    }
    /// It has no window that anybody sees any more, though it runs, or has it again.
    fn away(&mut self, on: bool) {
        let _ = on;
    }
    /// It was woken ([`crate::Start::wakes`]).
    fn woken(&mut self) {}
    /// A step of the remote control that is the program's own: its answer, or that it is none.
    fn step(&mut self, step: &str) -> Option<Result<String, String>> {
        let _ = step;
        None
    }
    /// The program ends once this is done; its window is out of sight, and it may wait here a little.
    fn ends(&mut self) {}
}
