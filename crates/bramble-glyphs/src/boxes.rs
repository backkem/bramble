//! What has to fit its cell to the pixel: lines, blocks, braille, and signs of a line or two.

use crate::Pen;

/// The arms of U+2500 to U+257F, to the left, right, up and down: `0` none, `1` light, `2` heavy, `3` double. Dashed
/// lines, round corners and diagonals are drawn otherwise and have none here.
const ARMS: &[u8; 512] = b"\
1100220000110022000000000000000000000000000000000101020101020202\
1001200110022002011002100120022010102010102020200111021101210112\
0122022102120222101120111021101210222021201220221101210112012201\
1102210212022202111021101210221011202120122022201111211112112211\
1121111211222121122121121212222122122122122222220000000000000000\
3300003303010103030330011003300303100130033030101030303003110133\
0333301110333033330111033303331011303330331111333333000000000000\
0000000000000000100000100100000120000020020000021200001221000021";

impl Pen {
    /// Draws one of these; false if it is none.
    pub(crate) fn draw_box(&mut self, character: char) -> bool {
        let code = u32::from(character);
        let (width, height) = (self.across, self.height);
        // So many `parts` of a length.
        let of = |length: u16, part: u32, parts: u32| {
            ((u32::from(length) * part + parts / 2) / parts) as u16
        };
        match code {
            0x2500..=0x257f => self.lines(code),
            0x2580 => self.block(0, 0, width, of(height, 1, 2), 255),
            0x2581..=0x2588 => {
                let top = of(height, 0x2588 - code, 8);
                self.block(0, top, width, height, 255);
            }
            0x2589..=0x258f => self.block(0, 0, of(width, 0x2590 - code, 8), height, 255),
            0x2590 => self.block(of(width, 1, 2), 0, width, height, 255),
            0x2591..=0x2593 => {
                let shade = [64, 128, 192][(code - 0x2591) as usize];
                self.block(0, 0, width, height, shade);
            }
            0x2594 => self.block(0, 0, width, of(height, 1, 8).max(1), 255),
            0x2595 => self.block(width - of(width, 1, 8).max(1), 0, width, height, 255),
            0x2596..=0x259f => {
                // Upper left, upper right, lower left, lower right.
                let quarters =
                    b"\x02\x01\x08\x0b\x09\x0e\x0d\x04\x06\x07"[(code - 0x2596) as usize];
                let (x, y) = (of(width, 1, 2), of(height, 1, 2));
                for (bit, left, top, right, foot) in [
                    (8, 0, 0, x, y),
                    (4, x, 0, width, y),
                    (2, 0, y, x, height),
                    (1, x, y, width, height),
                ] {
                    if quarters & bit != 0 {
                        self.block(left, top, right, foot, 255);
                    }
                }
            }
            0x2800..=0x28ff => {
                let (wide, high) = (f32::from(width), f32::from(height));
                let size = wide * 0.13;
                for bit in 0..8 {
                    if code >> bit & 1 == 0 {
                        continue;
                    }
                    // Down the left, down the right, then the two at the foot.
                    let (column, row) = match bit {
                        0..=5 => (bit / 3, bit % 3),
                        _ => (bit - 6, 3),
                    };
                    let x = wide * (0.25 + 0.5 * column as f32);
                    let y = high * (0.5 + (row as f32 - 1.5) * 0.22);
                    self.round(x, y, size);
                }
            }
            // The scan lines of old terminals: at the top, above the middle, below it, at the foot.
            0x23ba..=0x23bd => {
                let top = of(
                    height - self.line,
                    [0, 1, 3, 4][(code - 0x23ba) as usize],
                    4,
                );
                self.block(0, top, width, top + self.line, 255);
            }
            // A bracket's foot, which stands before what a command answered.
            0x23bf => {
                let (x, y) = ((width - self.line) / 2, (height - self.line) / 2);
                self.block(x, 0, x + self.line, y + self.line, 255);
                self.block(x, y, width, y + self.line, 255);
            }
            // The triangles of status lines.
            0xe0b0 | 0xe0b2 => {
                let (wide, high) = (f32::from(width), f32::from(height));
                let (flat, tip) = if code == 0xe0b0 {
                    (0.0, wide)
                } else {
                    (wide, 0.0)
                };
                let corners = [(flat, 0.0), (tip, high / 2.0), (flat, high)];
                self.shape(&corners);
            }
            _ => return false,
        }
        true
    }

    fn lines(&mut self, code: u32) {
        let (width, height, line) = (self.across, self.height, self.line);
        let heavy = line + 2 * line.div_ceil(2);
        // Where a light line begins that goes through the middle.
        let (x, y) = ((width - line) / 2, (height - line) / 2);
        let more = (heavy - line) / 2;
        match code {
            0x2504..=0x250b | 0x254c..=0x254f => {
                let pieces = match code {
                    0x2504..=0x2507 => 3,
                    0x2508..=0x250b => 4,
                    _ => 2,
                };
                let (thick, off) = if code & 1 == 0 {
                    (line, 0)
                } else {
                    (heavy, more)
                };
                let down = code & 2 != 0 && code < 0x254c || code >= 0x254e;
                let length = if down { height } else { width };
                let gap = (length / (pieces * 3)).max(1);
                for piece in 0..pieces {
                    let from = piece * length / pieces + gap / 2;
                    let to = (piece + 1) * length / pieces - gap.div_ceil(2);
                    if down {
                        self.block(x - off, from, x - off + thick, to, 255);
                    } else {
                        self.block(from, y - off, to, y - off + thick, 255);
                    }
                }
            }
            0x256d..=0x2570 => {
                let half = f32::from(line) / 2.0;
                let (cx, cy) = (f32::from(x) + half, f32::from(y) + half);
                // Which way it goes on from the corner: to the right, and down.
                let (right, down) = match code {
                    0x256d => (1.0, 1.0),
                    0x256e => (-1.0, 1.0),
                    0x256f => (-1.0, -1.0),
                    _ => (1.0, -1.0),
                };
                // The pixel at the edge is straight again: it joins the next cell.
                let turn = cx.min(cy) - 0.5;
                self.each(|px, py| {
                    // As if to the right and down: a quarter of a circle, and straight on from where it ends.
                    let (dx, dy) = ((px - cx) * right, (py - cy) * down);
                    let off = match (dx < turn, dy < turn) {
                        (true, true) => (turn - (dx - turn).hypot(dy - turn)).abs(),
                        (true, false) => dx.abs(),
                        (false, true) => dy.abs(),
                        (false, false) => f32::MAX,
                    };
                    half + 0.5 - off
                });
            }
            0x2571..=0x2573 => {
                let (wide, high) = (f32::from(width), f32::from(height));
                let (long, half) = (wide.hypot(high), f32::from(line) / 2.0);
                self.each(|px, py| {
                    let rises = (px * high + py * wide - wide * high).abs() / long;
                    let falls = (px * high - py * wide).abs() / long;
                    half + 0.5
                        - match code {
                            0x2571 => rises,
                            0x2572 => falls,
                            _ => rises.min(falls),
                        }
                });
            }
            _ => {
                let arms = &ARMS[(code - 0x2500) as usize * 4..][..4];
                let arms = [
                    arms[0] - b'0',
                    arms[1] - b'0',
                    arms[2] - b'0',
                    arms[3] - b'0',
                ];
                for way in 0..4 {
                    self.arm(arms, way, (x, y), heavy);
                }
            }
        }
    }

    /// One arm: from where it meets those across it to the cell's edge.
    fn arm(&mut self, arms: [u8; 4], way: usize, (x, y): (u16, u16), heavy: u16) {
        let line = i32::from(self.line);
        let more = (i32::from(heavy) - line) / 2;
        let across = [arms[(way & 2) ^ 2], arms[(way & 2) ^ 3]];
        // Each of its lines: how far beside the middle, how thick, and how far from the middle it begins, on its own side.
        let begins = |on_side: Option<usize>| match (on_side, across) {
            // One of two lines: at the near line across if one goes off on its side, else around the far one.
            (Some(side), _) if across[side] == 3 => line,
            (Some(side), _) if across[1 - side] == 3 => -line,
            (None, [3, 3]) => line,
            (None, [3, _] | [_, 3]) => -line,
            (_, [2, _] | [_, 2]) => -more,
            _ => 0,
        };
        let lines: &[(i32, i32, i32)] = match arms[way] {
            1 => &[(0, line, begins(None))],
            2 => &[(-more, i32::from(heavy), begins(None))],
            3 => &[
                (-line, line, begins(Some(0))),
                (line, line, begins(Some(1))),
            ],
            _ => &[],
        };
        let (x, y) = (i32::from(x), i32::from(y));
        let (wide, high) = (i32::from(self.across), i32::from(self.height));
        for &(beside, thick, from) in lines {
            let (left, top, right, foot) = match way {
                0 => (0, y + beside, x - from + line, y + beside + thick),
                1 => (x + from, y + beside, wide, y + beside + thick),
                2 => (x + beside, 0, x + beside + thick, y - from + line),
                _ => (x + beside, y + from, x + beside + thick, high),
            };
            let at = |n: i32| n.max(0) as u16;
            self.block(at(left), at(top), at(right), at(foot), 255);
        }
    }

    fn block(&mut self, left: u16, top: u16, right: u16, foot: u16, shade: u8) {
        let width = usize::from(self.across);
        let columns = usize::from(left).min(width)..usize::from(right).min(width);
        if columns.is_empty() {
            return;
        }
        for y in top..foot.min(self.height) {
            self.coverage[usize::from(y) * width..][columns.clone()].fill(shade);
        }
    }

    /// Covers each pixel as much as said of its middle, where nothing covered it more.
    fn each(&mut self, how_much: impl Fn(f32, f32) -> f32) {
        for (y, row) in self
            .coverage
            .chunks_mut(usize::from(self.across))
            .enumerate()
        {
            for (x, pixel) in row.iter_mut().enumerate() {
                let much = how_much(x as f32 + 0.5, y as f32 + 0.5).clamp(0.0, 1.0);
                *pixel = (*pixel).max((much * 255.0 + 0.5) as u8);
            }
        }
    }

    fn round(&mut self, x: f32, y: f32, size: f32) {
        self.each(|px, py| size + 0.5 - (px - x).hypot(py - y));
    }

    fn shape(&mut self, corners: &[(f32, f32)]) {
        for (n, corner) in corners.iter().enumerate() {
            self.fill.line(*corner, corners[(n + 1) % corners.len()]);
        }
        self.fill
            .cover(usize::from(self.across), &mut self.coverage);
    }
}
