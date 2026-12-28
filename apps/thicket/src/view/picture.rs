//! What the game looks like at a moment: nothing but what the rules say, turned into shapes.

use super::colour::{Palette, Tone};
use super::paint::Shapes;
use crate::{Berry, End, Joint, Phase, Play, Point, sizes};
use std::f32::consts::{PI, TAU};

/// The drops of a berry, by its radius: rows that narrow downwards.
const DROPS: [(f32, f32); 13] = [
    (-0.44, -0.52),
    (0.44, -0.52),
    (0.0, -0.60),
    (-0.72, -0.10),
    (0.72, -0.10),
    (-0.25, -0.14),
    (0.25, -0.14),
    (-0.50, 0.34),
    (0.50, 0.34),
    (0.0, 0.32),
    (-0.24, 0.74),
    (0.24, 0.74),
    (0.0, 0.90),
];

/// From 0 at `low` to 1 at `high`, soft at both.
fn smooth(low: f32, high: f32, at: f32) -> f32 {
    let part = ((at - low) / (high - low)).clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

/// A number from 0 to 1 that belongs to `mark`, another for each `which`.
fn chance(mark: u32, which: u32) -> f32 {
    let mut bits = mark.wrapping_mul(0x9E37_79B9) ^ which.wrapping_mul(0x85EB_CA6B);
    bits = (bits ^ (bits >> 15)).wrapping_mul(0x2C1B_3C6D);
    bits ^= bits >> 13;
    (bits >> 8) as f32 / 16_777_216.0
}

/// Where the pen is: the field's own measures to the canvas's pixels.
struct Pen<'a> {
    shapes: &'a mut Shapes,
    corner: Point,
    unit: f32,
}

impl Pen<'_> {
    fn at(&self, place: Point) -> Point {
        self.corner + place * self.unit
    }

    fn ends(&self, from: Point, to: Point) -> [Point; 2] {
        [self.at(from), self.at(to)]
    }
}

/// A joint of the stem as it is drawn.
#[derive(Clone, Copy)]
struct Knot {
    joint: Joint,
    /// Towards the tip.
    way: Point,
    radius: f32,
    /// How far it has withered.
    dry: f32,
}

/// Fills `shapes` with the picture of `play`; `calm`, without what only moves for show.
pub(crate) fn draw(play: &Play, palette: &Palette, calm: bool, shapes: &mut Shapes) {
    shapes.clear();
    let (corner, unit) = play.placed();
    let mut pen = Pen {
        shapes,
        corner,
        unit,
    };
    let knots = knots(play);
    let seconds = play.round().seconds() as f32;
    grass(&mut pen, play, palette);
    frame(&mut pen, play, palette);
    // Shadows first: one flat colour, so where two meet nothing shows.
    let fall = Point::new(0.45, 0.9);
    for pair in knots.windows(2) {
        let ends = pen.ends(pair[0].joint.at + fall, pair[1].joint.at + fall);
        let radii = [pair[0].radius * unit, pair[1].radius * unit];
        pen.shapes.flat(ends, radii, palette.shadow, 1.0);
    }
    for berry in play.round().berries() {
        let at = pen.at(berry.at + fall * 1.2);
        let radius = sizes::BERRY * 0.98 * unit * grown(seconds - berry.born as f32);
        pen.shapes.flat([at, at], [radius; 2], palette.shadow, 1.0);
    }
    for knot in knots.iter().rev() {
        leaf(&mut pen, knot, play, palette);
    }
    for knot in knots.iter().rev() {
        thorn(&mut pen, knot, palette);
    }
    // From the root, so that what is newer lies above.
    for pair in knots.windows(2).rev() {
        let ends = pen.ends(pair[0].joint.at, pair[1].joint.at);
        let young = 1.0 - smooth(3.0, 20.0, pair[0].joint.along);
        let tone = palette
            .cane
            .mix(palette.green, young * 0.85)
            .mix(palette.dry, pair[0].dry);
        let radii = [pair[0].radius * unit, pair[1].radius * unit];
        pen.shapes.stem(ends, radii, tone);
    }
    bud(&mut pen, &knots, play, palette);
    for (index, one) in play.round().berries().iter().enumerate() {
        berry(&mut pen, one, index, seconds, palette);
    }
    for eaten in play.round().eaten().iter().filter(|_| !calm) {
        burst(
            &mut pen,
            &eaten.berry,
            seconds - eaten.when as f32,
            palette.ripe,
        );
    }
    if let Phase::Over { at, end } = play.round().phase() {
        hurt(&mut pen, play, seconds - at as f32, end, palette);
    }
}

/// The joints from the tip, as far as the sprout has risen.
fn knots(play: &Play) -> Vec<Knot> {
    let round = play.round();
    let seconds = round.seconds();
    let length = round.length();
    let withered = play.withered();
    let hidden = length * (1.0 - smooth(0.0, 1.0, play.risen()));
    let joints: Vec<Joint> = round.vine().filter(|joint| joint.along >= hidden).collect();
    let mut knots = Vec::with_capacity(joints.len());
    for (index, joint) in joints.iter().enumerate() {
        let newer = joints[index.saturating_sub(1)].at;
        let older = joints[(index + 1).min(joints.len() - 1)].at;
        let way = newer - older;
        let way = way * (1.0 / way.length().max(1e-3));
        let along = joint.along - hidden;
        let mut radius = 0.62 + 0.38 * smooth(0.0, 9.0, along);
        radius *= 0.45 + 0.55 * smooth(0.0, 7.0, length - joint.along);
        // What was eaten goes down the stem.
        for eaten in round.eaten() {
            let age = (seconds - eaten.when) as f32;
            let off = (joint.along - age * 46.0) / 2.6;
            radius += 0.75 * (1.0 - age / 1.5).max(0.0) * (-off * off).exp();
        }
        let dry = (withered * 1.7 - 0.7 * joint.along / length).clamp(0.0, 1.0);
        knots.push(Knot {
            joint: *joint,
            way,
            radius: radius * sizes::VINE * (1.0 - 0.25 * dry),
            dry,
        });
    }
    knots
}

/// The line around the field, and its warning where the tip comes near.
fn frame(pen: &mut Pen<'_>, play: &Play, palette: &Palette) {
    let field = play.round().field();
    let scale = play.canvas().scale;
    let line = 0.75 * scale;
    let round = 3.0;
    let (tip, way) = play.round().tip();
    let near = [
        Point::new(0.0, tip.y),
        Point::new(field.width, tip.y),
        Point::new(tip.x, 0.0),
        Point::new(tip.x, field.height),
    ];
    if play.round().phase() == Phase::Growing {
        for place in near {
            let to = place - tip;
            let distance = to.length();
            // Only an edge the tip grows towards.
            let heading = (to.x * way.x + to.y * way.y) / distance.max(0.1);
            let danger = (1.0 - smooth(4.0, 20.0, distance)) * smooth(0.0, 0.5, heading);
            if danger > 0.0 {
                let along = if to.x.abs() > to.y.abs() {
                    Point::new(0.0, 5.0)
                } else {
                    Point::new(5.0, 0.0)
                };
                let ends = pen.ends(place - along, place + along);
                let colour = palette.turn.base;
                pen.shapes.glow(ends, 5.0 * pen.unit, colour, 0.55 * danger);
            }
        }
    }
    let (width, height) = (field.width, field.height);
    for (from, to) in [
        ((round, 0.0), (width - round, 0.0)),
        ((round, height), (width - round, height)),
        ((0.0, round), (0.0, height - round)),
        ((width, round), (width, height - round)),
    ] {
        let ends = pen.ends(Point::new(from.0, from.1), Point::new(to.0, to.1));
        pen.shapes.flat(ends, [line; 2], palette.rule, 1.0);
    }
    for (x, y) in [(0.0, 0.0), (width, 0.0), (0.0, height), (width, height)] {
        let corner = Point::new(x, y);
        let to_middle = Point::new(
            if x > 0.0 { -round } else { round },
            if y > 0.0 { -round } else { round },
        );
        let middle = pen.at(corner + to_middle);
        let corner = pen.at(corner);
        pen.shapes.quarter(middle, corner, line, palette.rule);
    }
}

fn turned(way: Point, by: f32) -> Point {
    let (sin, cos) = by.sin_cos();
    Point::new(way.x * cos - way.y * sin, way.x * sin + way.y * cos)
}

/// A leaf of three, where one belongs.
fn leaf(pen: &mut Pen<'_>, knot: &Knot, play: &Play, palette: &Palette) {
    let number = knot.joint.number;
    if !number.is_multiple_of(6) {
        return;
    }
    let along = knot.joint.along;
    let size = smooth(3.0, 13.0, along)
        * smooth(0.0, 6.0, play.round().length() - along)
        * (0.8 + 0.4 * chance(number, 1))
        * (1.0 - 0.35 * knot.dry);
    if size < 0.05 {
        return;
    }
    let side = if number.is_multiple_of(12) { 1.0 } else { -1.0 };
    let sway = (play.round().seconds() as f32 * 1.7 + number as f32).sin() * 0.07;
    // Dry, it hangs back along the stem.
    let angle = side * (0.95 + 0.25 * chance(number, 2) + knot.dry * 0.8) + sway;
    let way = turned(knot.way, angle);
    let foot = knot.joint.at + way * (sizes::VINE * 0.6);
    let fork = foot + way * (1.5 * size);
    let stalk = palette
        .cane
        .mix(palette.green, 0.5)
        .mix(palette.dry, knot.dry);
    let thin = [0.32 * pen.unit; 2];
    let ends = pen.ends(knot.joint.at, fork);
    pen.shapes.stem(ends, thin, stalk);
    let tone = palette
        .green
        .mix(palette.cane, 0.15 + 0.35 * chance(number, 3))
        .mix(palette.dry, knot.dry);
    for (turn, long) in [(0.95, 2.6), (-0.95, 2.6), (0.0, 3.3)] {
        let way = turned(way, turn);
        let from = fork + way * 0.1;
        let ends = pen.ends(from, from + way * (long * size));
        pen.shapes.leaf(ends, 0.36 * long * size * pen.unit, tone);
    }
}

fn thorn(pen: &mut Pen<'_>, knot: &Knot, palette: &Palette) {
    let number = knot.joint.number;
    if number % 3 != 1 || knot.joint.along < 4.0 {
        return;
    }
    let side = if number.is_multiple_of(2) { 1.0 } else { -1.0 };
    let size = smooth(4.0, 12.0, knot.joint.along) * (0.75 + 0.5 * chance(number, 4));
    // Thorns point back, to hold on.
    let way = turned(knot.way, side * 1.9);
    let foot = knot.joint.at + way * (knot.radius * 0.7);
    let ends = pen.ends(foot, foot + way * (1.25 * size));
    let colour = palette.thorn.mix(palette.dry.shade, knot.dry);
    let tone = Tone {
        light: colour,
        base: colour,
        shade: palette.thorn.mix(palette.cane.shade, 0.5),
    };
    pen.shapes
        .stem(ends, [0.42 * pen.unit, 0.06 * pen.unit], tone);
}

/// The tip: two small leaves that open as it goes, and the bud between them, turned to where it is steered.
fn bud(pen: &mut Pen<'_>, knots: &[Knot], play: &Play, palette: &Palette) {
    let Some(knot) = knots.first() else { return };
    let seconds = play.round().seconds() as f32;
    let tone = palette.green.mix(palette.dry, knot.dry);
    let way = if knots.len() > 1 {
        knot.way
    } else {
        Point::new(0.0, -1.0)
    };
    let way = turned(way, play.round().lean());
    for side in [1.0, -1.0] {
        let open = 0.62 + 0.08 * (seconds * 5.0).sin() + knot.dry * 1.4;
        let way = turned(way, side * open);
        let ends = pen.ends(knot.joint.at, knot.joint.at + way * 3.1);
        pen.shapes.leaf(ends, 0.85 * pen.unit, tone);
    }
    let bud = Tone {
        light: tone.light,
        base: tone.base.mix(tone.light, 0.35),
        shade: tone.shade,
    };
    let ends = pen.ends(knot.joint.at, knot.joint.at + way * 1.1);
    pen.shapes
        .stem(ends, [0.86 * pen.unit, 0.4 * pen.unit], bud);
}

/// How big something is that came `age` seconds ago: a little too big first.
fn grown(age: f32) -> f32 {
    let part = (age / 0.45).clamp(0.0, 1.0);
    let back = part - 1.0;
    1.0 + 2.7 * back * back * back + 1.7 * back * back
}

fn berry(pen: &mut Pen<'_>, berry: &Berry, index: usize, seconds: f32, palette: &Palette) {
    let age = seconds - berry.born as f32;
    let lean =
        (chance(berry.mark, 1) - 0.5) * 0.5 + (seconds * 1.3 + index as f32 * 2.0).sin() * 0.05;
    let radius = sizes::BERRY * 0.92 * grown(age);
    let place = |x: f32, y: f32| berry.at + turned(Point::new(x, y) * radius, lean);
    // A flower that falls apart into five petals as the berry comes.
    let petals = 1.0 - smooth(0.5, 1.1, age);
    if petals > 0.0 {
        for petal in 0..5 {
            let way = Point::toward(petal as f32 * TAU / 5.0 + lean - PI / 2.0);
            let out = 0.75 + (1.0 - petals) * 1.3;
            let at = pen.at(berry.at + way * (radius * out));
            let size = radius * 0.5 * pen.unit;
            pen.shapes.drop(at, size, palette.petal, 0.0, petals);
        }
    }
    // Each berry turns in its own time.
    let slow = 0.8 + 0.5 * chance(berry.mark, 2);
    let tone = palette
        .green
        .mix(palette.turn, smooth(0.9, 2.2, age * slow))
        .mix(palette.ripe, smooth(2.6, 4.6, age * slow));
    let behind = [pen.at(place(0.0, -0.2)), pen.at(place(0.0, 0.42))];
    let radii = [0.72 * radius * pen.unit, 0.5 * radius * pen.unit];
    pen.shapes.flat(behind, radii, tone.shade, 1.0);
    for (which, (x, y)) in DROPS.into_iter().enumerate() {
        // No two drops alike, and the lower ones darker.
        let own = chance(berry.mark, 8 + which as u32) - 0.5;
        let tone = Tone {
            light: tone.light,
            base: tone.base.mix(tone.shade, 0.12 + 0.18 * y + 0.2 * own),
            shade: tone.shade,
        };
        let at = pen.at(place(x, y));
        let size = (0.335 + 0.03 * own) * radius * pen.unit;
        pen.shapes.drop(at, size, tone, 0.6, 1.0);
    }
    for turn in [-0.85, 0.85, 0.0] {
        let foot = place(0.0, -0.72);
        let way = turned(Point::new(0.0, -1.0), lean + turn);
        let ends = pen.ends(foot, foot + way * (0.62 * radius));
        pen.shapes
            .leaf(ends, 0.17 * radius * pen.unit, palette.green);
    }
}

/// Drops that fly from a berry that was eaten.
fn burst(pen: &mut Pen<'_>, berry: &Berry, age: f32, tone: Tone) {
    let part = age / 0.6;
    if part >= 1.0 {
        return;
    }
    let far = 1.0 - (1.0 - part) * (1.0 - part);
    for which in 0..10 {
        let turn = (which as f32 + chance(berry.mark, 30 + which)) * TAU / 10.0;
        let reach = sizes::BERRY * (0.7 + far * (1.2 + 1.3 * chance(berry.mark, 50 + which)));
        let at = pen.at(berry.at + Point::toward(turn) * reach);
        let size = (0.35 + 0.45 * chance(berry.mark, 70 + which)) * (1.0 - part);
        pen.shapes.drop(at, size * pen.unit, tone, 0.6, 1.0);
    }
}

/// Where the round ended.
fn hurt(pen: &mut Pen<'_>, play: &Play, age: f32, end: End, palette: &Palette) {
    let part = age / 0.7;
    if part >= 1.0 {
        return;
    }
    let (tip, way) = play.round().tip();
    let reach = if end == End::Edge { 9.0 } else { 7.0 };
    let at = pen.at(tip + way * sizes::VINE);
    let reach = reach * (0.4 + 0.6 * part) * pen.unit;
    let colour = palette.turn.base;
    pen.shapes.glow([at, at], reach, colour, 0.8 * (1.0 - part));
}

/// Tufts on the ground, hardly there: something for the eye to measure the vine's way by.
fn grass(pen: &mut Pen<'_>, play: &Play, palette: &Palette) {
    let field = play.round().field();
    // A place in each cell of a grid, so that they are spread but in no rows.
    let across = (field.width / 22.0).round().max(1.0);
    let down = (field.height / 22.0).round().max(1.0);
    for cell in 0..(across * down) as u32 {
        let (x, y) = (cell as f32 % across, (cell as f32 / across).floor());
        let foot = Point::new(
            (x + 0.2 + 0.6 * chance(cell, 90)) * field.width / across,
            (y + 0.2 + 0.6 * chance(cell, 91)) * field.height / down,
        );
        let colour = palette.shadow.mix(palette.green.base, 0.18);
        for blade in -1..=1 {
            let lean = blade as f32 * 0.5 + (chance(cell, 92) - 0.5) * 0.4;
            let way = turned(Point::new(0.0, -1.0), lean);
            let long = 1.5 + chance(cell, 93) - 0.5 * (blade as f32).abs();
            let ends = pen.ends(foot, foot + way * long);
            let radii = [0.2 * pen.unit, 0.08 * pen.unit];
            pen.shapes.flat(ends, radii, colour, 1.0);
        }
    }
}
