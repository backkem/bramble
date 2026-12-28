//! One round, from the sprout to its end.

use crate::point::Point;
use crate::rng::Rng;
use std::collections::VecDeque;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// What the game is measured in. A field always has the same area, so a round is as hard on a phone
/// as on a wall.
pub mod sizes {
    /// The area of every field.
    pub const AREA: f32 = 10_000.0;
    /// Half the width of the stem.
    pub const VINE: f32 = 1.4;
    /// A berry's radius.
    pub const BERRY: f32 = 3.4;
    /// The length of a sprout.
    pub const SPROUT: f32 = 22.0;
    /// What a berry adds to the length.
    pub const GROWTH: f32 = 10.0;
    /// The berries on the field at any time.
    pub const BERRIES: usize = 3;
}
use sizes::{AREA, BERRIES, BERRY, GROWTH, SPROUT, VINE};

/// The step of the rules, in seconds: the same whatever the frames, so a round is too.
const STEP: f64 = 1.0 / 120.0;
/// A gap longer than this between two frames is a pause, not time to play.
const PAUSE: f64 = 0.1;
/// What the first frame after a [rest](Round::rest) is worth: one of a common screen's.
const FRAME: f64 = 1.0 / 60.0;
/// Speed, in units a second: a sprout's, what each berry adds, the most.
const SPEED: (f32, f32, f32) = (24.0, 0.9, 44.0);
/// The radius of the tightest turn: wide enough that a vine never bites its own neck.
const BEND: f32 = 5.0;
/// How far the bud can lean from the stem: something under a right angle.
const LEAN: f32 = 1.25;
/// How far apart the stem's points are.
const SPACING: f32 = 1.0;
/// The part of the stem behind the tip that cannot be touched.
const NECK: f32 = 9.0;
/// A berry this young, in seconds, is still a flower.
const FLOWER: f64 = 0.35;
/// After the field changed its shape nothing ends the round for this long, in seconds.
const GRACE: f64 = 1.0;
/// How long a berry that was eaten is remembered, in seconds.
const MEMORY: f64 = 1.5;

/// The ground a round is played on: its shape is the caller's, its area always [`sizes::AREA`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Field {
    /// From left to right.
    pub width: f32,
    /// From top to bottom.
    pub height: f32,
}

impl Field {
    /// The field as wide by its height as `aspect`; one too narrow to play on is made wider.
    #[must_use]
    pub fn shaped(aspect: f32) -> Self {
        let aspect = if aspect.is_finite() {
            aspect.clamp(0.4, 2.5)
        } else {
            1.0
        };
        let height = (AREA / aspect).sqrt();
        Self {
            width: height * aspect,
            height,
        }
    }

    /// How far `at` is from the nearest edge; negative outside.
    #[must_use]
    pub fn room(self, at: Point) -> f32 {
        at.x.min(at.y)
            .min(self.width - at.x)
            .min(self.height - at.y)
    }
}

/// Where the player wants the tip to go.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Steer {
    /// Along this direction, whatever its length.
    Along(Point),
    /// Towards this place.
    To(Point),
}

/// Why a round ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// The tip reached the edge of the field.
    Edge,
    /// The tip touched the bramble itself.
    Itself,
}

/// Where a round stands. The times are the round's own seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    /// A sprout, waiting to be steered.
    Sprout,
    /// Growing.
    Growing,
    /// Over, since that time.
    Over {
        /// When it ended.
        at: f64,
        /// What ended it.
        end: End,
    },
}

/// A berry on the field.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Berry {
    /// Its middle.
    pub at: Point,
    /// When it came, in the round's seconds.
    pub born: f64,
    /// A number of its own, for what makes it look like no other.
    pub mark: u32,
}

/// A berry that was eaten a moment ago.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Eaten {
    /// The berry.
    pub berry: Berry,
    /// When it was eaten, in the round's seconds.
    pub when: f64,
}

/// A point of the stem, from the tip to the root.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Joint {
    /// Where it is.
    pub at: Point,
    /// How far behind the tip, along the stem.
    pub along: f32,
    /// Its number, counted from the root of the round: the same for as long as the point lives.
    pub number: u32,
}

/// One round.
#[derive(Debug, Clone)]
pub struct Round {
    field: Field,
    rng: Rng,
    phase: Phase,
    /// The round's seconds, a whole number of steps, and the part of a step still to be taken.
    steps: u64,
    left: f64,
    last: Option<f64>,
    /// The caller let no time pass on purpose, up to the next frame.
    rested: bool,
    tip: Point,
    heading: f32,
    steer: Option<Steer>,
    /// The stem behind the tip, the newest first; the first is `since` behind the tip.
    stem: VecDeque<Point>,
    since: f32,
    newest: u32,
    length: f32,
    wish: f32,
    eaten_in_all: u32,
    berries: Vec<Berry>,
    eaten: Vec<Eaten>,
    safe_until: f64,
}

impl Round {
    /// A new round: a sprout on `field`. The same seed and the same steering give the same round.
    #[must_use]
    pub fn new(field: Field, seed: u64) -> Self {
        let mut round = Self {
            field,
            rng: Rng::new(seed),
            phase: Phase::Sprout,
            steps: 0,
            left: 0.0,
            last: None,
            rested: false,
            tip: Point::default(),
            heading: 0.0,
            steer: None,
            stem: VecDeque::new(),
            since: 0.0,
            newest: 0,
            length: SPROUT,
            wish: SPROUT,
            eaten_in_all: 0,
            berries: Vec::new(),
            eaten: Vec::new(),
            safe_until: 0.0,
        };
        round.plant();
        round
    }

    /// The next round on the same field, of other berries.
    pub fn regrow(&mut self) {
        let mut next = Self::new(self.field, u64::from(self.rng.bits()) << 32 | 1);
        next.last = self.last;
        next.rested = self.rested;
        *self = next;
    }

    /// Stands the sprout up, root down, below the middle.
    fn plant(&mut self) {
        let root = Point::new(self.field.width / 2.0, self.field.height * 0.74);
        let count = SPROUT as u32;
        let at = |number: u32| {
            let up = number as f32;
            Point::new(root.x + (up * 0.42).sin() * 1.3, root.y - up * 0.96)
        };
        self.stem = (0..count).rev().map(at).collect();
        self.tip = at(count);
        self.newest = count - 1;
        self.since = SPACING;
        self.heading = -FRAC_PI_2;
        while self.berries.len() < BERRIES {
            self.bear();
        }
    }

    /// A new berry where there is room, away from the tip, the stem and the others.
    fn bear(&mut self) {
        let edge = BERRY + 4.0;
        let mut best = (f32::MIN, Point::default());
        for _ in 0..48 {
            let at = Point::new(
                self.rng.between(edge, self.field.width - edge),
                self.rng.between(edge, self.field.height - edge),
            );
            let stem = self.stem.iter().map(|point| point.distance(at));
            let stem = stem.fold(f32::MAX, f32::min);
            let others = self.berries.iter().map(|berry| berry.at.distance(at));
            let others = others.fold(f32::MAX, f32::min);
            // How much each distance is of what it should be: 1 and more is enough.
            let room = (stem / 9.0)
                .min(others / 20.0)
                .min(self.tip.distance(at) / 22.0);
            if room > best.0 {
                best = (room, at);
            }
            if room >= 1.0 {
                break;
            }
        }
        self.berries.push(Berry {
            at: best.1,
            born: self.seconds(),
            mark: self.rng.bits(),
        });
    }

    /// Steers the tip there from now on; a sprout begins to grow. A round that is over does not hear it.
    pub fn steer(&mut self, steer: Steer) {
        match self.phase {
            Phase::Over { .. } => return,
            Phase::Sprout => self.phase = Phase::Growing,
            Phase::Growing => {}
        }
        self.steer = Some(steer);
    }

    /// Lets the time pass up to `now`, in seconds of the caller's clock. A long gap (a hidden page, a
    /// machine asleep) is a pause.
    pub fn advance(&mut self, now: f64) {
        let passed = now - self.last.unwrap_or(now);
        self.last = Some(now);
        let most = if self.rested { FRAME } else { PAUSE };
        self.rested = false;
        if passed > 0.0 {
            self.left += passed.min(most);
        }
        // Half a millionth of a step: a clock's own rounding must not put a step in another frame.
        while self.left + STEP * 5e-7 >= STEP {
            self.left = (self.left - STEP).max(0.0);
            self.steps += 1;
            if self.phase == Phase::Growing {
                self.grow();
            }
        }
        let seconds = self.seconds();
        self.eaten.retain(|eaten| seconds - eaten.when < MEMORY);
    }

    /// Nobody draws it until something happens: the time till its next frame is none of the round's. The
    /// round would jump by it otherwise, before the eyes of whoever set it going.
    pub fn rest(&mut self) {
        self.rested = true;
    }

    fn speed(&self) -> f32 {
        let (first, more, most) = SPEED;
        (first + more * self.eaten_in_all as f32).min(most)
    }

    /// One step of growing.
    fn grow(&mut self) {
        let way = self.speed() * STEP as f32;
        self.turn(way / BEND);
        self.tip = self.tip + Point::toward(self.heading) * way;
        self.since += way;
        while self.since >= SPACING {
            self.since -= SPACING;
            let at = self.tip - Point::toward(self.heading) * self.since;
            self.stem.push_front(at);
            self.newest += 1;
        }
        self.length = (self.length + way).min(self.wish);
        // One point beyond the end stays: the end lies between two.
        let keep = ((self.length - self.since) / SPACING).ceil() as usize + 1;
        self.stem.truncate(keep.max(2));
        self.eat();
        self.touch();
    }

    fn turn(&mut self, most: f32) {
        if let Some(by) = self.wanted() {
            self.heading = (self.heading + by.clamp(-most, most) + PI).rem_euclid(TAU) - PI;
        }
    }

    /// How far the tip is still to turn, if it is steered anywhere.
    pub(crate) fn wanted(&self) -> Option<f32> {
        let wanted = match self.steer {
            Some(Steer::Along(direction)) if direction.length() > 0.0 => direction.angle(),
            // A tip that is there goes on: it cannot stand still.
            Some(Steer::To(place)) if place.distance(self.tip) > 1.5 => (place - self.tip).angle(),
            _ => return None,
        };
        Some((wanted - self.heading + PI).rem_euclid(TAU) - PI)
    }

    /// How far the bud leans to where the vine is told to grow, as an angle from its direction. The bud is
    /// there at once, as far as it can bend, and the stem comes after by its own rule: so whoever
    /// steers sees that it was heard.
    #[must_use]
    pub fn lean(&self) -> f32 {
        let by = self.wanted().filter(|_| self.phase == Phase::Growing);
        by.unwrap_or(0.0).clamp(-LEAN, LEAN)
    }

    fn eat(&mut self) {
        let seconds = self.seconds();
        let tip = self.tip;
        let reached = self.berries.iter().position(|berry| {
            seconds - berry.born > FLOWER && berry.at.distance(tip) < BERRY + VINE + 0.5
        });
        if let Some(index) = reached {
            let berry = self.berries.remove(index);
            self.eaten.push(Eaten {
                berry,
                when: seconds,
            });
            self.eaten_in_all += 1;
            self.wish += GROWTH;
            self.bear();
        }
    }

    fn touch(&mut self) {
        let seconds = self.seconds();
        if seconds < self.safe_until {
            self.tip.x = self.tip.x.clamp(VINE, self.field.width - VINE);
            self.tip.y = self.tip.y.clamp(VINE, self.field.height - VINE);
            return;
        }
        let end = if self.field.room(self.tip) < VINE {
            End::Edge
        } else if self.bites_itself() {
            End::Itself
        } else {
            return;
        };
        self.phase = Phase::Over { at: seconds, end };
    }

    fn bites_itself(&self) -> bool {
        let tip = self.tip;
        self.joints()
            .skip_while(|joint| joint.along < NECK)
            .any(|joint| joint.at.distance(tip) < VINE * 1.7)
    }

    /// The stem as the rules have it.
    fn joints(&self) -> impl Iterator<Item = Joint> {
        self.stem.iter().enumerate().map(|(index, at)| Joint {
            at: *at,
            along: self.since + index as f32 * SPACING,
            number: self.newest.wrapping_sub(index as u32),
        })
    }

    /// Gives the round another field: everything keeps its place on it, and for a second nothing ends
    /// the round.
    pub fn resize(&mut self, field: Field) {
        if field == self.field {
            return;
        }
        let (x, y) = (
            field.width / self.field.width,
            field.height / self.field.height,
        );
        let moved = |at: Point| Point::new(at.x * x, at.y * y);
        self.tip = moved(self.tip);
        self.heading = moved(Point::toward(self.heading)).angle();
        for at in &mut self.stem {
            *at = moved(*at);
        }
        for berry in &mut self.berries {
            berry.at = moved(berry.at);
        }
        for eaten in &mut self.eaten {
            eaten.berry.at = moved(eaten.berry.at);
        }
        if let Some(Steer::To(place)) = &mut self.steer {
            *place = moved(*place);
        }
        self.field = field;
        self.safe_until = self.seconds() + GRACE;
    }

    /// The field it is played on.
    #[must_use]
    pub fn field(&self) -> Field {
        self.field
    }

    /// Where it stands.
    #[must_use]
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The round's age, in seconds, as the rules count it.
    #[must_use]
    pub fn seconds(&self) -> f64 {
        self.steps as f64 * STEP
    }

    /// The berries eaten in this round.
    #[must_use]
    pub fn eaten_in_all(&self) -> u32 {
        self.eaten_in_all
    }

    /// The berries on the field.
    #[must_use]
    pub fn berries(&self) -> &[Berry] {
        &self.berries
    }

    /// The berries eaten in the last moments.
    #[must_use]
    pub fn eaten(&self) -> &[Eaten] {
        &self.eaten
    }

    /// The tip and the direction it grows in, for this very moment: between two steps it is as much
    /// further on as time has passed.
    #[must_use]
    pub fn tip(&self) -> (Point, Point) {
        let direction = Point::toward(self.heading);
        (self.tip + direction * self.lead(), direction)
    }

    fn lead(&self) -> f32 {
        if self.phase == Phase::Growing {
            self.speed() * self.left as f32
        } else {
            0.0
        }
    }

    /// The stem's length.
    #[must_use]
    pub fn length(&self) -> f32 {
        self.length
    }

    /// The stem from the tip to its end, for this very moment.
    pub fn vine(&self) -> impl Iterator<Item = Joint> {
        let lead = self.lead();
        let length = self.length;
        let tip = Joint {
            at: self.tip().0,
            along: 0.0,
            number: self.newest.wrapping_add(1),
        };
        let mut before = tip;
        let rest = self.joints().map_while(move |mut joint| {
            joint.along += lead;
            let from = before;
            before = joint;
            if from.along >= length {
                return None;
            }
            if joint.along > length {
                let part = (length - from.along) / (joint.along - from.along);
                joint.at = from.at.mix(joint.at, part);
                joint.along = length;
            }
            Some(joint)
        });
        std::iter::once(tip).chain(rest)
    }
}
