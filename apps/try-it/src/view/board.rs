//! Where everything stands, and how it is drawn.

use super::colour::{Colour, ON_BUTTON, Palette, Tone};
use super::paint::Shapes;
use crate::{Line, letters};

/// A part of the picture, in its pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Place {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl Place {
    pub(crate) fn has(&self, x: f32, y: f32) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }

    fn middle(&self) -> f32 {
        self.y + self.height / 2.0
    }
}

/// How tall everything is, in points: it is made smaller where there is less room, as above a keyboard.
const TALL: f32 = 410.0;
const WIDE: f32 = 440.0;

/// Where everything stands.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Board {
    /// Pixels to a point.
    point: f32,
    pub(crate) line: Place,
    pub(crate) sound: Place,
    pub(crate) record: Place,
    wave: Place,
    /// What stands beneath the wave is written on this line.
    words: f32,
}

impl Board {
    /// Lays everything in the part of a picture that nothing of the host's covers.
    pub(crate) fn new(free: Place, scale: f32) -> Self {
        let least = |a: f32, b: f32| if a < b { a } else { b };
        let point = least(scale, least(free.height / TALL, free.width / 240.0)).max(0.1);
        let width = least(WIDE * scale.max(point), free.width - 40.0 * point);
        let x = free.x + (free.width - width) / 2.0;
        let top = free.y + (free.height - TALL * point) / 2.0;
        let place = |y: f32, height: f32| Place {
            x,
            y: top + y * point,
            width,
            height: height * point,
        };
        Self {
            point,
            line: place(16.0, 60.0),
            sound: place(104.0, 68.0),
            record: place(190.0, 68.0),
            wave: place(286.0, 72.0),
            words: top + 392.0 * point,
        }
    }

    /// Pixels to a letter's unit in the line, and how far the text is moved so that its caret is in sight.
    fn writes(&self, line: &Line) -> (f32, f32) {
        let unit = 1.3 * self.point;
        let caret = self.along(line, line.selected().end) * unit;
        let room = self.line.width - 44.0 * self.point;
        (unit, (caret - room).max(0.0))
    }

    /// How far into the text a place is, in units.
    fn along(&self, line: &Line, place: u32) -> f32 {
        let before = line.characters_before(place);
        line.text()
            .chars()
            .take(before)
            .map(|one| letters::letter(one).0)
            .sum()
    }

    /// The character that a finger at `x` is before.
    pub(crate) fn touched(&self, line: &Line, x: f32) -> usize {
        let (unit, moved) = self.writes(line);
        let mut at = self.line.x + 22.0 * self.point - moved;
        for (index, character) in line.text().chars().enumerate() {
            let wide = letters::letter(character).0 * unit;
            if x < at + wide / 2.0 {
                return index;
            }
            at += wide;
        }
        line.text().chars().count()
    }

    pub(crate) fn caret(&self, line: &Line) -> Place {
        let (unit, moved) = self.writes(line);
        let x =
            self.line.x + 22.0 * self.point - moved + self.along(line, line.selected().end) * unit;
        Place {
            x: x - 0.22 * letters::TALL * unit,
            y: self.line.middle() - 0.8 * letters::TALL * unit,
            width: 2.0 * self.point,
            height: 1.6 * letters::TALL * unit,
        }
    }
}

/// Writes `text` from `x` on, on the line at `y`.
fn write(
    shapes: &mut Shapes,
    text: &str,
    mut x: f32,
    y: f32,
    unit: f32,
    colour: Colour,
    sides: (f32, f32),
) {
    for character in text.chars() {
        let (wide, strokes) = letters::letter(character);
        if x >= sides.0 && x + (wide - 4.0) * unit <= sides.1 {
            for stroke in strokes {
                for two in stroke.windows(2) {
                    let at = |(right, up): (f32, f32)| (x + right * unit, y - up * unit);
                    shapes.flat(at(two[0]), at(two[1]), 0.95 * unit, colour);
                }
            }
        }
        x += wide * unit;
    }
}

const EVERYWHERE: (f32, f32) = (f32::MIN, f32::MAX);

fn button(shapes: &mut Shapes, place: Place, words: &str, tone: Tone, point: f32) {
    let radius = place.height / 2.0;
    let y = place.middle();
    let ends = [(place.x + radius, y), (place.x + place.width - radius, y)];
    shapes.round(ends[0], ends[1], radius, tone);
    let unit = 1.4 * point;
    let wide = (letters::width(words) - 4.5) * unit;
    let x = place.x + (place.width - wide) / 2.0;
    let y = y + letters::TALL * unit / 2.0;
    write(shapes, words, x, y, unit, ON_BUTTON, EVERYWHERE);
}

/// What is seen, but for where.
pub(crate) struct Seen<'a> {
    pub(crate) line: &'a Line,
    pub(crate) writes: bool,
    /// Which button a finger is on: the first, the second.
    pub(crate) pressed: [bool; 2],
    pub(crate) records: &'a str,
    /// How loud each part of what is recorded was, of so many parts, and how many of them were played.
    pub(crate) levels: &'a [f32],
    pub(crate) parts: usize,
    pub(crate) played: usize,
    pub(crate) words: &'a str,
}

pub(crate) fn draw(board: &Board, seen: &Seen<'_>, look: &Palette, shapes: &mut Shapes) {
    shapes.clear();
    let point = board.point;
    line(board, seen, look, shapes);
    let tone = |tone: Tone, pressed: bool| if pressed { tone.pressed() } else { tone };
    let sound = tone(look.ripe, seen.pressed[0]);
    button(shapes, board.sound, "Sound", sound, point);
    let record = tone(look.turn, seen.pressed[1]);
    button(shapes, board.record, seen.records, record, point);

    let step = board.wave.width / seen.parts as f32;
    let middle = board.wave.middle();
    for part in 0..seen.parts {
        let x = board.wave.x + (part as f32 + 0.5) * step;
        let loud = seen.levels.get(part).copied();
        let colour = match loud {
            None => look.rule,
            Some(_) if part < seen.played => look.ripe.base,
            Some(_) => look.turn.base,
        };
        let half = loud.unwrap_or(0.0).clamp(0.0, 1.0).sqrt() * board.wave.height / 2.0;
        shapes.flat((x, middle - half), (x, middle + half), step * 0.28, colour);
    }
    let unit = (1.05 * point).min(board.wave.width / letters::width(seen.words).max(1.0));
    let wide = (letters::width(seen.words) - 4.5) * unit;
    let x = board.wave.x + (board.wave.width - wide) / 2.0;
    write(
        shapes,
        seen.words,
        x,
        board.words,
        unit,
        look.muted,
        EVERYWHERE,
    );
}

fn line(board: &Board, seen: &Seen<'_>, look: &Palette, shapes: &mut Shapes) {
    let (place, point) = (board.line, board.point);
    let radius = place.height / 2.0;
    let y = place.middle();
    let ends = [(place.x + radius, y), (place.x + place.width - radius, y)];
    let (edge, thick) = if seen.writes {
        (look.ripe.base, 2.0)
    } else {
        (look.rule, 1.5)
    };
    shapes.flat(ends[0], ends[1], radius, edge);
    shapes.flat(ends[0], ends[1], radius - thick * point, look.card);

    let (unit, moved) = board.writes(seen.line);
    let start = place.x + 22.0 * point;
    let foot = y + letters::TALL * unit / 2.0 - unit;
    let sides = (place.x + 12.0 * point, place.x + place.width - 12.0 * point);
    if seen.line.text().is_empty() && !seen.writes {
        write(shapes, "Write here", start, foot, unit, look.muted, sides);
        return;
    }
    // A place in the text, no further than the line goes.
    let across = |at: u32| {
        let x = start - moved + board.along(seen.line, at) * unit - 2.25 * unit;
        x.clamp(sides.0, sides.1)
    };
    let chosen = seen.line.selected();
    if chosen.start < chosen.end {
        let half = 0.55 * letters::TALL * unit;
        for up in [-half, 0.0, half] {
            let (from, to) = (across(chosen.start), across(chosen.end));
            shapes.flat(
                (from, y + up * 0.6),
                (to, y + up * 0.6),
                half * 0.7,
                look.chosen,
            );
        }
    }
    write(
        shapes,
        seen.line.text(),
        start - moved,
        foot,
        unit,
        look.ink,
        sides,
    );
    if let Some(composing) = seen.line.composing() {
        let under = foot + 5.5 * unit;
        let (from, to) = (
            across(composing.start) + 2.0 * unit,
            across(composing.end) - unit,
        );
        shapes.flat((from, under), (to.max(from), under), 0.5 * unit, look.muted);
    }
    if seen.writes {
        let caret = board.caret(seen.line);
        let x = across(chosen.end);
        let radius = caret.width / 2.0;
        shapes.flat(
            (x, caret.y),
            (x, caret.y + caret.height),
            radius,
            look.ripe.base,
        );
    }
}
