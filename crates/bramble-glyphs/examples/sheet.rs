//! A picture of characters, to be looked at, and which of them have none: a grey-scale BMP.
//!
//! ```sh
//! cargo run -p bramble-glyphs --example sheet -- 16 sheet.bmp ["a text; several lines"]
//! ```

use bramble_glyphs::{Face, Pen};
use std::io::Write;

const TEXT: &str = "\
The quick brown fox jumps over the lazy dog 0123456789 {}[]()<>|/\\~`'\"@#$%&*+-=_:;.,!?
fn main() { let naïve = \"café\"; } ÄÖÜß Ωμέγα Привет → ← ↑ ↓ … — – ‘’“” € ≤ ≥ ≠ ∞ √
┌─┬─┐┏━┳━┓╔═╦═╗╭─╮╒═╤╕╓─╥╖┍━┯┑┎─┰┒╱╲╳ ┄┄┅┅┈┈┉┉╌╌╍╍ ▖▗▘▙▚▛▜▝▞▟
│ │ │┃ ┃ ┃║ ║ ║│ │├┼┼┤┟╁╀┧╞═╪╡╟─╫╢┡━╇┩ ┆┇┊┋╎╏ ▁▂▃▄▅▆▇█▉▊▋▌▍▎▏▐░▒▓▔▕▀
├─┼─┤┣━╋━┫╠═╬═╣╰─╯╘═╧╛╙─╨╜┕━┷┙┖─┸┚╴╵╶╷╸╹╺╻╼╽╾╿ ⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏⣿⡇
└─┴─┘┗━┻━┛╚═╩═╝ ⎺⎻⎼⎽ ⎿ \u{e0b0}\u{e0b2}
❯ ● ⏺ ⎿ ✢ ✳ ✶ ✻ ✽ · ✓ ✔ ✗ ✘ ☐ ☑ ☒ ⏵⏵ ⏸ ⏹ ◐ ◯ ◉ ○ ◎ ◻ ◼ ◇ ◆ ★ ☆ ※ ⚠ ℹ ⚡ ⧉ ↯ ▸ ▾ ▶ ▼ ▲ ◀ ■ □ ▪ ▫ • ◦ ‣ ⏎ ↵ ⌘ ⌥ ⇧ ⌃ ⎋ ⇥ ⌫ ␤ ♥ ♦ ♪ ☰ ⋮ ⋯ ∙ ⟳ ↻ ⟩ ⟨ 漢";

fn main() {
    let mut words = std::env::args().skip(1);
    let size = words
        .next()
        .map_or(16.0, |size| size.parse().expect("a size"));
    let file = words.next().expect("a file to write");
    let text = words.next().unwrap_or_else(|| TEXT.to_owned());
    let mut pen = Pen::new(size);
    let (width, height) = (usize::from(pen.width()), usize::from(pen.height()));
    let columns = text
        .lines()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0);
    let rows = text.lines().count();
    let mut picture = vec![0; columns * width * rows * 4 * height];
    let mut unknown = String::new();
    for (n, face) in Face::ALL.into_iter().enumerate() {
        for (row, line) in text.lines().enumerate() {
            for (column, c) in line.chars().enumerate() {
                if !pen.draw(face, &[c], 1) && n == 0 {
                    unknown.push(c);
                }
                let top = ((n * rows + row) * height * columns + column) * width;
                for (y, pixels) in pen.coverage().chunks(width).enumerate() {
                    picture[top + y * columns * width..][..width].copy_from_slice(pixels);
                }
            }
        }
    }
    let mut out = std::fs::File::create(file).expect("a file to write");
    out.write_all(&bmp(columns * width, &picture)).unwrap();
    println!("cells of {width} by {height}; no picture of: {unknown}");
}

/// Rows of grey as a file: of eight bits a pixel, from the last row up.
fn bmp(width: usize, picture: &[u8]) -> Vec<u8> {
    let (row, height) = (width.next_multiple_of(4), picture.len() / width);
    let mut out = b"BM".to_vec();
    let mut put = |numbers: &[usize]| {
        out.extend(numbers.iter().flat_map(|n| (*n as u32).to_le_bytes()));
    };
    put(&[1078 + row * height, 0, 1078, 40, width, height, 8 << 16 | 1]);
    put(&[0, row * height, 0, 0, 256, 0]);
    put(&(0..256).map(|n| n * 0x01_0101).collect::<Vec<_>>());
    for pixels in picture.chunks(width).rev() {
        out.extend(pixels);
        out.resize(out.len() + row - width, 0);
    }
    out
}
