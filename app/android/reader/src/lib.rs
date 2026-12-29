//! QR codes read out of a camera's pictures: grey pictures in, texts out.
//!
//! `rqrr` does the reading. It is not made for every picture a camera can take: on made-up pictures of
//! finder patterns it panicked at 8 of 110,000, and one took it 7 seconds. So [`Reader`] has it look on a
//! thread of its own, where:
//!
//! - **a panic is caught**, and costs one picture. The program must be built with `panic = "unwind"`, and a
//!   panic hook that ends the program asks [`may_panic`] first.
//! - **a look of more than a second is left** to end by itself, and another thread takes over; no more than
//!   two are left so at a time, and until one of them ends no picture is looked at.
//! - **only the newest picture waits.** One that comes while another waits takes its place.
//!
//! What it reads is what a picture says: a text from a stranger, to be checked by who gets it.

#[cfg(not(panic = "unwind"))]
compile_error!("a panic of rqrr's is caught here: build with panic = \"unwind\"");

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// How long one picture may be looked at.
const LONG: Duration = Duration::from_secs(1);
/// How many looks that took longer may go on beside.
const LEFT: usize = 2;

/// A picture: how bright each pixel is, in rows from the top.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    width: usize,
    height: usize,
    grey: Vec<u8>,
}

impl Picture {
    /// A picture of `height` rows of `width` pixels, 0 black and 255 white; none when `grey` is not that
    /// many.
    pub fn new(width: usize, height: usize, grey: Vec<u8>) -> Option<Picture> {
        let fits = width > 0 && height > 0 && width.checked_mul(height) == Some(grey.len());
        fits.then_some(Picture {
            width,
            height,
            grey,
        })
    }
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a picture of {} by {}", self.width, self.height)
    }
}

/// How the looks have fared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fared {
    /// Pictures looked at to the end.
    pub looked: u64,
    /// Pictures lost to a panic.
    pub panicked: u64,
    /// Looks that were left for taking too long.
    pub left: u64,
}

thread_local! {
    static LOOKS: Cell<bool> = const { Cell::new(false) };
}

/// Whether this thread is at a look now, whose panic is caught here. For the program's panic hook: any other
/// panic is the program's own.
pub fn may_panic() -> bool {
    LOOKS.get()
}

/// The texts of the codes in `picture`; none when the look ended in a panic.
fn look(picture: &Picture) -> Vec<String> {
    let at = |x: usize, y: usize| {
        let i = y * picture.width + x;
        picture.grey.get(i).copied().unwrap_or(u8::MAX)
    };
    let mut prepared =
        rqrr::PreparedImage::prepare_from_greyscale(picture.width, picture.height, at);
    let grids = prepared.detect_grids();
    let read = |grid: &rqrr::Grid<_>| grid.decode().ok().map(|(_, text)| text);
    grids.iter().filter_map(read).collect()
}

/// Reads the codes in the pictures it is given. Dropped, it looks at no more of them.
pub struct Reader {
    shared: Arc<Shared>,
}

type Look = Box<dyn Fn(&Picture) -> Vec<String> + Send + Sync>;

struct Shared {
    state: Mutex<State>,
    news: Condvar,
    look: Look,
    found: Box<dyn Fn(Vec<String>) + Send + Sync>,
}

#[derive(Default)]
struct State {
    waits: Option<Picture>,
    /// The thread that looks: a later one has taken over from an earlier.
    who: u64,
    /// When it began the look it is at.
    since: Option<Instant>,
    /// How many earlier ones are still at theirs.
    beside: usize,
    over: bool,
    fared: Fared,
}

impl Reader {
    /// A reader that hands the texts it found in a picture to `found`, on its own thread, which is to
    /// return soon. An error when there is no thread to be had.
    pub fn new(found: impl Fn(Vec<String>) + Send + Sync + 'static) -> std::io::Result<Reader> {
        Reader::that(look, found)
    }

    fn that(
        look: impl Fn(&Picture) -> Vec<String> + Send + Sync + 'static,
        found: impl Fn(Vec<String>) + Send + Sync + 'static,
    ) -> std::io::Result<Reader> {
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            news: Condvar::new(),
            look: Box::new(look),
            found: Box::new(found),
        });
        begin(&shared, 0)?;
        Ok(Reader { shared })
    }

    /// Has it look at `picture`, soon.
    pub fn look(&self, picture: Picture) {
        let mut state = self.shared.state();
        state.waits = Some(picture);
        let long = state.since.is_some_and(|since| since.elapsed() > LONG);
        // Without a new thread it stays with the old one, and is tried again at the next picture.
        if long && state.beside < LEFT && begin(&self.shared, state.who + 1).is_ok() {
            state.who += 1;
            state.since = None;
            state.beside += 1;
            state.fared.left += 1;
        }
        drop(state);
        self.shared.news.notify_all();
    }

    /// How the looks have fared so far.
    pub fn fared(&self) -> Fared {
        self.shared.state().fared
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.shared.state().over = true;
        self.shared.news.notify_all();
    }
}

fn begin(shared: &Arc<Shared>, who: u64) -> std::io::Result<()> {
    let shared = shared.clone();
    let looks = thread::Builder::new().name("codes".into());
    looks.spawn(move || shared.looks(who)).map(|_| ())
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Looks at one picture after the other, until another takes over or the reader is gone.
    fn looks(&self, who: u64) {
        loop {
            let mut state = self.state();
            let picture = loop {
                if state.over || state.who != who {
                    return;
                }
                if let Some(picture) = state.waits.take() {
                    break picture;
                }
                state = self
                    .news
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
            };
            state.since = Some(Instant::now());
            drop(state);

            LOOKS.set(true);
            // The library's state is made for this picture and gone with it.
            let texts = catch_unwind(AssertUnwindSafe(|| (self.look)(&picture)));
            LOOKS.set(false);

            let mut state = self.state();
            if state.who != who {
                state.beside -= 1;
                return;
            }
            state.since = None;
            match texts {
                Ok(_) => state.fared.looked += 1,
                Err(_) => state.fared.panicked += 1,
            }
            let over = state.over;
            drop(state);
            if let Ok(texts) = texts
                && !texts.is_empty()
                && !over
            {
                (self.found)(texts);
            }
        }
    }
}

#[cfg(test)]
mod checks;
#[cfg(test)]
mod made_up;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// A picture whose first pixel says what the look at it does.
    fn picture(does: u8) -> Picture {
        Picture::new(1, 1, vec![does]).expect("a picture")
    }

    const PANICS: u8 = 1;
    const STAYS: u8 = 2;

    fn until(what: &str, done: impl Fn() -> bool) {
        let from = Instant::now();
        while !done() {
            assert!(from.elapsed() < Duration::from_secs(20), "never {what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_picture_is_its_rows() {
        assert!(Picture::new(2, 3, vec![0; 6]).is_some());
        for (w, h, n) in [(2, 3, 5), (0, 3, 0), (3, 0, 0), (usize::MAX, 2, 6)] {
            assert_eq!(Picture::new(w, h, vec![0; n]), None);
        }
    }

    /// The looks that stay are held by a channel, so that nothing here waits for a clock but the second
    /// after which a look is long.
    #[test]
    fn it_goes_on_after_a_panic_and_beside_two_long_looks() {
        let (let_go, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        let look = move |picture: &Picture| match picture.grey[0] {
            PANICS => {
                assert!(may_panic());
                panic!("as rqrr does");
            }
            STAYS => {
                let _ = held.lock().unwrap_or_else(PoisonError::into_inner).recv();
                vec!["too late".to_owned()]
            }
            n => vec![n.to_string()],
        };
        let (says, said) = mpsc::channel();
        let reader = Reader::that(look, move |texts| {
            assert!(!may_panic());
            let _ = says.send(texts);
        })
        .expect("a thread");
        let reads = |n: u8| {
            reader.look(picture(n));
            said.recv_timeout(Duration::from_secs(10))
        };
        assert_eq!(reads(7), Ok(vec!["7".to_owned()]));
        reader.look(picture(PANICS));
        until("lost", || reader.fared().panicked == 1);
        assert_eq!(reads(8), Ok(vec!["8".to_owned()]));

        for left in 1..=2 {
            reader.look(picture(STAYS));
            until("at it", || reader.shared.state().since.is_some());
            reader.look(picture(9));
            assert!(said.try_recv().is_err(), "it waits for a long look");
            thread::sleep(LONG);
            assert_eq!(reads(10 + left), Ok(vec![(10 + left).to_string()]));
            assert_eq!(reader.fared().left, u64::from(left));
        }
        // A third is not left: pictures wait until one of the two is over.
        reader.look(picture(STAYS));
        until("at it", || reader.shared.state().since.is_some());
        thread::sleep(LONG + Duration::from_millis(50));
        reader.look(picture(20));
        assert_eq!(reader.fared().left, 2);
        for _ in 0..3 {
            let _ = let_go.send(());
        }
        until("over", || reader.shared.state().beside == 0);
        // The third's own text comes, for it was never left; the two others' does not.
        let mut texts: Vec<String> = Vec::new();
        reader.look(picture(21));
        while texts.last().is_none_or(|last| last != "21") {
            texts.extend(said.recv_timeout(Duration::from_secs(10)).expect("a text"));
        }
        assert!(texts.iter().filter(|t| *t == "too late").count() <= 1);
        assert_eq!(reader.fared().panicked, 1);
    }

    #[test]
    fn dropped_it_looks_no_more() {
        let (says, said) = mpsc::channel();
        let reader = Reader::that(|_| vec!["x".into()], move |t| drop(says.send(t)));
        let reader = reader.expect("a thread");
        let shared = Arc::downgrade(&reader.shared);
        drop(reader);
        until("gone", || shared.strong_count() == 0);
        assert!(said.recv().is_err());
    }
}
