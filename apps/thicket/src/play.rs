//! The game in a player's hands: the canvas it is seen on, the keys and the pointer, the words
//! beside it.

use crate::point::Point;
use crate::round::{Field, Phase, Round, Steer};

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
/// How far a finger is dragged before it steers, and where its middle begins to follow it, in the
/// page's pixels.
const DRAG: (f32, f32) = (7.0, 44.0);

const LEFT: u8 = 1;
const RIGHT: u8 = 2;
const UP: u8 = 4;
const DOWN: u8 = 8;

/// The game.
#[derive(Debug, Clone)]
pub struct Play {
    canvas: Canvas,
    round: Round,
    best: u32,
    /// The arrows held down, a bit each.
    held: u8,
    /// The finger that steers, the middle it is dragged from, and whether it may still be a tap.
    finger: Option<(u32, Point, bool)>,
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
            self.round.steer(Steer::Along(along));
        }
        true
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
                self.round.steer(to(self));
            }
            return;
        }
        match (pointer.touch, self.finger) {
            (Touch::Down, None) => self.finger = Some((pointer.id, pointer.at, !planted)),
            (Touch::Move, Some((id, from, tap))) if id == pointer.id => {
                let way = pointer.at - from;
                let (least, most) = (DRAG.0 * self.canvas.scale, DRAG.1 * self.canvas.scale);
                let dragged = way.length() >= least;
                if dragged {
                    self.round.steer(Steer::Along(way));
                }
                let from = if way.length() > most {
                    pointer.at - way * (most / way.length())
                } else {
                    from
                };
                self.finger = Some((id, from, tap && !dragged));
            }
            (Touch::Up | Touch::Gone, Some((id, _, tap))) if id == pointer.id => {
                self.finger = None;
                if tap && pointer.touch == Touch::Up {
                    self.round.steer(to(self));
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
        self.round.advance(now);
        self.best = self.best.max(self.round.eaten_in_all());
    }

    /// Whether the picture stays as it is until the player does something: nobody has to draw it again.
    #[must_use]
    pub fn still(&self) -> bool {
        match self.round.phase() {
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
            Phase::Growing => count(self.round.eaten_in_all()),
            Phase::Over { .. } => format!(
                "{}. Best: {}. Press a key or tap for another round.",
                count(self.round.eaten_in_all()),
                self.best
            ),
        }
    }
}
