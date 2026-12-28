//! The game in a player's hands: the canvas it is seen on, the keys and the pointer, the words
//! beside it.

use crate::point::Point;
use crate::round::{Field, Phase, Round, Steer};
use std::f32::consts::{PI, TAU};

/// What the game is drawn on, in the canvas's own pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Canvas {
    /// From left to right.
    pub width: f32,
    /// From top to bottom.
    pub height: f32,
    /// How many of its pixels make one of the page's: 1 on a plain screen, up to 3 on a phone.
    pub scale: f32,
    /// How far in from the left, the top, the right and the bottom something may lie above it: the
    /// field keeps out of there.
    pub covered: [f32; 4],
}

impl Canvas {
    /// The room between the canvas's edge and the field, for the line around it.
    const MARGIN: f32 = 9.0;

    /// The left upper corner of the room for the field, and its size.
    fn room(self) -> (Point, Point) {
        let margin = Self::MARGIN * self.scale;
        let [left, top, right, bottom] = self.covered.map(|covered| covered + margin);
        let size = Point::new(
            (self.width - left - right).max(1.0),
            (self.height - top - bottom).max(1.0),
        );
        (Point::new(left, top), size)
    }

    fn field(self) -> Field {
        let (_, room) = self.room();
        Field::shaped(room.x / room.y)
    }
}

/// What a pointer did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Touch {
    /// It came down.
    Down,
    /// It moved, down or not.
    Move,
    /// It went up.
    Up,
    /// Nothing more comes of it: it was taken away, and what it began is void.
    Gone,
}

/// A word of a pointer's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pointer {
    /// Which one: a second finger has another number.
    pub id: u32,
    /// Whether it is a finger (or a pen), which steers by the way it is dragged. A mouse steers to
    /// where it points.
    pub finger: bool,
    /// What it did.
    pub touch: Touch,
    /// Where, in the canvas's pixels.
    pub at: Point,
}

/// After a round ended a press begins the next only when this has passed, in seconds: the press may
/// have been meant for the round.
const REST: f64 = 0.7;
/// How long a sprout takes to stand, and a round that is over to wither, in seconds.
const RISE: f64 = 1.2;
const WITHER: f64 = 1.6;
/// A finger draws a point after it as on a slack thread, and where that point goes is where the finger
/// goes: so one that rests, trembles or rolls a little as it lifts steers nothing.
const DRAG: Drag = Drag {
    slack: 4.0,
    long: 24.0,
    short: 10.0,
    kept: 6.0,
    turn: 0.7,
    least: 1.0,
};
/// A finger that stays this near to where it came down has tapped.
const TAP: f32 = 7.0;

const LEFT: u8 = 1;
const RIGHT: u8 = 2;
const UP: u8 = 4;
const DOWN: u8 = 8;

/// How a finger's way is read, in the page's pixels.
struct Drag {
    /// The thread's length.
    slack: f32,
    /// How much of the point's way behind it says where it goes: more of it is calmer.
    long: f32,
    /// As much of it as says that the finger has turned, so that a turn is followed as soon as if `long`
    /// were this.
    short: f32,
    /// How much of it is kept then: less than says so, for the corner itself lies in that.
    kept: f32,
    /// How far aside of the long way the short one goes in a turn, in radians.
    turn: f32,
    /// How little is no way at all.
    least: f32,
}

/// The last of a finger's way, the newest at the end: the place `long` ago on it, or its beginning, and
/// how many of its points lie before that.
fn back(trail: &[Point], long: f32) -> Option<(Point, usize)> {
    let mut from = *trail.last()?;
    let (mut left, mut keep) = (long, 0);
    for (index, before) in trail.iter().enumerate().rev() {
        let step = from.distance(*before);
        keep = index;
        if step >= left {
            return Some((from.mix(*before, left / step), keep));
        }
        left -= step;
        from = *before;
    }
    Some((from, keep))
}

/// A finger that is down.
#[derive(Debug, Clone)]
struct Finger {
    id: u32,
    /// Where it came down, if it may still be a tap.
    tap: Option<Point>,
    /// The last of the way of the point it draws after it, the newest at the end: as much as says where
    /// it goes.
    trail: Vec<Point>,
}

impl Finger {
    /// It is at `at` now. Where it goes, if it does; `scale` is the canvas's.
    fn goes(&mut self, at: Point, scale: f32) -> Option<Point> {
        self.tap = self.tap.filter(|from| from.distance(at) < TAP * scale);
        let drawn = *self.trail.last()?;
        let (far, slack) = (drawn.distance(at), DRAG.slack * scale);
        if far <= slack {
            return None;
        }
        let at = at.mix(drawn, slack / far);
        self.trail.push(at);
        let (from, before) = back(&self.trail, DRAG.long * scale)?;
        self.trail.drain(..before);
        let mut way = at - from;
        let short = DRAG.short * scale;
        let (from, _) = back(&self.trail, short)?;
        let last = at - from;
        // Straight enough to be a way, and another than the long one: it has turned.
        let aside = (last.angle() - way.angle() + PI).rem_euclid(TAU) - PI;
        if last.length() >= 0.8 * short && (way.length() < 0.5 * short || aside.abs() > DRAG.turn) {
            let (from, before) = back(&self.trail, DRAG.kept * scale)?;
            self.trail.drain(..before);
            self.trail[0] = from;
            way = at - from;
        }
        (way.length() >= DRAG.least * scale).then_some(way)
    }
}

/// The game.
#[derive(Debug, Clone)]
pub struct Play {
    canvas: Canvas,
    round: Round,
    best: u32,
    /// The arrows held down, a bit each.
    held: u8,
    /// The finger that steers.
    finger: Option<Finger>,
    /// It was out of sight in the middle of a round, which stands until the player steers.
    waits: bool,
}

impl Play {
    /// A game on `canvas`, its first sprout planted.
    #[must_use]
    pub fn new(canvas: Canvas, seed: u64) -> Self {
        Self {
            canvas,
            round: Round::new(canvas.field(), seed),
            best: 0,
            held: 0,
            finger: None,
            waits: false,
        }
    }

    /// The round as it stands.
    #[must_use]
    pub fn round(&self) -> &Round {
        &self.round
    }

    /// What it is drawn on.
    #[must_use]
    pub fn canvas(&self) -> Canvas {
        self.canvas
    }

    /// The canvas is another size from now on.
    pub fn resize(&mut self, canvas: Canvas) {
        self.canvas = canvas;
        self.round.resize(canvas.field());
        self.finger = None;
    }

    /// The place on the canvas of the field's upper left corner, and the pixels one unit takes.
    #[must_use]
    pub fn placed(&self) -> (Point, f32) {
        let (field, (corner, room)) = (self.round.field(), self.canvas.room());
        let unit = (room.x / field.width).min(room.y / field.height).max(0.01);
        let spare = room - Point::new(field.width, field.height) * unit;
        (corner + spare * 0.5, unit)
    }

    /// A key by its place on the keyboard (`ArrowUp`, `KeyW`, `Enter`), pressed or let go. Returns
    /// whether the game uses it: another one is the page's.
    pub fn key(&mut self, code: &str, down: bool) -> bool {
        let arrow = match code {
            "ArrowLeft" | "KeyA" => LEFT,
            "ArrowRight" | "KeyD" => RIGHT,
            "ArrowUp" | "KeyW" => UP,
            "ArrowDown" | "KeyS" => DOWN,
            "Enter" | "Space" => 0,
            _ => return false,
        };
        if down {
            let fresh = self.held & arrow == 0;
            self.held |= arrow;
            if fresh && self.again() {
                return true;
            }
        } else {
            self.held &= !arrow;
        }
        let part = |more, less| {
            f32::from(u8::from(self.held & more != 0)) - f32::from(u8::from(self.held & less != 0))
        };
        let along = Point::new(part(RIGHT, LEFT), part(DOWN, UP));
        // Let go, the vine keeps to the last direction.
        if along != Point::default() && arrow != 0 {
            self.steer(Steer::Along(along));
        }
        true
    }

    /// Nobody can see it from now on. A round that is growing stands, and goes on when the player steers
    /// again: whoever comes back has to find the vine first.
    pub fn hide(&mut self) {
        self.waits = self.round.phase() == Phase::Growing;
        self.finger = None;
        self.release();
        self.round.rest();
    }

    /// Steers, which sets a round going that waits for it.
    fn steer(&mut self, steer: Steer) {
        if std::mem::take(&mut self.waits) {
            self.round.rest();
        }
        self.round.steer(steer);
    }

    /// The keys come to somebody else from now on: whatever is held down counts as let go. The vine
    /// keeps to its direction.
    pub fn release(&mut self) {
        self.held = 0;
    }

    /// A word of a pointer's. The mouse is followed; a finger is dragged from where it is, or tapped
    /// where the vine shall go.
    pub fn pointer(&mut self, pointer: Pointer) {
        // The pointer that plants the next sprout does not send it off by the same press.
        let planted = pointer.touch == Touch::Down && self.again();
        let to = |play: &Self| {
            let (corner, unit) = play.placed();
            Steer::To((pointer.at - corner) * (1.0 / unit))
        };
        if !pointer.finger {
            let growing = self.round.phase() == Phase::Growing;
            let steers = match pointer.touch {
                Touch::Down => !planted,
                Touch::Move => growing,
                Touch::Up | Touch::Gone => false,
            };
            if steers {
                self.steer(to(self));
            }
            return;
        }
        match (pointer.touch, &mut self.finger) {
            (Touch::Down, None) => {
                self.finger = Some(Finger {
                    id: pointer.id,
                    tap: (!planted).then_some(pointer.at),
                    trail: vec![pointer.at],
                });
            }
            (Touch::Move, Some(finger)) if finger.id == pointer.id => {
                if let Some(way) = finger.goes(pointer.at, self.canvas.scale) {
                    self.steer(Steer::Along(way));
                }
            }
            (Touch::Up | Touch::Gone, Some(finger)) if finger.id == pointer.id => {
                let tap = finger.tap.is_some();
                self.finger = None;
                if tap && pointer.touch == Touch::Up {
                    self.steer(to(self));
                }
            }
            _ => {}
        }
    }

    /// Plants the next sprout if a round is over and rested. Whether it did.
    fn again(&mut self) -> bool {
        match self.round.phase() {
            Phase::Over { at, .. } if self.round.seconds() - at >= REST => {
                self.round.regrow();
                true
            }
            _ => false,
        }
    }

    /// Lets the time pass up to `now`, in seconds of the caller's clock.
    pub fn advance(&mut self, now: f64) {
        if self.waits {
            return;
        }
        self.round.advance(now);
        self.best = self.best.max(self.round.eaten_in_all());
        if self.still() {
            self.round.rest();
        }
    }

    /// Whether the picture stays as it is until the player does something: nobody has to draw it again.
    #[must_use]
    pub fn still(&self) -> bool {
        match self.round.phase() {
            _ if self.waits => true,
            Phase::Sprout => self.round.seconds() >= RISE,
            Phase::Growing => false,
            Phase::Over { at, .. } => self.round.seconds() - at >= WITHER,
        }
    }

    /// How far the sprout has risen, from 0 to 1.
    #[must_use]
    pub fn risen(&self) -> f32 {
        ((self.round.seconds() / RISE) as f32).min(1.0)
    }

    /// How far the bramble has withered, from 0 to 1.
    #[must_use]
    pub fn withered(&self) -> f32 {
        match self.round.phase() {
            Phase::Over { at, .. } => (((self.round.seconds() - at) / WITHER) as f32).min(1.0),
            _ => 0.0,
        }
    }

    /// The line that belongs beside the picture, for the page to show and a screen reader to read.
    #[must_use]
    pub fn words(&self) -> String {
        let count = |berries| match berries {
            1 => "1 berry".to_owned(),
            _ => format!("{berries} berries"),
        };
        match self.round.phase() {
            Phase::Sprout => "Steer with the arrow keys, a finger or the mouse.".to_owned(),
            Phase::Growing if self.waits => {
                format!("{}. Steer to go on.", count(self.round.eaten_in_all()))
            }
            Phase::Growing => count(self.round.eaten_in_all()),
            Phase::Over { .. } => format!(
                "{}. Best: {}. Press a key or tap for another round.",
                count(self.round.eaten_in_all()),
                self.best
            ),
        }
    }
}
