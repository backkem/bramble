//! The swarm: where each light is, and what moves it.

use crate::lure::{Hand, Lure, Touch, Who};
use crate::point::Point;
use crate::rng::Rng;
use std::f32::consts::TAU;

/// How many lights there are.
pub const LIGHTS: usize = 132;

/// Time goes by steps of this many seconds, however often a picture is drawn.
pub(crate) const STEP: f32 = 1.0 / 120.0;
/// More time than this between two pictures is a pause: nothing happened in it.
const PAUSE: f64 = 0.1;
/// More hands than this at once are not looked at.
const HANDS: usize = 10;
/// How far from the edges a light turns.
const EDGE: f32 = 0.015;

/// What is drawn on, in its pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Canvas {
    /// Its width.
    pub width: f32,
    /// Its height.
    pub height: f32,
}

impl Canvas {
    /// The meadow's own length in pixels: its height, less where it is narrow.
    #[must_use]
    pub fn unit(self) -> f32 {
        self.height.min(self.width * 1.32).max(1.0)
    }

    fn span(self) -> Point {
        Point::new(self.width.max(1.0), self.height.max(1.0)) * (1.0 / self.unit())
    }
}

/// A light's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    /// Pale, warm yellow.
    Gold,
    /// Deeper, towards orange.
    Amber,
    /// Blue, as the evening is.
    Blue,
    /// Pink, as the horizon is.
    Pink,
}

/// A way the arrow keys lead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// To the left.
    Left,
    /// To the right.
    Right,
    /// Up.
    Up,
    /// Down.
    Down,
}

/// A light as it is to be drawn, in the canvas's pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seen {
    /// Where it is.
    pub at: Point,
    /// How it flies, a second.
    pub speed: Point,
    /// How far its glow reaches.
    pub reach: f32,
    /// How bright it is: 1 at its usual best, a little more when it is startled.
    pub bright: f32,
    /// How near it is, 0 at the far shore and 1 in the reeds.
    pub near: f32,
    /// Its colour.
    pub tint: Tint,
}

#[derive(Debug, Clone)]
struct Light {
    at: Point,
    speed: Point,
    /// The middle of its wandering, as parts of the meadow.
    home: Point,
    /// How it differs from the others: where in its turns it is, and how fast it goes through them.
    turns: [f32; 2],
    rate: f32,
    /// How gladly it follows a lure, and how far from one it circles, which way round.
    eager: f32,
    orbit: f32,
    size: f32,
    near: f32,
    tint: Tint,
    /// How startled it is, 0 to 1.
    fright: f32,
}

impl Light {
    fn new(rng: &mut Rng, span: Point) -> Self {
        // Most of them low, over the lake and in the reeds; a few high up.
        let high = rng.between(0.0, 1.0);
        let home = Point::new(rng.between(0.03, 0.97), 0.9 - 0.62 * high * high);
        let shy = rng.between(0.0, 1.0) < 0.22;
        let round = if rng.between(0.0, 1.0) < 0.7 {
            1.0
        } else {
            -1.0
        };
        let size = rng.between(0.0, 1.0);
        Self {
            at: home.times(span),
            speed: Point::default(),
            home,
            turns: [rng.between(0.0, TAU), rng.between(0.0, TAU)],
            rate: rng.between(0.55, 1.45),
            eager: if shy { 0.06 } else { rng.between(0.7, 1.0) },
            orbit: round * (0.035 + 0.235 * rng.between(0.0, 1.0)),
            size: 0.36 + 0.94 * size * size,
            near: rng.between(0.0, 1.0),
            tint: match rng.bits() % 100 {
                0..40 => Tint::Gold,
                40..76 => Tint::Amber,
                76..90 => Tint::Blue,
                _ => Tint::Pink,
            },
            fright: 0.0,
        }
    }

    /// Goes on by `long` seconds at `time`; `lure` is where it is drawn to, and how much.
    fn step(&mut self, time: f32, long: f32, span: Point, lure: Option<(Point, f32)>) {
        let [a, b] = self.turns;
        let turn = time * self.rate;
        let drift = Point::new(
            0.13 * (0.33 * turn + a).cos() + 0.028 * (1.21 * turn + b).sin(),
            0.075 * (0.47 * turn + b).sin() + 0.022 * (1.63 * turn + a).cos(),
        );
        let home = (self.home + drift).times(span);
        let mut push = (home - self.at) * 2.6 - self.speed * 2.5;
        if let Some((at, pull)) = lure {
            let pull = pull * self.eager * (1.0 - self.fright).powi(2);
            // Round the lure, on a ring that breathes and leans.
            let angle = a + 1.9 * turn * self.orbit.signum();
            let wide = self.orbit.abs() * (1.0 + 0.22 * (0.9 * turn + b).sin());
            let lean = 0.55 + 0.4 * (0.21 * turn + b).sin().abs();
            let ring = Point::new(angle.cos() * wide, (angle + 0.5 * b).sin() * wide * lean);
            let drawn = (at + ring - self.at) * (9.0 + 13.0 * self.rate) - self.speed * 6.4;
            push = push * (1.0 - pull) + drawn * pull;
        }
        // The flutter of something with wings.
        push += Point::new(
            (5.7 * turn + b).cos() + 0.6 * (9.1 * turn + a).sin(),
            (6.9 * turn + a).sin(),
        ) * 0.16;
        self.speed += push * long;
        self.at += self.speed * long;
        self.fright -= self.fright * 1.25 * long;
        let turned = |at: &mut f32, speed: &mut f32, far: f32| {
            let kept = at.clamp(EDGE, (far - EDGE).max(EDGE));
            if kept != *at {
                *at = kept;
                *speed *= -0.5;
            }
        };
        turned(&mut self.at.x, &mut self.speed.x, span.x);
        turned(&mut self.at.y, &mut self.speed.y, span.y);
    }

    /// From dark to bright and back, longer dim than bright; never quite out.
    fn bright(&self, time: f32) -> f32 {
        let wave = 0.5 + 0.5 * (1.7 * time * self.rate + self.turns[1]).sin();
        0.46 + 0.54 * wave * wave + 0.4 * self.fright
    }
}

/// The meadow and all that flies in it. Its places are in a length of its own, [`Canvas::unit`], and are the
/// canvas's pixels only on the way in and out.
#[derive(Debug, Clone)]
pub struct Meadow {
    canvas: Canvas,
    lights: Vec<Light>,
    lures: Vec<Lure>,
    ways: [bool; 4],
    rng: Rng,
    calm: bool,
    /// The time of the last picture, what of it no step took yet, and the lights' own time.
    then: Option<f64>,
    rest: f64,
    time: f32,
}

impl Meadow {
    /// A meadow at rest; `seed` says which of all there are.
    #[must_use]
    pub fn new(canvas: Canvas, seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let span = canvas.span();
        Self {
            canvas,
            lights: (0..LIGHTS).map(|_| Light::new(&mut rng, span)).collect(),
            lures: Vec::with_capacity(HANDS + 1),
            ways: [false; 4],
            rng,
            calm: false,
            then: None,
            rest: 0.0,
            time: 0.0,
        }
    }

    /// What it is drawn on.
    #[must_use]
    pub fn canvas(&self) -> Canvas {
        self.canvas
    }

    /// The canvas is another now: all stays at its place in the picture.
    pub fn resize(&mut self, canvas: Canvas) {
        let (from, to) = (self.canvas.span(), canvas.span());
        let by = Point::new(to.x / from.x, to.y / from.y);
        for light in &mut self.lights {
            light.at = light.at.times(by);
        }
        self.canvas = canvas;
        // Where the hands were says nothing any more.
        self.release();
    }

    /// Whether the person asked for less motion: all goes slowly, and nothing bursts.
    pub fn calm(&mut self, calm: bool) {
        self.calm = calm;
    }

    /// Lets go of every key.
    pub fn release_keys(&mut self) {
        self.ways = [false; 4];
    }

    /// Lets go of every key and hand.
    pub fn release(&mut self) {
        self.release_keys();
        for lure in &mut self.lures {
            lure.held = false;
            lure.gone = true;
        }
    }

    /// The time now, in seconds that only go on.
    pub fn advance(&mut self, now: f64) {
        let gone = now - self.then.unwrap_or(now);
        self.then = Some(now);
        self.rest += if gone.is_finite() {
            gone.clamp(0.0, PAUSE)
        } else {
            0.0
        };
        while self.rest >= f64::from(STEP) {
            self.rest -= f64::from(STEP);
            self.step();
        }
    }

    fn step(&mut self) {
        let span = self.canvas.span();
        self.lead(span);
        for index in 0..self.lures.len() {
            if self.lures[index].step() {
                self.scatter(self.lures[index].at, 0.7);
            }
        }
        self.lures.retain(|lure| !lure.over());
        let long = if self.calm { STEP * 0.4 } else { STEP };
        self.time += long;
        for (index, light) in self.lights.iter_mut().enumerate() {
            // Each hand has its share of them.
            let lure = self.lures.get(index % self.lures.len().max(1));
            light.step(self.time, long, span, lure.map(|lure| (lure.at, lure.pull)));
        }
    }

    /// The arrow keys' lure goes where they lead.
    fn lead(&mut self, span: Point) {
        let [left, right, up, down] = self.ways.map(|held| f32::from(u8::from(held)));
        let way = Point::new(right - left, down - up);
        if way == Point::default() {
            return;
        }
        let by = way * (0.85 * STEP / way.length());
        let lure = self.lure(Who::Keys, span * 0.5);
        let at = (lure.at + by).within(span);
        lure.go(at);
    }

    /// The lure that is `who`, made at `at` if there is none.
    fn lure(&mut self, who: Who, at: Point) -> &mut Lure {
        let index = self.lures.iter().position(|lure| lure.who == who);
        let index = index.unwrap_or_else(|| {
            self.lures.push(Lure::new(who, at));
            self.lures.len() - 1
        });
        &mut self.lures[index]
    }

    /// An arrow key goes down or up.
    pub fn arrow(&mut self, way: Way, down: bool) {
        self.ways[way as usize] = down;
        if down {
            let middle = self.canvas.span() * 0.5;
            let lure = self.lure(Who::Keys, middle);
            lure.wake(lure.at);
        }
    }

    /// Scatters them from where the keys or the hand last seen are, or else from the middle.
    pub fn startle(&mut self) {
        let keys = self.lures.iter().find(|lure| lure.who == Who::Keys);
        let from = keys.or(self.lures.last()).map(|lure| lure.at);
        self.scatter(from.unwrap_or(self.canvas.span() * 0.5), 1.0);
    }

    /// A hand did something.
    pub fn hand(&mut self, hand: Hand) {
        let at = hand.at * (1.0 / self.canvas.unit());
        if !(at.x.is_finite() && at.y.is_finite()) {
            return;
        }
        let who = Who::Hand(hand.id);
        let known = self.lures.iter().any(|lure| lure.who == who);
        let begins = hand.touch == Touch::Down || hand.touch == Touch::Move && !hand.finger;
        if !known && (!begins || self.lures.len() >= HANDS) {
            return;
        }
        let at = at.within(self.canvas.span());
        let lure = self.lure(who, at);
        if begins {
            lure.wake(at);
        }
        lure.go(at);
        match hand.touch {
            Touch::Down => lure.press(),
            Touch::Move => {}
            Touch::Up => {
                lure.gone = hand.finger;
                if lure.release() {
                    self.scatter(at, 1.0);
                }
            }
            Touch::Gone => {
                lure.gone = true;
                lure.held = false;
            }
        }
    }

    /// Startles the lights around a place, the nearer the more.
    fn scatter(&mut self, from: Point, force: f32) {
        let force = if self.calm { 0.25 * force } else { force };
        for light in &mut self.lights {
            let away = light.at - from;
            let far = away.length();
            let near = force / (1.0 + (far / 0.3).powi(4));
            // One that is right there goes anywhere.
            let any = self.rng.between(0.0, TAU);
            let any = Point::new(any.cos(), any.sin());
            let away = away * (1.0 / far.max(0.02)) + any * 0.35;
            light.speed += away * (near * self.rng.between(1.3, 2.7));
            light.fright = light.fright.max(near.min(1.0));
        }
    }

    /// The lights as they are now.
    pub fn lights(&self) -> impl ExactSizeIterator<Item = Seen> + '_ {
        let unit = self.canvas.unit();
        // Between two steps they fly on, so that they are smooth at any rate of pictures.
        let rest = self.rest as f32;
        let span = self.canvas.span();
        self.lights.iter().map(move |light| Seen {
            at: (light.at + light.speed * rest).within(span) * unit,
            speed: light.speed * unit,
            reach: 0.072 * light.size * (0.82 + 0.3 * light.near) * unit,
            bright: light.bright(self.time),
            near: light.near,
            tint: light.tint,
        })
    }

    /// Where the lights are drawn to, in the canvas's pixels, and how much, 0 to 1.
    pub fn lures(&self) -> impl Iterator<Item = (Point, f32)> + '_ {
        let unit = self.canvas.unit();
        self.lures
            .iter()
            .map(move |lure| (lure.at * unit, lure.pull))
    }

    /// The lights' own time, in seconds: slower where the person asked for less motion.
    #[must_use]
    pub fn time(&self) -> f32 {
        self.time
    }
}
