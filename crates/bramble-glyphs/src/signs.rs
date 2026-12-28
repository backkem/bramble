//! Signs that programs of a terminal like and the font lacks: borrowed from one that looks alike, or drawn.

use crate::Pen;
use std::f32::consts::{PI, TAU};

/// The one of the font that stands in for another.
pub(crate) const fn alike(character: char) -> char {
    match character {
        '⏺' | '⚫' => '●',
        '✔' => '✓',
        '✘' | '✕' | '✖' => '✗',
        '◻' | '▢' => '□',
        '◼' | '⏹' => '■',
        '⏵' => '▶',
        '⏴' => '◀',
        '‣' => '▸',
        '↵' => '⏎',
        '♦' => '◆',
        'ℹ' => 'i',
        '∗' => '*',
        _ => character,
    }
}

impl Pen {
    /// Draws one of these; false if it is none.
    pub(crate) fn draw_sign(&mut self, character: char) -> bool {
        let line = f32::from(self.line);
        let half = f32::from(self.width) / 2.0;
        let (x, y) = (
            f32::from(self.across) / 2.0,
            self.baseline - self.large / 2.0,
        );
        // What a square and a circle of the font reach from the middle.
        let reach = half * 0.86;
        match character {
            '✢' => self.star((x, y), 4, reach, (0.5, 1.2)),
            '✳' | '✱' | '✲' => self.star((x, y), 8, reach, (0.9, 0.9)),
            '✻' | '✼' => self.star((x, y), 8, reach, (0.4, 1.3)),
            '✽' | '❋' | '✺' => self.star((x, y), 6, reach, (0.8, 2.4)),
            '★' | '☆' => {
                self.pentagram((x, y), half, 1.0);
                if character == '☆' {
                    self.pentagram((x, y), half - 1.9 * line, -1.0);
                }
            }
            '⏸' => {
                let (from, to) = (half * 0.2, half * 0.62);
                for (left, right) in [(x - to, x - from), (x + from, x + to)] {
                    self.fill.rectangle(left, y - reach, right, y + reach);
                }
            }
            '◐' | '◑' | '◒' | '◓' => {
                let from = match character {
                    '◐' => PI / 2.0,
                    '◑' => -PI / 2.0,
                    '◒' => 0.0,
                    _ => PI,
                };
                self.arc((x, y), reach, 0.0, TAU);
                self.arc((x, y), reach - line, TAU, 0.0);
                self.arc((x, y), reach - line, from, from + PI);
            }
            '☐' | '☑' | '☒' => {
                self.fill
                    .rectangle(x - reach, y - reach, x + reach, y + reach);
                let within = reach - line;
                self.fill
                    .rectangle(x + within, y - within, x - within, y + within);
                let at = |across: f32, down: f32| (x + across * within, y + down * within);
                if character == '☑' {
                    self.stroke(at(-0.5, 0.0), at(-0.1, 0.45));
                    self.stroke(at(-0.1, 0.45), at(0.55, -0.45));
                } else if character == '☒' {
                    self.stroke(at(-0.5, -0.5), at(0.5, 0.5));
                    self.stroke(at(-0.5, 0.5), at(0.5, -0.5));
                }
            }
            '☰' => {
                for down in [-0.8, 0.0, 0.8] {
                    let y = (y + down * reach - line / 2.0).round();
                    self.fill.rectangle(x - reach, y, x + reach, y + line);
                }
            }
            '⧉' => {
                let (small, step) = (reach * 0.75, reach * 0.25);
                for (x, y) in [(x - step, y + step), (x + step, y - step)] {
                    self.fill
                        .rectangle(x - small, y - small, x + small, y + small);
                    let small = small - line;
                    self.fill
                        .rectangle(x + small, y - small, x - small, y + small);
                }
            }
            '♥' => {
                let round = half * 0.45;
                self.arc((x - round, y - round * 0.5), round, PI, TAU);
                self.arc((x + round, y - round * 0.5), round, PI, TAU);
                let top = y - round * 0.5;
                self.polygon(&[
                    (x - 2.0 * round, top),
                    (x + 2.0 * round, top),
                    (x, y + reach),
                ]);
            }
            _ => return false,
        }
        true
    }

    fn polygon(&mut self, corners: &[(f32, f32)]) {
        for (n, corner) in corners.iter().enumerate() {
            self.fill.line(*corner, corners[(n + 1) % corners.len()]);
        }
    }

    /// Spokes from the middle, so many lines thick there and at their ends.
    fn star(&mut self, (x, y): (f32, f32), spokes: u16, reach: f32, (thin, thick): (f32, f32)) {
        let line = f32::from(self.line) / 2.0;
        for spoke in 0..spokes {
            let (sin, cos) = (TAU * f32::from(spoke) / f32::from(spokes) - PI / 2.0).sin_cos();
            let at = |along: f32, beside: f32| {
                (
                    x + along * cos - beside * sin,
                    y + along * sin + beside * cos,
                )
            };
            let (near, far) = (thin * line, thick * line);
            let end = reach - far * 0.4;
            self.polygon(&[
                at(0.0, -near),
                at(end, -far),
                at(reach, 0.0),
                at(end, far),
                at(0.0, near),
            ]);
        }
    }

    fn pentagram(&mut self, (x, y): (f32, f32), reach: f32, way: f32) {
        let corner = |n: usize| {
            let far = if n.is_multiple_of(2) {
                reach
            } else {
                reach * 0.42
            };
            let (sin, cos) = (way * PI * n as f32 / 5.0).sin_cos();
            (x + far * sin, y - far * cos)
        };
        let corners: [(f32, f32); 10] = std::array::from_fn(corner);
        self.polygon(&corners);
    }

    /// A part of a circle and the line that closes it. Backwards it takes out.
    fn arc(&mut self, (x, y): (f32, f32), reach: f32, from: f32, to: f32) {
        const PARTS: u16 = 48;
        let at = |n: u16| {
            let (sin, cos) = (from + (to - from) * f32::from(n) / f32::from(PARTS)).sin_cos();
            (x + reach * cos, y + reach * sin)
        };
        for n in 0..PARTS {
            self.fill.line(at(n), at(n + 1));
        }
        self.fill.line(at(PARTS), at(0));
    }

    fn stroke(&mut self, from: (f32, f32), to: (f32, f32)) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let part = f32::from(self.line) / 2.0 / dx.hypot(dy);
        let (dx, dy) = (dx * part, dy * part);
        self.polygon(&[
            (from.0 + dy, from.1 - dx),
            (to.0 + dy, to.1 - dx),
            (to.0 - dy, to.1 + dx),
            (from.0 - dy, from.1 + dx),
        ]);
    }
}
