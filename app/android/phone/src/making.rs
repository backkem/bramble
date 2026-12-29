//! What it cost to make a workbench ready on this phone: how long, and the most memory the app had meanwhile. And how long a letter
//! that is typed there is on its way. It is among the box's
//! lines, and on the workbench's card until the app ends, since no cable goes to a phone of a person's own.

#![forbid(unsafe_code)]

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use home::node::Shown;
use home::workbench::Parts;
use home::{Next, Workbench};
use oxidroid_xilem::changed;

use crate::own;
use crate::phone::node;

/// How often it is looked at.
const EVERY: Duration = Duration::from_millis(100);

enum Now {
    /// Nothing was made since the app began, or nothing came of it.
    Nothing,
    Makes,
    Took(String),
}

static NOW: Mutex<Now> = Mutex::new(Now::Nothing);
/// What its terminal says last of how long its letters take: in the middle and at the longest, in milliseconds.
static LETTERS: Mutex<Option<(u16, u16)>> = Mutex::new(None);

/// The number by which it says that (decision 0116).
pub(crate) const ECHOES: u16 = 7773;

fn now() -> MutexGuard<'static, Now> {
    NOW.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How far the box is with the one it makes ready, if it does.
fn far(shown: &Shown) -> Option<Parts> {
    match (&shown.workbench, &shown.next) {
        (Workbench::Comes(_, parts), _) | (_, Some(Next::Comes(_, parts))) => Some(*parts),
        _ => None,
    }
}

/// Looks on from the moment that the box makes one ready.
pub(crate) fn sees(shown: &Shown) {
    if far(shown).is_none() || matches!(*now(), Now::Makes) {
        return;
    }
    *now() = Now::Makes;
    let looks = std::thread::Builder::new().name("making".into());
    if let Err(error) = looks.spawn(looks_on) {
        *now() = Now::Nothing;
        node().tell(&format!("nobody sees what the workbench costs: {error}"));
    }
}

fn looks_on() {
    let (begun, before) = (Instant::now(), own::memory());
    let (mut most, mut there, mut parts) = (before, None, 0);
    let shown = loop {
        let shown = node().shown();
        most = most.max(own::memory());
        match far(&shown) {
            Some(far) if far.all > 0 => {
                // Those that an earlier start of the app made.
                there.get_or_insert(far.done);
                parts = far.all;
            }
            Some(_) => {}
            // With all of it there the box stops for it, and starts again.
            None if shown.workbench == Workbench::Changes => {}
            None => break shown,
        }
        std::thread::sleep(EVERY);
    };
    let took = begun.elapsed();
    let is_there = matches!(shown.workbench, Workbench::Here(_)) && shown.next.is_none();
    node().tell(&format!(
        "the workbench {}: {} ms, {parts} parts, {} of them there before; memory {before} MB, at most {most}, {} now",
        if is_there { "is ready" } else { "is not made" },
        took.as_millis(),
        there.unwrap_or(0),
        own::memory(),
    ));
    let long = (is_there && took.as_secs() > 0)
        .then(|| format!("Ready in {} s, {most} MB at most", took.as_secs()));
    *now() = long.map_or(Now::Nothing, Now::Took);
    changed();
}

/// Its terminal says how long letters take. A program there could say so too, so nothing but two numbers is taken.
pub(crate) fn types(says: &str) {
    let mut numbers = says.split(' ').map(|number| number.parse().ok());
    let (Some(Some(middle)), Some(Some(longest)), None) =
        (numbers.next(), numbers.next(), numbers.next())
    else {
        return;
    };
    *LETTERS.lock().unwrap_or_else(PoisonError::into_inner) = Some((middle, longest));
    node().tell(&format!(
        "a letter typed at the workbench is seen after {middle} ms, {longest} at the longest"
    ));
    changed();
}

/// What the last one took and what its letters take, for its card.
pub(crate) fn took() -> Option<String> {
    let made = match &*now() {
        Now::Took(says) => Some(says.clone()),
        _ => None,
    };
    let letters = *LETTERS.lock().unwrap_or_else(PoisonError::into_inner);
    let letters =
        letters.map(|(middle, longest)| format!("A letter in {middle} ms, {longest} at most"));
    let says: Vec<_> = made.into_iter().chain(letters).collect();
    (!says.is_empty()).then(|| says.join(". "))
}
