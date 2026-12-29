//! What the views keep from one opening to the next: a few small values each, which Bramble's host of a view gives as
//! one run of bytes, new ones after every change (decision 0107).
//!
//! They are the **place's** on the [`Shelf`], whichever version of the view is there, and go with it. They are given on
//! the view's own thread, so another writes them down, and ends when nothing is left to write. Who opens the view again
//! before that has them from here.

use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use crate::kept::{LENT, Shelf};

/// What all views of a shelf keep.
pub(crate) struct Keeps {
    shelf: &'static Shelf,
    /// Hears what could not be written, and why.
    says: fn(&str),
    all: Mutex<All>,
    /// Nothing is left to be written.
    rests: Condvar,
}

#[derive(Default)]
struct All {
    /// How many openings there were.
    openings: u64,
    /// By the id of the place.
    places: BTreeMap<String, Place>,
    /// There is a thread that writes.
    writes: bool,
}

struct Place {
    /// The last one of the view there: what an earlier one still says is older than what this one read.
    opening: u64,
    /// Not written yet.
    bytes: Option<Arc<Vec<u8>>>,
}

/// One opening of the view at a place, which it may keep something for.
#[derive(Clone)]
pub(crate) struct Opening {
    keeps: &'static Keeps,
    id: Arc<str>,
    number: u64,
}

impl Keeps {
    pub(crate) fn new(shelf: &'static Shelf, says: fn(&str)) -> Self {
        Self {
            shelf,
            says,
            all: Mutex::default(),
            rests: Condvar::new(),
        }
    }

    fn all(&self) -> MutexGuard<'_, All> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The view at this place is opened: what was kept for it, nothing the first time. None if there is no such place.
    pub(crate) fn open(&'static self, id: &Arc<str>) -> Option<(Opening, Vec<u8>)> {
        self.shelf.opens(id);
        let mut all = self.all();
        if !self.shelf.is_place(id) {
            return None;
        }
        all.openings += 1;
        let number = all.openings;
        let place = all.places.entry(id.to_string());
        let place = place.or_insert(Place {
            opening: number,
            bytes: None,
        });
        place.opening = number;
        let bytes = match &place.bytes {
            Some(bytes) => bytes.to_vec(),
            None => self.shelf.kept_for(id).unwrap_or_else(|error| {
                if error.kind() != io::ErrorKind::NotFound {
                    (self.says)(&format!("what {id} kept cannot be read: {error}"));
                }
                Vec::new()
            }),
        };
        let opening = Opening {
            keeps: self,
            id: id.clone(),
            number,
        };
        Some((opening, bytes))
    }

    /// The place is gone: what a view that was there still says is nobody's.
    pub(crate) fn forget(&self, id: &str) {
        self.all().places.remove(id);
    }

    /// All places of views that are lent are forgotten, with what was kept there.
    pub(crate) fn forgets_lent(&self) {
        self.all().places.retain(|id, _| !id.starts_with(LENT));
        self.shelf.forgets_lent();
    }

    /// Waits until all that was given is written, but no longer than this. Whether it is.
    pub(crate) fn written(&self, within: Duration) -> bool {
        let waited = self
            .rests
            .wait_timeout_while(self.all(), within, |all| all.writes);
        !waited.unwrap_or_else(PoisonError::into_inner).0.writes
    }

    /// Writes what there is to be written, until there is nothing.
    fn writes(&self) {
        loop {
            let mut all = self.all();
            let next = all.places.iter().find_map(|(id, place)| {
                let bytes = place.bytes.clone()?;
                Some((id.clone(), bytes))
            });
            let Some((id, bytes)) = next else {
                all.writes = false;
                self.rests.notify_all();
                return;
            };
            drop(all);
            if let Err(error) = self.shelf.keep_for(&id, &bytes) {
                (self.says)(&format!("what {id} keeps was not written: {error}"));
            }
            let mut all = self.all();
            // There may be newer ones by now. What cannot be written is not tried again before the next.
            if let Some(place) = all.places.get_mut(&id) {
                place.bytes.take_if(|its| Arc::ptr_eq(its, &bytes));
            }
        }
    }
}

impl Opening {
    /// The view keeps this from now on, instead of all before. Returns at once.
    pub(crate) fn keep(&self, bytes: Vec<u8>) {
        let keeps = self.keeps;
        let mut all = keeps.all();
        let place = all.places.get_mut(&*self.id);
        let Some(place) = place.filter(|place| place.opening == self.number) else {
            return;
        };
        place.bytes = Some(Arc::new(bytes));
        if all.writes {
            return;
        }
        all.writes = true;
        drop(all);
        let thread = thread::Builder::new().name("keep".into());
        if thread.spawn(|| keeps.writes()).is_err() {
            keeps.writes();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kept::tests::Dir;

    const LONG: Duration = Duration::from_secs(20);

    fn keeps(shelf: Shelf) -> &'static Keeps {
        let says = |why: &str| panic!("{why}");
        Box::leak(Box::new(Keeps::new(Box::leak(Box::new(shelf)), says)))
    }

    #[test]
    fn a_view_finds_what_it_kept_and_none_another_s() {
        let dir = Dir::new("keeps");
        let first = keeps(dir.shelf());
        let shelf = first.shelf;
        let one = shelf.keep("Spin", b"one", None).expect("kept").id;
        let other = shelf.keep("Bees", b"bees", None).expect("kept").id;
        let (one, other): (Arc<str>, Arc<str>) = (one.into(), other.into());
        let (opening, bytes) = first.open(&one).expect("a place");
        assert!(bytes.is_empty());
        opening.keep(b"a little".to_vec());
        // Before it is written, and after.
        assert_eq!(first.open(&one).expect("a place").1, b"a little");
        assert!(first.written(LONG));
        assert_eq!(first.open(&one).expect("a place").1, b"a little");
        assert_eq!(first.open(&other).expect("a place").1, b"");

        // Another start of the app, and a later version of the view.
        let again = keeps(dir.shelf());
        let later = again.shelf.keep("Spin", b"two", Some(&*one));
        assert_eq!(later.expect("kept").id, *one);
        assert_eq!(again.open(&one).expect("a place").1, b"a little");
        // One that is built in has its place too, and there are no others.
        let thicket: Arc<str> = "thicket".into();
        let (opening, _) = again.open(&thicket).expect("a place");
        opening.keep(b"a round".to_vec());
        assert!(again.written(LONG));
        let third = keeps(dir.shelf());
        assert_eq!(third.open(&thicket).expect("a place").1, b"a round");
        assert!(third.open(&"../else".into()).is_none());
        assert!(third.open(&"added-77".into()).is_none());
    }

    #[test]
    fn the_last_that_was_kept_is_what_is_there() {
        let dir = Dir::new("last");
        let keeps = keeps(dir.shelf());
        let id = keeps.shelf.keep("Spin", b"one", None).expect("kept").id;
        let id: Arc<str> = id.into();
        let (opening, _) = keeps.open(&id).expect("a place");
        for n in 0..200_u32 {
            opening.keep(n.to_le_bytes().to_vec());
        }
        assert!(keeps.written(LONG));
        assert_eq!(keeps.shelf.kept_for(&id).expect("there"), [199, 0, 0, 0]);
        // It is open again, and the one before says something still.
        let (later, _) = keeps.open(&id).expect("a place");
        later.keep(b"new".to_vec());
        opening.keep(b"old".to_vec());
        assert!(keeps.written(LONG));
        assert_eq!(keeps.shelf.kept_for(&id).expect("there"), b"new");
    }

    #[test]
    fn what_was_kept_goes_with_its_place() {
        let dir = Dir::new("goes");
        let keeps = keeps(dir.shelf());
        let id: Arc<str> = keeps
            .shelf
            .keep("Spin", b"one", None)
            .expect("kept")
            .id
            .into();
        let (opening, _) = keeps.open(&id).expect("a place");
        opening.keep(b"a little".to_vec());
        assert!(keeps.written(LONG));
        keeps.shelf.remove(&id).expect("removed");
        keeps.forget(&id);
        // It is on the screen still.
        opening.keep(b"more".to_vec());
        assert!(keeps.written(LONG));
        assert!(keeps.open(&id).is_none());
        assert_eq!(std::fs::read_dir(&dir.0).expect("there").count(), 0);
    }

    #[test]
    fn what_a_lent_one_kept_goes_when_all_of_them_are_forgotten() {
        let dir = Dir::new("guests");
        let keeps = keeps(dir.shelf());
        let (guest, thicket): (Arc<str>, Arc<str>) = ("mesh-sparks".into(), "thicket".into());
        let (first, _) = keeps.open(&guest).expect("a place");
        let (own, _) = keeps.open(&thicket).expect("a place");
        first.keep(b"a little".to_vec());
        own.keep(b"a round".to_vec());
        assert!(keeps.written(LONG));
        assert_eq!(keeps.open(&guest).expect("a place").1, b"a little");
        let (last, _) = keeps.open(&guest).expect("a place");
        keeps.forgets_lent();
        // It is on the screen still.
        last.keep(b"more".to_vec());
        assert!(keeps.written(LONG));
        assert_eq!(keeps.open(&guest).expect("a place").1, b"");
        assert_eq!(keeps.open(&thicket).expect("a place").1, b"a round");
    }
}
