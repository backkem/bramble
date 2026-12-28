//! How fast a terminal reads: a measure, not a check. Natively or as wasm, where it is what a view does:
//!
//! ```sh
//! cargo run --release -p bramble-vt --example speed [<file of a session>...]
//! CARGO_TARGET_WASM32_WASIP2_RUNNER="wasmtime --dir ." cargo run --profile view --target wasm32-wasip2 -p bramble-vt --example speed
//! ```

use bramble_vt::{Outside, Size, Terminal};
use std::fmt::Write;
use std::time::Instant;

struct Nobody;
impl Outside for Nobody {
    fn answer(&mut self, _: &[u8]) {}
}

/// Each kind in a terminal of its own, in chunks as they come from a stream; the best of several rounds.
fn measure(name: &str, bytes: &[u8]) {
    const ALL: usize = 32 << 20;
    let size = Size {
        columns: 120,
        rows: 40,
    };
    let (mut best, mut told, mut worst) = (f64::MAX, 0, 0.0_f64);
    for _ in 0..3 {
        let mut terminal = Terminal::new(size, 5000);
        let (mut read, begun) = (0, Instant::now());
        while read < ALL {
            for chunk in bytes.chunks(16 << 10) {
                let mut rest = chunk;
                let at = Instant::now();
                while !rest.is_empty() {
                    let took = terminal.read(rest, &mut Nobody);
                    rest = &rest[took..];
                }
                worst = worst.max(at.elapsed().as_secs_f64());
                read += chunk.len();
            }
        }
        let took = begun.elapsed().as_secs_f64();
        best = best.min(took / read as f64);
        terminal.take_changes(0, 40, |_, _, cells| told += cells.len());
    }
    let (speed, worst) = (1e-6 / best, worst * 1e3);
    println!("{name:<28} {speed:>7.0} MB/s   the longest 16 KiB {worst:.2} ms   {told}");
}

fn main() {
    let mut plain = String::new();
    for n in 0..5000 {
        writeln!(
            plain,
            "{n:>6} the quick brown fox jumps over the lazy dog, again and again\r"
        )
        .unwrap();
    }
    let long = "x".repeat(1 << 20);
    let (mut coloured, mut rgb, mut lines, mut wide) =
        (String::new(), String::new(), String::new(), String::new());
    for n in 0..60_000_u32 {
        let (r, g, b) = (n % 251, n / 7 % 256, n / 900 % 256);
        write!(coloured, "\x1b[{}mword\x1b[0m ", 31 + n % 7).unwrap();
        write!(rgb, "\x1b[38;2;{r};{g};{b}ma\x1b[48;2;{b};{r};{g}mb").unwrap();
        write!(lines, "│ ─────── {} ╰──", char::from(b'a' + (n % 26) as u8)).unwrap();
        wide.extend(char::from_u32(0x4e00 + n % 0x5200));
    }
    measure("one long line", long.as_bytes());
    measure("lines", plain.as_bytes());
    measure("words in eight colours", coloured.as_bytes());
    measure("a colour a letter, 24 bits", rgb.as_bytes());
    measure("box drawing", lines.as_bytes());
    measure("20,992 wide characters", wide.as_bytes());
    for file in std::env::args().skip(1) {
        measure(&file, &std::fs::read(&file).expect("a file of a session"));
    }
}
