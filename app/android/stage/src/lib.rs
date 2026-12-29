//! Shows a view of Bramble's on the screen of an Android app: the glue between two parts that do not know each other,
//! the host of a view (`bramble-screen-host`), which has no word of Android, and `oxidroid` (its layer and its app),
//! which has none of a view.
//!
//! The app holds a [`Stage`], tells it of its window, its device and its touches, and hears of the view by [`Said`]:
//!
//! ```ignore
//! let mut stage = Stage::new(&device, |said| { /* on any thread: keep it, the app's `news` comes after */ });
//! stage.enter(VIEWS[0].name, VIEWS[0].sha256); // "Open" was pressed on the first of those built in
//! stage.at(spot);           // where the screens leave room for it now
//! stage.act(phone);         // in each `App::act`: what is due is done there
//! ```
//!
//! - **The bar is the app's**, and beside the view, never under it: so the way out works whatever the view does. The app
//!   says where in the window the view lies ([`Spot`]), again when that is turned, and the view goes on there.
//! - **What reaches into the window** (the system's bars, a camera, the keyboard) the view is told as far as it lies under it.
//! - **A view is one file on every host**, and is known here as anywhere by its SHA-256. Some are built in, as the
//!   machine code that `../make` made of them ([`VIEWS`]); others are added while the app runs, as their files ([`about`]
//!   says what one is, `add` compiles and keeps it, with the feature `compile`). Those are this phone's own.
//!   A third kind is **lent**: its file lies elsewhere in the app, which says so ([`lies`], [`Shelf::lends`]). The views
//!   that apps of the mesh hold are (decision 0125): compiled here the first time they are entered, by a
//!   place that begins with [`LENT`], and whether there is memory for that is the app's to say (`weighs`).
//! - **Machine code is run from two places alone**: this library, and the app's own directory, where [`Shelf`] put what
//!   this engine made. Never what was opened.
//! - **What a view keeps is its place's** (decision 0107): a few small values, in a file of the place's in the
//!   same directory, which a later version finds, no other view sees, and which goes with the place. An app that has
//!   not said where its views lie ([`lies`]) has views that keep nothing.
//! - **One is on the screen at a time.**
//! - **Its engine is its own**, beside any other of the app's, and is made when it is first asked for ([`prepare`], or
//!   the first [`Stage::enter`]): an app that shows no view pays nothing for it at its start.
//! - **A view may stand ready** ([`Stage::expect`]): started before it is opened, unseen, by the same calls as any. It
//!   is the view that asks for its GPU, then as ever.
//! - **Nothing here waits for the view.** One that hangs is left like any other, and ended after.
//!
//! - **What a person writes, and sound** (decision 0112), if the view takes them: Android's keyboard comes where
//!   the view writes, and what it covers is told; the speaker is the phone's. The microphone is only for an app that has
//!   said how the person is asked ([`asks`]), which has the bar say that it is open ([`Said::Hears`]).
//!
//! What is Android's is in three files: `android.rs`, `writes.rs` and `sounds.rs`.

#![deny(unsafe_code)]

use std::sync::Once;
use std::thread;

use oxidroid_layer::Place;
use oxidroid_xilem::{Device, Size};

pub mod count;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
mod keeps;
mod kept;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
mod late;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
mod press;
mod weight;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
mod engine;
#[cfg(target_os = "android")]
mod sounds;
#[cfg(target_os = "android")]
mod writes;

#[cfg(all(target_os = "android", feature = "compile"))]
pub use android::{Added, add, weighs};
#[cfg(target_os = "android")]
pub use android::{
    COMES, Ready, Said, Stage, Where, forgets_lent, lies, prepare, ready, remove, shelf,
};
#[cfg(target_os = "android")]
pub use bramble_screen_host::{About, Began, Drawn, NoView, about, begins, terminal};
pub use kept::{Kept, LENT, Shelf, hash};
#[cfg(target_os = "android")]
pub use sounds::asks;
pub use weight::takes;

/// A view that is built in.
#[derive(Debug)]
#[non_exhaustive]
pub struct Held {
    /// What `../make` was told to call it: small letters, digits and `-`.
    pub name: &'static str,
    /// Its file, by its SHA-256, which is the same on every host.
    pub sha256: &'static str,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    code: &'static [u8],
}

/// The views of this build, by their names. A build may hold none.
pub const VIEWS: &[Held] = include!(concat!(env!("OUT_DIR"), "/made.rs"));

/// Where a view lies in the app's window, in logical pixels from its upper left corner: where the app's own screens leave
/// room for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// From the left.
    pub x: f64,
    /// From the top.
    pub y: f64,
    /// Its size.
    pub width: f64,
    /// Its size.
    pub height: f64,
}

/// The same in the window's pixels.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn place(spot: &Spot, size: &Size) -> Place {
    let within = |at: f64, long: u32| (at * size.scale).round().clamp(0.0, f64::from(long)) as u32;
    // A window too small for it has a row of the view's all the same: a layer of none cannot be.
    let along = |from: f64, long: f64, all: u32| {
        let start = within(from, all).min(all.saturating_sub(1));
        (start, within(from + long, all).max(start + 1) - start)
    };
    let (left, width) = along(spot.x, spot.width, size.width);
    let (top, height) = along(spot.y, spot.height, size.height);
    Place {
        left,
        top,
        width,
        height,
    }
}

/// How far into a view at this `place` reaches what is over the window's edges, in pixels from the left, the top, the right
/// and the bottom: the system's bars and the camera (`device`), and a `keyboard` that covers so many pixels from below.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn covered(place: &Place, size: &Size, device: &Device, keyboard: u32) -> [u32; 4] {
    let pixels = |logical: f64| (logical * size.scale).ceil() as u32;
    let insets = &device.insets;
    let below = size.height.saturating_sub(place.top + place.height);
    let beside = size.width.saturating_sub(place.left + place.width);
    [
        pixels(insets.left).saturating_sub(place.left),
        pixels(insets.top).saturating_sub(place.top),
        pixels(insets.right).saturating_sub(beside),
        pixels(insets.bottom).max(keyboard).saturating_sub(below),
    ]
}

/// The name that `bramble-screen-host` gives a view's thread.
const OURS: &str = "bramble-view";

/// Has a panic on a view's thread be the view's end and no more, and `says` it: its host catches it there. Any other
/// goes on to the hook there was, which may end the app.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn panics(says: fn(&str)) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let others = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if thread::current().name() == Some(OURS) {
                says(&format!("on the view's thread: {info}"));
            } else {
                others(info);
            }
        }));
    });
}

#[cfg(test)]
mod tests {
    use std::panic::{set_hook, take_hook};
    use std::sync::atomic::{AtomicU32, Ordering};

    use oxidroid_xilem::{Insets, Letters};

    use super::*;

    /// A phone of 1080 by 2424 pixels, a camera in its upper edge: as it is held, and on either side.
    #[test]
    fn a_view_lies_where_there_is_room_for_it() {
        let scale = 2.625;
        let device = |[left, top, right, bottom]: [f64; 4]| Device {
            insets: Insets {
                left,
                top,
                right,
                bottom,
            },
            dark: true,
            letters: Letters::DRAWN,
            still: true,
        };
        let size = |width, height| Size {
            width,
            height,
            scale,
        };
        let spot = |x, y, width, height| Spot {
            x,
            y,
            width,
            height,
        };
        let (wide, high) = (1080.0 / scale, 2424.0 / scale);

        // The whole of the window under a bar, down to its edge.
        let (upright, its) = (size(1080, 2424), device([0.0, 52.0, 0.0, 24.0]));
        let lies = place(&spot(0.0, 116.0, wide, high - 116.0), &upright);
        assert_eq!((lies.left, lies.top), (0, 305));
        assert_eq!((lies.width, lies.top + lies.height), (1080, 2424));
        assert_eq!(covered(&lies, &upright, &its, 0), [0, 0, 0, 63]);
        assert_eq!(covered(&lies, &upright, &its, 900), [0, 0, 0, 900]);

        // On its side, clear of the camera, of a strip beside it and of the bar below: only a keyboard is over it.
        let (side, its) = (size(2424, 1080), device([52.0, 0.0, 0.0, 24.0]));
        let lies = place(&spot(148.0, 0.0, high - 148.0, wide - 24.0), &side);
        assert_eq!((lies.left, lies.top), (389, 0));
        assert_eq!((lies.left + lies.width, lies.height), (2424, 1017));
        assert_eq!(covered(&lies, &side, &its, 0), [0; 4]);
        assert_eq!(covered(&lies, &side, &its, 600), [0, 0, 0, 537]);
        // And with all of the window it is under all of that.
        let whole = place(&spot(0.0, 0.0, high, wide), &side);
        assert_eq!(covered(&whole, &side, &its, 0), [137, 0, 0, 63]);

        // In the least of windows there is still a view.
        let least = place(&spot(0.0, 116.0, 1.0, 1.0), &size(200, 100));
        assert_eq!((least.top, least.height), (99, 1));
    }

    /// The hooks of an app stand in a row, whichever was set first: a view's panic is said and ends there, one of
    /// another part goes to that part's own, and any other to the last, which ends the app.
    #[test]
    fn a_views_panic_is_heard_here_alone() {
        static HERE: AtomicU32 = AtomicU32::new(0);
        static PARTS: AtomicU32 = AtomicU32::new(0);
        static LAST: AtomicU32 = AtomicU32::new(0);
        fn part() {
            let others = take_hook();
            set_hook(Box::new(move |info| {
                if thread::current().name() == Some("a part") {
                    PARTS.fetch_add(1, Ordering::Relaxed);
                } else {
                    others(info);
                }
            }));
        }
        let panic_on = |name: &str| {
            let thread = thread::Builder::new().name(name.into());
            let ended = thread.spawn(|| panic!("on purpose")).expect("a thread");
            assert!(ended.join().is_err());
        };
        let heard = || [&HERE, &PARTS, &LAST].map(|n| n.swap(0, Ordering::Relaxed));

        let was = take_hook();
        set_hook(Box::new(|_| {
            LAST.fetch_add(1, Ordering::Relaxed);
        }));
        part();
        panics(|_| {
            HERE.fetch_add(1, Ordering::Relaxed);
        });
        // Asked for again, as by another activity: it is there already.
        panics(|_| unreachable!());
        let mut all = Vec::new();
        for _ in 0..2 {
            for name in [OURS, "a part", "any other"] {
                panic_on(name);
                all.push(heard());
            }
            // And with a part's set after it.
            part();
        }
        set_hook(was);
        let each = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
        assert_eq!(all, [each, each].concat());
    }
}
