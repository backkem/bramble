//! Pictures made to break the library: finder patterns through a random map, with noise and strokes. This
//! is how it was found to panic (`geometry.rs`, `grid.rs`) and to take seconds; the wrapper is for that. For
//! the tests alone.

use crate::Picture;

/// Xorshift, so that a seed is a picture.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn within(&mut self, from: f64, to: f64) -> f64 {
        from + (to - from) * ((self.next() >> 11) as f64 / (1u64 << 53) as f64)
    }

    fn below(&mut self, n: usize) -> usize {
        self.next() as usize % n
    }
}

const WIDTH: usize = 320;
const HEIGHT: usize = 240;

/// The picture of `seed`.
pub fn picture(seed: u64) -> Picture {
    let r = &mut Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    r.next();
    let mut grey = vec![255u8; WIDTH * HEIGHT];
    let kind = r.below(4);
    let corners: Vec<(f64, f64)> = match kind {
        0 => {
            let s = r.within(12.0, 60.0);
            vec![(0.0, 0.0), (s, 0.0), (0.0, s)]
        }
        1 => (0..3 + r.below(6))
            .map(|_| (r.within(-10.0, 60.0), r.within(-10.0, 60.0)))
            .collect(),
        _ => {
            let s = r.within(9.0, 40.0);
            (0..9)
                .map(|i| (f64::from(i % 3) * s, f64::from(i / 3) * s))
                .collect()
        }
    };
    let (m, t, skew) = (r.within(1.2, 5.0), r.within(0.0, 6.3), r.within(-0.7, 0.7));
    let (a, b) = (m * t.cos(), -m * t.sin() + skew * m);
    let (c, d) = (m * t.sin(), m * t.cos());
    let (tx, ty) = (r.within(30.0, 250.0), r.within(20.0, 200.0));
    let (g, h) = (r.within(-0.02, 0.02), r.within(-0.02, 0.02));
    // Where on the page the pixel looks: x = (a u + b v + tx) / (g u + h v + 1), y likewise, undone.
    let page = |x: f64, y: f64| {
        let (p1, q1, r1) = (a - x * g, b - x * h, x - tx);
        let (p2, q2, r2) = (c - y * g, d - y * h, y - ty);
        let e = p1 * q2 - p2 * q1;
        (e.abs() >= 1e-9).then(|| ((r1 * q2 - r2 * q1) / e, (p1 * r2 - p2 * r1) / e))
    };
    for (i, pixel) in grey.iter_mut().enumerate() {
        let Some((u, v)) = page((i % WIDTH) as f64, (i / WIDTH) as f64) else {
            continue;
        };
        for (cu, cv) in &corners {
            let (x, y) = (u - cu, v - cv);
            if (0.0..7.0).contains(&x) && (0.0..7.0).contains(&y) {
                let (x, y) = (x as i32, y as i32);
                let ring = x == 0 || x == 6 || y == 0 || y == 6;
                let core = (2..5).contains(&x) && (2..5).contains(&y);
                *pixel = if ring || core { 0 } else { 255 };
            }
        }
        let (u, v) = (u.floor(), v.floor());
        if (kind == 0 || kind == 2) && v == 6.0 && u > 7.0 && u < 60.0 && u as i64 % 2 == 0 {
            *pixel = 0;
        }
    }
    for _ in 0..r.below(400) {
        let i = r.below(WIDTH * HEIGHT);
        grey[i] = r.below(256) as u8;
    }
    for _ in 0..r.below(4) {
        let (x, y) = (r.below(WIDTH), r.below(HEIGHT));
        let end = (x + 60).min(WIDTH);
        grey[y * WIDTH + x..y * WIDTH + end].fill(0);
    }
    Picture::new(WIDTH, HEIGHT, grey).expect("a picture")
}

/// The seeds below 160,000 whose pictures make the library panic: 72,124 in `geometry.rs`, the others in
/// `grid.rs`.
pub const PANIC: [u64; 10] = [
    4_940, 16_231, 47_828, 57_902, 72_124, 79_445, 86_206, 97_407, 119_766, 159_783,
];
