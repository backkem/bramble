//! The codes of Bramble's own encoder, drawn as a camera would see them: that encoder's own file of
//! golden vectors (`crates/bramble-qr/tests/vectors/codes.txt`), whose last code is a whole
//! join code, made up. The library was written by others, so this also checks the encoder from outside.

use crate::{Picture, look};

/// A code of the file: its text, its version and mask, and its modules in rows, true for dark.
struct Code {
    text: &'static str,
    version: usize,
    mask: u16,
    rows: Vec<Vec<bool>>,
}

fn codes() -> Vec<Code> {
    let file = include_str!("../../../../../crates/bramble-qr/tests/vectors/codes.txt");
    let mut codes: Vec<Code> = Vec::new();
    for line in file.lines().filter(|l| !l.starts_with('#')) {
        if let Some(text) = line.strip_prefix("text ") {
            codes.push(Code {
                text,
                version: 0,
                mask: 0,
                rows: Vec::new(),
            });
            continue;
        }
        let Some(code) = codes.last_mut() else {
            continue;
        };
        if let Some(rest) = line.strip_prefix("version ") {
            let (version, mask) = rest.split_once(" mask ").expect("a mask");
            code.version = version.parse().expect("a version");
            code.mask = mask.parse().expect("a mask");
        } else if !line.is_empty() {
            code.rows.push(line.bytes().map(|b| b == b'1').collect());
        }
    }
    for code in &codes {
        assert_eq!(code.rows.len(), 17 + 4 * code.version, "{}", code.text);
        assert!(code.rows.iter().all(|row| row.len() == code.rows.len()));
    }
    codes
}

/// How a code is held to the camera.
#[derive(Clone, Copy, Debug)]
struct Held {
    /// Pixels a module.
    size: f64,
    /// Degrees it is turned.
    turned: f64,
    /// Pixels the blur reaches to each side.
    blur: usize,
}

const DARK: f64 = 30.0;
const LIGHT: f64 = 225.0;

/// The picture of `code` with four light modules around it, on a page as light.
fn picture(code: &Code, held: Held) -> Picture {
    let n = code.rows.len() as f64;
    let (sin, cos) = held.turned.to_radians().sin_cos();
    let side = ((n + 8.0) * held.size * (sin.abs() + cos.abs())).ceil() as usize + 2;
    // A pixel is the mean of what 16 points of it see.
    let sees = |x: f64, y: f64| {
        let (x, y) = (x - side as f64 / 2.0, y - side as f64 / 2.0);
        let u = (x * cos + y * sin) / held.size + n / 2.0;
        let v = (y * cos - x * sin) / held.size + n / 2.0;
        let inside = u >= 0.0 && v >= 0.0 && u < n && v < n;
        if inside && code.rows[v as usize][u as usize] {
            DARK
        } else {
            LIGHT
        }
    };
    let points = [0.125, 0.375, 0.625, 0.875];
    let mut grey = vec![0.0; side * side];
    for (i, pixel) in grey.iter_mut().enumerate() {
        let (x, y) = ((i % side) as f64, (i / side) as f64);
        let sum: f64 = points
            .iter()
            .flat_map(|dy| points.iter().map(move |dx| (x + dx, y + dy)))
            .map(|(x, y)| sees(x, y))
            .sum();
        *pixel = sum / 16.0;
    }
    // The mean over a square, along the rows and then along the columns.
    for step in [1, side] {
        let sharp = grey.clone();
        for (i, pixel) in grey.iter_mut().enumerate() {
            let at = i / step % side;
            let (from, to) = (at.saturating_sub(held.blur), (at + held.blur).min(side - 1));
            let sum: f64 = (from..=to).map(|k| sharp[i - at * step + k * step]).sum();
            *pixel = sum / (to - from + 1) as f64;
        }
    }
    let grey = grey.iter().map(|g| g.round() as u8).collect();
    Picture::new(side, side, grey).expect("a picture")
}

fn reads(code: &Code, held: Held) -> bool {
    look(&picture(code, held)) == [code.text]
}

const SIZES: [f64; 3] = [3.0, 4.0, 8.0];

/// The modules of every code give its text, its version and its mask, and its picture, upright and sharp,
/// is read at every size.
#[test]
fn every_code_is_read_straight_and_sharp() {
    let codes = codes();
    assert_eq!(codes.len(), 17);
    for code in &codes {
        let bits = &code.rows;
        let grid = rqrr::SimpleGrid::from_func(bits.len(), |x, y| bits[y][x]);
        let read = rqrr::Grid::new(grid).decode();
        let (meta, text) = read.unwrap_or_else(|e| panic!("{:?}: {e}", code.text));
        assert_eq!(text, code.text);
        assert_eq!((meta.version.0, meta.mask), (code.version, code.mask));
        for size in SIZES {
            let held = Held {
                size,
                turned: 0.0,
                blur: 0,
            };
            assert!(reads(code, held), "{:?} {held:?}", code.text);
        }
    }
}

/// Turned a quarter, a half and three quarters, the library misses a few of the short codes, whose modules
/// it reads well: it does not find them in the picture. The join code it reads each time.
#[test]
fn turned_by_quarters() {
    let codes = codes();
    let mut missed = 0;
    for code in &codes {
        for size in SIZES {
            for turned in [90.0, 180.0, 270.0] {
                let held = Held {
                    size,
                    turned,
                    blur: 0,
                };
                if !reads(code, held) {
                    assert_ne!(code.text, join_text(), "{held:?}");
                    println!("missed: version {} {held:?} {:?}", code.version, code.text);
                    missed += 1;
                }
            }
        }
    }
    println!("missed {missed} of {}", codes.len() * 9);
    assert!(missed <= 5);
}

/// A join code as a hand holds a phone over it, at any angle: how often one picture is enough, by size and
/// blur, printed. A camera gives many pictures a second, so one in three would do.
#[test]
fn a_join_code_in_the_hand() {
    let code = codes().into_iter().find(|c| c.text == join_text());
    let code = code.expect("a join code");
    for (size, blur, least) in [
        (3.0, 0, 80),
        (4.0, 0, 80),
        (4.0, 1, 75),
        (5.0, 1, 75),
        (6.0, 1, 75),
        (6.0, 2, 75),
        (8.0, 2, 75),
        (8.0, 3, 75),
        (10.0, 3, 75),
    ] {
        let read = (0..100).filter(|i| {
            let i = f64::from(*i);
            let held = Held {
                size: size + (i * 0.37) % 1.0,
                turned: (i * 47.3) % 360.0,
                blur,
            };
            reads(&code, held)
        });
        let read = read.count();
        println!(
            "{size} to {} pixels a module, blur {blur}: {read} of 100",
            size + 1.0
        );
        assert!(read >= least, "{size} {blur}: {read}");
    }
}

/// Tilted or a little blurred: how many of the codes are read, printed (`--nocapture`).
#[test]
fn tilted_and_blurred() {
    let codes = codes();
    let mut whole = true;
    for size in SIZES {
        for (turned, blur) in [
            (3.0, 0),
            (7.0, 0),
            (20.0, 0),
            (45.0, 0),
            (0.0, 1),
            (7.0, 1),
            (0.0, 2),
            (7.0, 2),
        ] {
            let held = Held { size, turned, blur };
            let not: Vec<_> = codes
                .iter()
                .filter(|c| !reads(c, held))
                .map(|c| c.text)
                .collect();
            println!(
                "{held:?}: {} of {}, not {not:?}",
                codes.len() - not.len(),
                codes.len()
            );
            whole &= not.is_empty();
        }
    }
    println!("all of them: {whole}");
}

/// The file's join code, as a phone sees it.
pub fn join_code() -> Picture {
    let code = codes().into_iter().find(|c| c.text == join_text());
    let held = Held {
        size: 4.0,
        turned: 0.0,
        blur: 0,
    };
    picture(&code.expect("a join code"), held)
}

pub fn join_text() -> &'static str {
    let join = |l: &'static str| {
        l.strip_prefix("text ")
            .filter(|t| t.starts_with("BRAMBLE-JOIN:"))
    };
    include_str!("../../../../../crates/bramble-qr/tests/vectors/codes.txt")
        .lines()
        .find_map(join)
        .expect("a join code")
}

/// A hand's: numbers that wander a little and come back.
fn wanders(seed: f64, at: f64) -> f64 {
    ((at * 0.9 + seed).sin() + (at * 2.3 + seed * 1.7).sin() * 0.5) / 1.5
}

/// How many pictures it takes, and how long a look at one is, from the first of a held phone's to the one
/// that is read: the frames of a camera (640 by 480) that see the join code on a screen, the hand moving a
/// little, the light uneven, noise in every pixel. Printed; none may need more than ten.
#[test]
fn a_held_phone_reads_soon() {
    let code = codes().into_iter().find(|c| c.text == join_text());
    let code = code.expect("a join code");
    let n = code.rows.len() as f64;
    let (width, height) = (640, 480);
    let mut noise = 1u64;
    let mut noise = || {
        noise ^= noise << 13;
        noise ^= noise >> 7;
        noise ^= noise << 17;
        (noise % 17) as f64 - 8.0
    };
    let mut frame = |hold: f64, at: f64| {
        // Modules of 4 to 9 pixels: the code over a third to three quarters of the frame's height.
        let size = 4.0 + (hold * 0.83) % 5.0 + wanders(hold, at) * 0.3;
        let (sin, cos) = ((hold * 47.3) % 360.0 + wanders(hold + 1.0, at) * 4.0)
            .to_radians()
            .sin_cos();
        let x0 = width as f64 / 2.0 + wanders(hold + 2.0, at) * 12.0;
        let y0 = height as f64 / 2.0 + wanders(hold + 3.0, at) * 12.0;
        // The hand's speed blurs along its way: up to 3 pixels while the picture is taken.
        let (dx, dy) = (wanders(hold + 4.0, at) * 1.5, wanders(hold + 5.0, at) * 1.5);
        let mut grey = Vec::with_capacity(width * height);
        for i in 0..width * height {
            let (x, y) = ((i % width) as f64, (i / width) as f64);
            let mut sum = 0.0;
            for t in [-1.0, -0.5, 0.0, 0.5, 1.0] {
                for (px, py) in [(0.25, 0.25), (0.75, 0.75)] {
                    let (x, y) = (x + px + dx * t - x0, y + py + dy * t - y0);
                    let u = (x * cos + y * sin) / size + n / 2.0;
                    let v = (y * cos - x * sin) / size + n / 2.0;
                    let on = |from: f64, to: f64| u >= from && v >= from && u < to && v < to;
                    // The code, the light page around it, and a darker one beyond.
                    sum += match () {
                        () if on(0.0, n) && code.rows[v as usize][u as usize] => DARK,
                        () if on(-4.0, n + 4.0) => LIGHT,
                        () => 150.0,
                    };
                }
            }
            let light = 0.7 + 0.3 * x / width as f64;
            grey.push((sum / 10.0 * light + noise()).clamp(0.0, 255.0) as u8);
        }
        Picture::new(width, height, grey).expect("a picture")
    };
    let (mut taken, mut looks) = (Vec::new(), Vec::new());
    for hold in 0..60 {
        let read = (1..=30).find(|i| {
            let picture = frame(f64::from(hold), f64::from(*i) / 10.0);
            let from = std::time::Instant::now();
            let texts = look(&picture);
            looks.push(from.elapsed());
            assert!(texts.is_empty() || texts == [code.text], "{texts:?}");
            !texts.is_empty()
        });
        taken.push(read.unwrap_or(99));
    }
    taken.sort_unstable();
    looks.sort_unstable();
    println!(
        "a held phone, 60 times: read at picture {} in half of them, {} in 95 of 100, {} at the most; \
         a look {:?} in half, {:?} at the most",
        taken[30],
        taken[57],
        taken[59],
        looks[looks.len() / 2],
        looks[looks.len() - 1]
    );
    assert!(taken[59] <= 10, "{taken:?}");
}
