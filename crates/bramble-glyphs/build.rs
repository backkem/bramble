//! Takes from the font's four faces what the crate draws: for each chosen character its outline, packed. The font's
//! files are read here alone, so nothing that uses the crate carries them or a reader of them.
//!
//! A packed face, all numbers little-endian: how many characters (`u16`), the characters (`u16` each, sorted), where
//! each one's outline begins (`u32` each, counted from the first), the outlines. An outline: how many contours, and for
//! each how many points and the points, by the step from the point before. All of these are of 7 bits a byte, the lowest
//! first; of a step the lowest bit is its sign, and for the one to the right there is one bit lower still: whether the
//! point lies on the curve.

use std::path::Path;

/// The characters taken from every face, and those from the upright one alone, which the others borrow.
const LETTERS: &[(u16, u16)] = &[
    (0x21, 0x7e),
    (0xa1, 0x17f),
    (0x18f, 0x192),
    (0x1cd, 0x1dc),
    (0x218, 0x21b),
    (0x237, 0x237),
    (0x2c6, 0x2dd),
    (0x300, 0x338),
    (0x37e, 0x3ce),
    (0x400, 0x4ff),
    (0x1e80, 0x1e9e),
    (0x1ef2, 0x1ef3),
    (0x2010, 0x2026),
    (0x2030, 0x203a),
    (0x20a0, 0x20bf),
];
const MARKS: std::ops::RangeInclusive<u16> = 0x300..=0x338;
const SIGNS: &[(u16, u16)] = &[
    (0x2032, 0x2033),
    (0x203b, 0x2071),
    (0x2074, 0x208e),
    (0x2100, 0x24ff),
    (0x25a0, 0x27ff),
    (0x2900, 0x2bff),
    (0xfffd, 0xfffd),
];

fn main() {
    let font = Path::new(&std::env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("font");
    println!("cargo::rerun-if-changed=font");
    println!("cargo::rerun-if-changed=build.rs");
    let out = std::env::var_os("OUT_DIR").unwrap();
    for (name, chosen) in [
        ("Regular", &[LETTERS, SIGNS][..]),
        ("Bold", &[LETTERS]),
        ("Italic", &[LETTERS]),
        ("BoldItalic", &[LETTERS]),
    ] {
        let file = std::fs::read(font.join(format!("JetBrainsMonoNL-{name}.ttf"))).unwrap();
        let packed = pack(&Font::new(&file), &chosen.concat());
        std::fs::write(Path::new(&out).join(name), packed).unwrap();
    }
}

fn pack(font: &Font<'_>, chosen: &[(u16, u16)]) -> Vec<u8> {
    let mut chosen: Vec<u16> = chosen.iter().flat_map(|(from, to)| *from..=*to).collect();
    chosen.sort_unstable();
    let (mut characters, mut starts, mut outlines) = (Vec::new(), Vec::new(), Vec::new());
    for character in chosen {
        let glyph = font.glyph(character);
        if glyph == 0 {
            continue;
        }
        characters.push(character);
        starts.push(outlines.len() as u32);
        let contours = font.outline(glyph);
        number(&mut outlines, contours.len() as u32);
        // Marks stand over the letter before them, a letter's width to the left of where they are written.
        let aside = if MARKS.contains(&character) { 600 } else { 0 };
        let mut last = (0, 0);
        for contour in contours {
            number(&mut outlines, contour.len() as u32);
            for (x, y, on) in contour {
                let x = x + aside;
                number(&mut outlines, signed(x - last.0) << 1 | u32::from(on));
                number(&mut outlines, signed(y - last.1));
                last = (x, y);
            }
        }
    }
    let mut packed = (characters.len() as u16).to_le_bytes().to_vec();
    packed.extend(characters.iter().flat_map(|c| c.to_le_bytes()));
    packed.extend(starts.iter().flat_map(|start| start.to_le_bytes()));
    packed.extend(outlines);
    packed
}

fn signed(step: i32) -> u32 {
    step.unsigned_abs() << 1 | u32::from(step < 0)
}

fn number(to: &mut Vec<u8>, mut number: u32) {
    while number > 0x7f {
        to.push(number as u8 | 0x80);
        number >>= 7;
    }
    to.push(number as u8);
}

/// A TrueType file, as far as these four need. They are part of the source, so what is not as expected is a panic.
struct Font<'a> {
    characters: &'a [u8],
    places: &'a [u8],
    /// Whether places are of four bytes.
    long: bool,
    outlines: &'a [u8],
}

type Contour = Vec<(i32, i32, bool)>;

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([bytes[at], bytes[at + 1]])
}

fn i16_at(bytes: &[u8], at: usize) -> i32 {
    i32::from(u16_at(bytes, at) as i16)
}

fn u32_at(bytes: &[u8], at: usize) -> usize {
    usize::from(u16_at(bytes, at)) << 16 | usize::from(u16_at(bytes, at + 2))
}

impl<'a> Font<'a> {
    fn new(file: &'a [u8]) -> Self {
        let table = |name: &[u8; 4]| {
            let mut entries = file[12..].chunks(16);
            let entry = entries.find(|entry| entry[..4] == *name).expect("a table");
            &file[u32_at(entry, 8)..][..u32_at(entry, 12)]
        };
        let (head, map) = (table(b"head"), table(b"cmap"));
        assert_eq!(u16_at(head, 18), 1000, "units of an em");
        // The map of Unicode's first plane, in its form of segments.
        let mut maps = map[4..].chunks(8);
        let at = maps.find(|map| (u16_at(map, 0), u16_at(map, 2)) == (3, 1));
        let characters = &map[u32_at(at.expect("a map of characters"), 4)..];
        assert_eq!(u16_at(characters, 0), 4, "the form of the map");
        Self {
            characters,
            places: table(b"loca"),
            long: u16_at(head, 50) == 1,
            outlines: table(b"glyf"),
        }
    }

    /// The number of a character's glyph; nought if it has none.
    fn glyph(&self, character: u16) -> usize {
        let map = self.characters;
        let twice = usize::from(u16_at(map, 6));
        let mut segments = (0..twice).step_by(2);
        let ends = |at: &usize| u16_at(map, 14 + at) >= character;
        let at = segments.find(ends).expect("the last segment ends all");
        let start = u16_at(map, 16 + twice + at);
        if start > character {
            return 0;
        }
        let delta = u16_at(map, 16 + 2 * twice + at);
        let place = 16 + 3 * twice + at;
        let offset = usize::from(u16_at(map, place));
        if offset == 0 {
            return usize::from(character.wrapping_add(delta));
        }
        match u16_at(map, place + offset + 2 * usize::from(character - start)) {
            0 => 0,
            glyph => usize::from(glyph.wrapping_add(delta)),
        }
    }

    fn outline(&self, glyph: usize) -> Vec<Contour> {
        let place = |glyph: usize| match self.long {
            true => u32_at(self.places, 4 * glyph),
            false => 2 * usize::from(u16_at(self.places, 2 * glyph)),
        };
        let bytes = &self.outlines[place(glyph)..place(glyph + 1)];
        if bytes.is_empty() {
            return Vec::new();
        }
        match i16_at(bytes, 0) {
            0.. => simple(bytes),
            _ => self.joined(bytes),
        }
    }

    /// An outline made of others, each moved to its place.
    fn joined(&self, bytes: &[u8]) -> Vec<Contour> {
        let (mut all, mut at) = (Vec::new(), 10);
        loop {
            let (flags, glyph) = (u16_at(bytes, at), usize::from(u16_at(bytes, at + 2)));
            assert_eq!(flags & 0b10, 0b10, "moved by a length");
            let (dx, dy, after) = match flags & 1 {
                1 => (i16_at(bytes, at + 4), i16_at(bytes, at + 6), at + 8),
                _ => {
                    let part = |at: usize| i32::from(bytes[at] as i8);
                    (part(at + 4), part(at + 5), at + 6)
                }
            };
            // Turned or made larger: four numbers of 14 bits after the point, or fewer.
            let part = |at| i16_at(bytes, at);
            let (a, b, c, d, after) = match (flags >> 3 & 1, flags >> 6 & 1, flags >> 7 & 1) {
                (0, 0, 0) => (1 << 14, 0, 0, 1 << 14, after),
                (1, ..) => (part(after), 0, 0, part(after), after + 2),
                (_, 1, _) => (part(after), 0, 0, part(after + 2), after + 4),
                _ => (
                    part(after),
                    part(after + 2),
                    part(after + 4),
                    part(after + 6),
                    after + 8,
                ),
            };
            for mut contour in self.outline(glyph) {
                for (x, y, _) in &mut contour {
                    let round = |sum: i32| (sum + (1 << 13)) >> 14;
                    (*x, *y) = (round(*x * a + *y * c) + dx, round(*x * b + *y * d) + dy);
                }
                all.push(contour);
            }
            if flags >> 5 & 1 == 0 {
                return all;
            }
            at = after;
        }
    }
}

fn simple(bytes: &[u8]) -> Vec<Contour> {
    let contours = u16_at(bytes, 0) as usize;
    let ends: Vec<usize> = (0..contours)
        .map(|n| usize::from(u16_at(bytes, 10 + 2 * n)) + 1)
        .collect();
    let count = ends.last().copied().unwrap_or(0);
    let mut at = 10 + 2 * contours;
    at += 2 + usize::from(u16_at(bytes, at));
    let mut flags = Vec::new();
    while flags.len() < count {
        let flag = bytes[at];
        at += 1;
        flags.push(flag);
        if flag & 8 != 0 {
            flags.extend(std::iter::repeat_n(flag, usize::from(bytes[at])));
            at += 1;
        }
    }
    let mut line = |short: u8, same: u8| {
        let mut now = 0;
        let steps = flags.iter().map(|flag| {
            now += match (flag & short != 0, flag & same != 0) {
                (true, plus) => {
                    at += 1;
                    let step = i32::from(bytes[at - 1]);
                    if plus { step } else { -step }
                }
                (false, true) => 0,
                (false, false) => {
                    at += 2;
                    i16_at(bytes, at - 2)
                }
            };
            now
        });
        steps.collect::<Vec<i32>>()
    };
    let (x, y) = (line(2, 16), line(4, 32));
    let mut from = 0;
    ends.iter()
        .map(|end| {
            let points = from..*end;
            from = *end;
            points.map(|n| (x[n], y[n], flags[n] & 1 != 0)).collect()
        })
        .collect()
}
