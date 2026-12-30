//! What draws the lights: a pointer, a finger, or a place that the arrow keys move.

use crate::Point;
use crate::meadow::STEP;

/// What a hand does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Touch {
    /// It touches, or a button goes down.
    Down,
    /// It is somewhere else.
    Move,
    /// It lets go.
    Up,
    /// Nothing more comes of it.
    Gone,
}

/// A pointer or a finger, and what it does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hand {
    /// Which one.
    pub id: u32,
    /// Whether it is there only while it touches.
    pub finger: bool,
    /// What it does.
    pub touch: Touch,
    /// Where, in the canvas's pixels.
    pub at: Point,
}

/// Which lure it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Who {
    Hand(u32),
    Keys,
}

/// How long the lights stay with a pointer that rests, in seconds.
const PATIENCE: f32 = 3.5;
/// What is shorter and moves less is a tap.
const TAP: f32 = 0.3;
const TAP_WAY: f32 = 0.05;
/// A stroke faster than this scatters, in the meadow's lengths a second.
const SWIFT: f32 = 3.4;

/// One lure. Its places are the meadow's.
#[derive(Debug, Clone)]
pub(crate) struct Lure {
    pub(crate) who: Who,
    pub(crate) at: Point,
    /// How much it draws, 0 to 1.
    pub(crate) pull: f32,
    /// Whether it is over, and only fades.
    pub(crate) gone: bool,
    /// A finger, or a button that is down: it draws for as long as it stays.
    pub(crate) held: bool,
    was: Point,
    speed: f32,
    rested: f32,
    since_down: f32,
    moved: f32,
    since_stroke: f32,
}

impl Lure {
    pub(crate) fn new(who: Who, at: Point) -> Self {
        Self {
            who,
            at,
            pull: 0.0,
            gone: false,
            held: false,
            was: at,
            speed: 0.0,
            rested: 0.0,
            since_down: f32::MAX,
            moved: 0.0,
            since_stroke: f32::MAX,
        }
    }

    /// It is back, somewhere else maybe: the way there is no stroke.
    pub(crate) fn wake(&mut self, at: Point) {
        if self.gone {
            self.gone = false;
            self.speed = 0.0;
            (self.at, self.was) = (at, at);
        }
    }

    pub(crate) fn press(&mut self) {
        self.held = true;
        self.since_down = 0.0;
        self.moved = 0.0;
        self.rested = 0.0;
    }

    pub(crate) fn go(&mut self, at: Point) {
        self.moved += (at - self.at).length();
        self.at = at;
        self.rested = 0.0;
    }

    /// Lets go. Whether that was a tap.
    pub(crate) fn release(&mut self) -> bool {
        let tap = self.held && self.since_down < TAP && self.moved < TAP_WAY;
        self.held = false;
        self.rested = 0.0;
        tap
    }

    /// Goes on by a step. Whether it just made a quick stroke.
    pub(crate) fn step(&mut self) -> bool {
        let speed = (self.at - self.was).length() / STEP;
        self.was = self.at;
        self.speed += (speed - self.speed) * 14.0 * STEP;
        self.rested += STEP;
        self.since_down += STEP;
        self.since_stroke += STEP;
        let draws = !self.gone && (self.held || self.rested < PATIENCE);
        let (to, haste) = if draws { (1.0, 5.0) } else { (0.0, 1.3) };
        self.pull += (to - self.pull) * haste * STEP;
        let stroke = self.speed > SWIFT && self.since_stroke > 0.6;
        if stroke {
            self.since_stroke = 0.0;
        }
        stroke
    }

    /// Whether nothing is left of it.
    pub(crate) fn over(&self) -> bool {
        self.gone && self.pull < 0.02
    }
}
