//! What stands still: the sky with its moon, the mountains, the lake, the pines and the reeds, as triangles.
//! It is made for one size of the canvas, at any shape of it: heights are parts of the canvas's height, and
//! what lies along the shore is spread over its width.

use super::colour::{Colour, hex};
use crate::rng::Rng;
use crate::{Canvas, Point};

/// Where the lake begins, as a part of the height.
pub(crate) const HORIZON: f32 = 0.693;
/// Where the moon stands, as parts of the canvas.
pub(crate) const MOON: Point = Point::new(0.75, 0.235);

/// The bytes of one corner of a triangle: its place, where in a round thing it is, its colour, and whether
/// that is one with an edge (0) or light that fades (1).
pub(crate) const CORNER: usize = 24;

/// How many rings of points a ridge has along it.
const ALONG: u16 = 360;

/// The triangles in the order they are drawn, in three parts, of which the lake is the second.
#[derive(Debug)]
pub(crate) struct Landscape {
    pub(crate) corners: Vec<u8>,
    /// How many corners there are up to the lake, and up to what stands before it.
    pub(crate) lake: u32,
    pub(crate) shore: u32,
    /// How many there are.
    pub(crate) all: u32,
}

/// Draws triangles; its places are the canvas's pixels.
struct Pen {
    corners: Vec<u8>,
    rng: Rng,
    /// The pines at the shore: the foot of each, how high it is, and its colour.
    pines: Vec<(Point, f32, Colour)>,
    size: Point,
    unit: f32,
    /// What a place is multiplied by to be where the GPU has it.
    to: Point,
}

fn mix(from: f32, to: f32, part: f32) -> f32 {
    from + (to - from) * part
}

impl Pen {
    fn count(&self) -> u32 {
        u32::try_from(self.corners.len() / CORNER).unwrap_or(u32::MAX)
    }

    fn chance(&mut self) -> f32 {
        self.rng.between(0.0, 1.0)
    }

    fn corner(&mut self, at: Point, within: [f32; 2], soft: f32, colour: Colour) {
        let place = [at.x * self.to.x - 1.0, 1.0 - at.y * self.to.y];
        for number in [place[0], place[1], within[0], within[1], soft] {
            self.corners.extend_from_slice(&number.to_le_bytes());
        }
        self.corners.extend_from_slice(&colour.bytes());
    }

    fn triangle(&mut self, corners: [(f32, f32); 3], colour: Colour) {
        for (x, y) in corners {
            self.corner(Point::new(x, y), [0.0; 2], 0.0, colour);
        }
    }

    /// A shape all of whose corners the first can see.
    fn fan(&mut self, from: (f32, f32), round: &[(f32, f32)], colour: Colour) {
        for pair in round.windows(2) {
            self.triangle([from, pair[0], pair[1]], colour);
        }
    }

    /// A piece between two upright lines, its colour going from the upper edge to the lower.
    fn upright(&mut self, left: (f32, f32, f32), right: (f32, f32, f32), colours: [Colour; 2]) {
        let [upper, lower] = colours;
        let corners = [
            (left.0, left.1, upper),
            (right.0, right.1, upper),
            (left.0, left.2, lower),
            (left.0, left.2, lower),
            (right.0, right.1, upper),
            (right.0, right.2, lower),
        ];
        for (x, y, colour) in corners {
            self.corner(Point::new(x, y), [0.0; 2], 0.0, colour);
        }
    }

    /// Bands over the whole width, their colours running into each other at these heights.
    fn bands(&mut self, stops: &[(f32, Colour)]) {
        for pair in stops.windows(2) {
            let (upper, lower) = (pair[0].0 * self.size.y, pair[1].0 * self.size.y);
            self.upright(
                (0.0, upper, lower),
                (self.size.x, upper, lower),
                [pair[0].1, pair[1].1],
            );
        }
    }

    fn round(&mut self, at: Point, radius: Point, soft: f32, colour: Colour) {
        // Room for the edge's one soft pixel.
        let out = if soft > 0.0 {
            1.0
        } else {
            1.0 + 1.0 / radius.x.min(radius.y).max(0.5)
        };
        let corner = |x: f32, y: f32| (at + radius.times(Point::new(x, y)), [x, y]);
        let square = [
            corner(-out, -out),
            corner(out, -out),
            corner(-out, out),
            corner(-out, out),
            corner(out, -out),
            corner(out, out),
        ];
        for (place, within) in square {
            self.corner(place, within, soft, colour);
        }
    }

    fn disc(&mut self, at: Point, radius: f32, colour: Colour) {
        // One smaller than a pixel is a fainter pixel, or it would come and go with where it stands.
        let shown = radius.max(0.6);
        let alpha = colour.0[3] * (radius / shown).powi(2);
        self.round(at, Point::new(shown, shown), 0.0, colour.at(alpha));
    }

    /// Light around a place.
    fn haze(&mut self, at: Point, radius: Point, colour: Colour) {
        self.round(at, radius, 1.0, colour);
    }

    /// All below a line that `at` gives for each part of the width.
    fn below(&mut self, at: impl Fn(f32) -> f32, foot: f32, colours: [Colour; 2]) {
        let mut last = at(0.0);
        for step in 1..=ALONG {
            let from = f32::from(step - 1) / f32::from(ALONG) * self.size.x;
            let part = f32::from(step) / f32::from(ALONG);
            let next = at(part);
            let to = part * self.size.x;
            self.upright((from, last, foot), (to, next, foot), colours);
            last = next;
        }
    }

    /// A pine from its foot, `tall` pixels high: branches in tiers, ragged below.
    fn pine(&mut self, foot: Point, tall: f32, colour: Colour) {
        let (x, y) = (foot.x, foot.y);
        self.triangle(
            [(x - tall * 0.02, y), (x, y - tall), (x + tall * 0.02, y)],
            colour,
        );
        for tier in 1..=11_u8 {
            let down = f32::from(tier) / 11.0;
            let top = y - tall + tall * down * 0.8;
            let (left, right) = (
                mix(0.85, 1.15, self.chance()),
                mix(0.85, 1.15, self.chance()),
            );
            let wide = tall * (down * 0.15 + 0.014);
            let base = top + tall * 0.07;
            let (left, right) = (wide * left, wide * right);
            self.fan(
                (x, top - tall * 0.18),
                &[
                    (x - left * 0.6, top),
                    (x - left, base + tall * 0.012),
                    (x - left * 0.52, base - tall * 0.012),
                    (x - left * 0.34, base + tall * 0.024),
                    (x, base),
                    (x + right * 0.4, base + tall * 0.026),
                    (x + right * 0.58, base - tall * 0.01),
                    (x + right, base + tall * 0.008),
                    (x + right * 0.6, top),
                ],
                colour,
            );
        }
    }

    /// A blade of grass or a reed that bends over by `lean`.
    fn blade(&mut self, foot: Point, tall: f32, lean: f32, thick: f32, colour: Colour) {
        let middle = (foot.x + lean * 0.3, foot.y - tall * 0.58);
        let tip = (foot.x + lean, foot.y - tall);
        let [left, right] = [-thick, thick].map(|by| (foot.x + by, foot.y));
        let [upper_left, upper_right] = [-0.6, 0.6].map(|by| (middle.0 + thick * by, middle.1));
        self.triangle([left, right, upper_left], colour);
        self.triangle([right, upper_right, upper_left], colour);
        self.triangle([upper_left, upper_right, tip], colour);
    }
}

/// How high the ridge that is `far` ridges behind the nearest stands at a part of the width: as a part of the
/// height, from above.
fn ridge(at: f32, far: f32) -> f32 {
    let which = 2.0 - far;
    0.638 - 0.076 * far
        + 0.041 * (13.0 * at + which * 2.0).sin()
        + 0.052 * (5.47 * at + which * 0.67).cos()
        + 0.010 * (41.0 * at + 5.0 * which).cos()
        + 0.005 * (106.0 * at).sin()
}

/// The upper edge of the near bank, in three bands from far to near.
fn bank(at: f32, band: f32) -> f32 {
    0.867 + band * 0.062 + 0.072 * (5.0 * at + 0.38 + band * 0.55).sin() - 0.095 * (5.8 * at).cos()
}

impl Landscape {
    pub(crate) fn new(canvas: Canvas) -> Self {
        let mut pen = Pen {
            corners: Vec::with_capacity(CORNER * 48_000),
            rng: Rng::new(446),
            pines: Vec::new(),
            size: Point::new(canvas.width, canvas.height),
            unit: canvas.unit(),
            to: Point::new(2.0 / canvas.width, 2.0 / canvas.height),
        };
        wood(&mut pen);
        sky(&mut pen);
        mountains(&mut pen);
        let lake = pen.count();
        water(&mut pen);
        let shore = pen.count();
        pines(&mut pen);
        reeds(&mut pen);
        Self {
            lake,
            shore,
            all: pen.count(),
            corners: pen.corners,
        }
    }
}

/// Where the pines stand at both ends of the lake, for them and for what the water shows of them.
fn wood(pen: &mut Pen) {
    let Point { x: w, y: h } = pen.size;
    for (edge, inward) in [(0.0, 1.0), (w, -1.0)] {
        for _ in 0..21 {
            let part = pen.chance() * 0.26;
            let foot = Point::new(edge + inward * w * part, (0.728 + 0.106 * part) * h);
            let tall = h * (0.12 + pen.chance() * 0.35) * (1.0 - part * 2.9);
            // The further out of the wood, the more of the evening is on it.
            let colour = if part > 0.14 {
                0x0019_1D49
            } else {
                0x0013_183E
            };
            pen.pines.push((foot, tall, hex(colour)));
        }
    }
}

fn sky(pen: &mut Pen) {
    let Point { x: w, y: h } = pen.size;
    pen.bands(&[
        (0.0, hex(0x0013_1535)),
        (HORIZON * 0.25, hex(0x0026_2357)),
        (HORIZON * 0.5, hex(0x004E_408D)),
        (HORIZON * 0.75, hex(0x0096_71BD)),
        (HORIZON, hex(0x00F4_9986)),
    ]);
    let moon = MOON.times(pen.size);
    let round = |radius: f32| Point::new(radius * h, radius * h);
    pen.haze(moon, round(0.47), hex(0x0067_6AD7).at(0.74));
    for _ in 0..230 {
        let at = Point::new(pen.chance() * w, pen.chance() * h * 0.56);
        let bright = pen.chance();
        let radius = h * (bright * bright * 0.0016 + 0.0005);
        let colour = if pen.chance() < 0.4 {
            hex(0x00ED_E7FF).at(0.62)
        } else {
            hex(0x00BE_BAFF).at(0.42)
        };
        pen.disc(at, radius, colour);
    }
    pen.haze(moon, round(0.21), hex(0x00FF_B468).at(0.66));
    pen.haze(moon, round(0.105), hex(0x00FF_CE98).at(0.8));
    pen.disc(moon, 0.042 * h, hex(0x00FF_F6D8));
    for (x, y, radius) in [
        (-0.35, -0.25, 0.3),
        (0.2, -0.42, 0.17),
        (0.32, 0.18, 0.26),
        (-0.2, 0.42, 0.2),
    ] {
        let at = moon + Point::new(x, y) * (0.042 * h);
        pen.haze(at, round(0.055 * radius), hex(0x00E2_B98C).at(0.22));
    }
}

fn mountains(pen: &mut Pen) {
    let Point { x: w, y: h } = pen.size;
    let colours = [0x0064_55A5, 0x003D_377C, 0x0021_275C].map(hex);
    for (far, colour) in [2.0, 1.0, 0.0].into_iter().zip(colours) {
        let line = |at: f32| ridge(at, far).min(HORIZON) * h;
        pen.below(line, (HORIZON + 0.002) * h, [colour, colour]);
        if far < 2.0 {
            for _ in 0..260 {
                let at = pen.chance();
                let tall = h * (0.014 + pen.chance().powi(3) * 0.056);
                let tall = if far > 0.0 { tall * 0.5 } else { tall };
                let foot = Point::new(at * w, line(at) + h * 0.006);
                pen.triangle(
                    [
                        (foot.x - 0.16 * tall, foot.y),
                        (foot.x, foot.y - tall),
                        (foot.x + 0.16 * tall, foot.y),
                    ],
                    colour,
                );
            }
        }
        // Mist lies between them.
        let mist = hex(0x00C9_86B4);
        pen.bands(&[
            (HORIZON - 0.12, mist.at(0.0)),
            (HORIZON + 0.002, mist.at(0.13)),
        ]);
    }
}

fn water(pen: &mut Pen) {
    let Point { x: w, y: h } = pen.size;
    let deep = 1.0 - HORIZON;
    pen.bands(&[
        (HORIZON, hex(0x00A6_76B1)),
        (HORIZON + deep / 3.0, hex(0x0047_417C)),
        (HORIZON + deep / 1.5, hex(0x0019_1841)),
        (1.0, hex(0x000D_0E2E)),
    ]);
    // The mountains stand in it upside down.
    let dark = hex(0x0021_275C);
    pen.below(
        |at| (HORIZON + (HORIZON - ridge(at, 0.0).min(HORIZON)) * 0.5) * h,
        HORIZON * h,
        [dark.at(0.1), dark.at(0.5)],
    );
    for index in 0..pen.pines.len() {
        let (foot, tall, colour) = pen.pines[index];
        let foot = Point::new(foot.x, 0.757 * h);
        pen.pine(foot, tall * -0.5, colour.at(0.3));
    }
    let moon = MOON.x * w;
    pen.haze(
        Point::new(moon, (HORIZON + 0.06) * h),
        Point::new(0.07 * h, 0.16 * h),
        hex(0x00FF_C48A).at(0.35),
    );
    for _ in 0..520 {
        let down = pen.chance();
        let x = pen.chance() * w;
        let is_lit = (x - moon).abs() < h * (0.019 + 0.085 * down);
        let colour = if is_lit {
            hex(0x00FF_CD8E).at(0.6)
        } else if pen.chance() < 0.5 {
            hex(0x00B5_7FD9).at(0.24)
        } else {
            hex(0x00FF_B6A4).at(0.22)
        };
        let long = h * (0.004 + pen.chance() * 0.05) * (0.4 + down);
        let thick = h * (0.0006 + 0.0022 * pen.chance() * (0.3 + down));
        let at = Point::new(x, (HORIZON + 0.004 + down * 0.236) * h);
        pen.round(at, Point::new(long, thick.max(0.5)), 1.0, colour);
    }
    // Where it meets the far shore.
    let mist = hex(0x00E0_9DB4);
    pen.bands(&[(HORIZON, mist.at(0.34)), (HORIZON + 0.035, mist.at(0.0))]);
}

fn pines(pen: &mut Pen) {
    let Point { x: w, y: h } = pen.size;
    for (foot, tall, colour) in std::mem::take(&mut pen.pines) {
        pen.pine(foot, tall, colour);
    }
    for (edge, inward) in [(0.0, 1.0), (w, -1.0)] {
        let at = |across: f32, down: f32| (edge + inward * w * across, down * h);
        pen.fan(
            at(0.0, 0.76),
            &[
                at(0.0, 0.645),
                at(0.06, 0.688),
                at(0.12, 0.72),
                at(0.2, 0.742),
                at(0.27, 0.752),
                at(0.3, 0.7545),
                at(0.24, 0.758),
                at(0.17, 0.765),
                at(0.13, 0.785),
                at(0.1, 0.83),
                at(0.09, 1.0),
                at(0.0, 1.0),
            ],
            hex(0x0010_1637),
        );
    }
}

fn reeds(pen: &mut Pen) {
    let Point { x: w, y: h } = pen.size;
    let bands = [
        (0.0, 0x0020_2252, 0x00B5_8FCE, 0.0),
        (1.0, 0x0015_163C, 0x006D_59A7, 0.06),
        (2.0, 0x000C_0F29, 0x006D_59A7, 0.12),
    ];
    // As many as stand close at this width.
    let thick = 0.003 * pen.unit;
    let many = (245.0 * (w / h).clamp(0.6, 2.6)) as u16;
    for (band, colour, seeds, taller) in bands {
        let colour = hex(colour);
        pen.below(|at| bank(at, band) * h, h, [colour, hex(0x000A_0C24)]);
        for _ in 0..many {
            let at = pen.chance();
            let foot = Point::new(at * w, (bank(at, band) + 0.014) * h);
            let lean = (pen.chance() - 0.5) * 0.05 * h;
            let tall = (0.02 + pen.chance().powi(3) * (0.104 + taller)) * h;
            pen.blade(foot, tall, lean, thick, colour);
            if pen.chance() < 0.15 {
                let tip = foot + Point::new(lean, -tall);
                pen.disc(tip, 0.0026 * h, hex(seeds).at(0.6));
            }
        }
    }
}
