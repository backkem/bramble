//! The encoder's laws, held by a reader written here from the standard (ISO/IEC 18004:2015) and
//! not from the encoder's tables: every code's function patterns are where the standard puts them,
//! its two copies of the format information are one valid BCH word of level M, every block's
//! Reed-Solomon syndromes are zero, and the modules, unmasked and read back, give the text. And
//! the golden vectors (`tests/vectors/codes.txt`): each text's code, module for module; written
//! again by `BRAMBLE_QR_VECTORS=write cargo test -p bramble-qr --test laws`.

use bramble_qr::{Code, QrError, encode};
use proptest::prelude::*;

/// The 45 characters of alphanumeric mode, in the order of their values (table 5).
const ALPHABET: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

/// Alphanumeric characters at level M, versions 1 to 6 (table 7).
const CAPACITY: [usize; 6] = [20, 38, 61, 90, 122, 154];

/// Codewords in all, and error correction codewords of each of how many blocks, at level M
/// (table 9).
const BLOCKS: [(usize, usize, usize); 6] = [
    (26, 10, 1),
    (44, 16, 1),
    (70, 26, 1),
    (100, 18, 2),
    (134, 24, 2),
    (172, 16, 4),
];

/// A made-up join code (decision 0090), of the published relay: 114 characters, version 5.
const JOIN_CODE: &str = "BRAMBLE-JOIN:AEDQOBYHA4DQOBYHA4DQOBYHA4DQOBYHA4DQOBYHA4DQOBYHA4DQOZIWYSXH367MC4TJ5DIET7IA HTTPS://SIGGY.BACKKEM.ME";

/// GF(256) under `x^8 + x^4 + x^3 + x^2 + 1`, by tables of the powers of α = 2.
struct Field {
    exp: [u8; 512],
    log: [u8; 256],
}

impl Field {
    fn new() -> Field {
        let mut f = Field {
            exp: [0; 512],
            log: [0; 256],
        };
        let mut x: u16 = 1;
        for i in 0..255 {
            f.exp[i] = x as u8;
            f.exp[i + 255] = x as u8;
            f.log[x as usize] = i as u8;
            x <<= 1;
            if x & 0x100 != 0 {
                x ^= 0x11D;
            }
        }
        f
    }

    fn mul(&self, a: u8, b: u8) -> u8 {
        if a == 0 || b == 0 {
            0
        } else {
            self.exp[self.log[a as usize] as usize + self.log[b as usize] as usize]
        }
    }
}

/// Whether the module at column `x`, row `y` of a symbol of `size` modules belongs to a function
/// pattern or the format information (sections 6.3 and 7.9), none of the data's.
fn is_function(size: usize, x: usize, y: usize) -> bool {
    let finder = (x < 9 && y < 9) || (x >= size - 8 && y < 9) || (x < 9 && y >= size - 8);
    let timing = x == 6 || y == 6;
    let c = size - 7;
    let alignment = size > 21 && x.abs_diff(c) <= 2 && y.abs_diff(c) <= 2;
    finder || timing || alignment
}

/// What reading a code found.
#[derive(Debug)]
struct Read {
    text: String,
    mask: u8,
}

/// Reads a code back from its modules alone, as a scanner would once it found them; or says what
/// is wrong.
fn read(modules: &[Vec<bool>]) -> Result<Read, String> {
    let size = modules.len();
    let version = size.saturating_sub(17) / 4;
    if !(1..=6).contains(&version) || 17 + 4 * version != size {
        return Err(format!("{size} modules a side is no version 1 to 6"));
    }
    if modules.iter().any(|r| r.len() != size) {
        return Err("the rows are of different lengths".into());
    }
    let m = |x: usize, y: usize| modules[y][x];

    // The finder patterns with their separators, the timing patterns, the alignment pattern, the
    // dark module.
    for (cx, cy) in [(3, 3), (size - 4, 3), (3, size - 4)] {
        for dy in -4i32..=4 {
            for dx in -4i32..=4 {
                let (x, y) = (cx as i32 + dx, cy as i32 + dy);
                if x < 0 || y < 0 || x >= size as i32 || y >= size as i32 {
                    continue;
                }
                let want = matches!(dx.abs().max(dy.abs()), 0 | 1 | 3);
                if m(x as usize, y as usize) != want {
                    return Err(format!("the finder at ({cx}, {cy}) is wrong at ({x}, {y})"));
                }
            }
        }
    }
    for i in 8..size - 8 {
        if m(i, 6) != (i % 2 == 0) || m(6, i) != (i % 2 == 0) {
            return Err(format!("the timing patterns are wrong at {i}"));
        }
    }
    if version >= 2 {
        let c = size - 7;
        for y in c - 2..=c + 2 {
            for x in c - 2..=c + 2 {
                if m(x, y) != (x.abs_diff(c).max(y.abs_diff(c)) != 1) {
                    return Err(format!("the alignment pattern is wrong at ({x}, {y})"));
                }
            }
        }
    }
    if !m(8, size - 8) {
        return Err("the dark module is light".into());
    }

    // The format information: its two copies, each read from its most significant bit (figure
    // 25), one word, a multiple of the BCH generator once its mask is taken off.
    let mut first: Vec<bool> = [0, 1, 2, 3, 4, 5, 7, 8].iter().map(|&x| m(x, 8)).collect();
    first.extend([7, 5, 4, 3, 2, 1, 0].iter().map(|&y| m(8, y)));
    let mut second: Vec<bool> = (size - 7..size).rev().map(|y| m(8, y)).collect();
    second.extend((size - 8..size).map(|x| m(x, 8)));
    let word = |bits: &[bool]| bits.iter().fold(0u32, |w, &b| w << 1 | u32::from(b));
    let (first, second) = (word(&first), word(&second));
    if first != second {
        return Err(format!(
            "the format's copies differ: {first:015b}, {second:015b}"
        ));
    }
    let unmasked = first ^ 0b101010000010010;
    let mut rem = unmasked;
    for i in (10..15).rev() {
        if rem >> i & 1 == 1 {
            rem ^= 0b10100110111 << (i - 10);
        }
    }
    if rem != 0 {
        return Err(format!("the format {first:015b} is no BCH word"));
    }
    if unmasked >> 13 != 0b00 {
        return Err("the format's level is not M".into());
    }
    let mask = (unmasked >> 10 & 7) as u8;

    // The codewords: unmasked (table 10, i the row and j the column) and read two columns at a
    // time from the bottom right, upward first, the right column before the left (7.7.3).
    #[allow(
        clippy::manual_is_multiple_of,
        reason = "table 10 of the standard, as it is written"
    )]
    let condition = |i: usize, j: usize| match mask {
        0 => (i + j) % 2 == 0,
        1 => i % 2 == 0,
        2 => j % 3 == 0,
        3 => (i + j) % 3 == 0,
        4 => (i / 2 + j / 3) % 2 == 0,
        5 => (i * j) % 2 + (i * j) % 3 == 0,
        6 => ((i * j) % 2 + (i * j) % 3) % 2 == 0,
        _ => ((i + j) % 2 + (i * j) % 3) % 2 == 0,
    };
    let (total, ec, blocks) = BLOCKS[version - 1];
    let mut bits = Vec::new();
    let mut right = size - 1;
    let mut upward = true;
    loop {
        if right == 6 {
            right = 5;
        }
        for k in 0..size {
            let y = if upward { size - 1 - k } else { k };
            for x in [right, right - 1] {
                if !is_function(size, x, y) {
                    bits.push(m(x, y) ^ condition(y, x));
                }
            }
        }
        upward = !upward;
        if right < 3 {
            break;
        }
        right -= 2;
    }
    if bits.len() < total * 8 {
        return Err(format!(
            "{} data modules where {total} codewords belong",
            bits.len()
        ));
    }
    let codewords: Vec<u8> = bits
        .chunks(8)
        .take(total)
        .map(|c| c.iter().fold(0u8, |b, &bit| b << 1 | u8::from(bit)))
        .collect();

    // Into blocks again, each a codeword of the code whose roots are α^0 to α^(ec - 1).
    let data_len = (total - ec * blocks) / blocks;
    let field = Field::new();
    let mut data = Vec::new();
    for b in 0..blocks {
        let mut block: Vec<u8> = (0..data_len).map(|k| codewords[k * blocks + b]).collect();
        data.extend_from_slice(&block);
        block.extend((0..ec).map(|k| codewords[data_len * blocks + k * blocks + b]));
        for i in 0..ec {
            let root = field.exp[i];
            let syndrome = block.iter().fold(0u8, |s, &c| field.mul(s, root) ^ c);
            if syndrome != 0 {
                return Err(format!("block {b}'s syndrome {i} is {syndrome}"));
            }
        }
    }

    // The data: alphanumeric mode, a count of 9 bits, 11 bits a pair and 6 a last one, the
    // terminator, zeros to the byte, then 0xEC and 0x11 in turn (7.4).
    let bit = |i: usize| data.get(i / 8).is_some_and(|b| b >> (7 - i % 8) & 1 == 1);
    let take = |at: &mut usize, n: usize| {
        let v = (0..n).fold(0usize, |v, k| v << 1 | usize::from(bit(*at + k)));
        *at += n;
        v
    };
    let mut at = 0;
    if take(&mut at, 4) != 0b0010 {
        return Err("the mode is not alphanumeric".into());
    }
    let count = take(&mut at, 9);
    let alphabet: Vec<char> = ALPHABET.chars().collect();
    let mut text = String::new();
    while text.len() < count {
        if count - text.len() >= 2 {
            let v = take(&mut at, 11);
            text.push(*alphabet.get(v / 45).ok_or("a pair past the alphabet")?);
            text.push(alphabet[v % 45]);
        } else {
            text.push(
                *alphabet
                    .get(take(&mut at, 6))
                    .ok_or("a value past the alphabet")?,
            );
        }
    }
    if at > data.len() * 8 {
        return Err("the text runs past the data".into());
    }
    let end = (at + 4).min(data.len() * 8);
    if (at..end).any(bit) {
        return Err("the terminator is not zeros".into());
    }
    let padded = end.div_ceil(8);
    if (end..padded * 8).any(bit) {
        return Err("the bits to the byte are not zeros".into());
    }
    for (k, &b) in data[padded..].iter().enumerate() {
        if b != [0xEC, 0x11][k % 2] {
            return Err(format!("pad codeword {k} is {b:#04x}"));
        }
    }
    Ok(Read { text, mask })
}

/// A code's modules as rows.
fn modules(code: &Code) -> Vec<Vec<bool>> {
    let size = i32::from(code.size());
    (0..size)
        .map(|y| (0..size).map(|x| code.dark(x, y)).collect())
        .collect()
}

/// A text of `n` characters: the alphabet over and over, from its character `from`.
fn cycled(n: usize, from: usize) -> String {
    ALPHABET.chars().cycle().skip(from).take(n).collect()
}

/// The vectors' texts: the standard's examples, every version at both its edges, and a join code.
fn vector_texts() -> Vec<String> {
    let mut texts = vec![
        String::new(),
        "AC-42".into(),
        "HELLO WORLD".into(),
        "01234567".into(),
        " $%*+-./:".into(),
    ];
    for (v, &cap) in CAPACITY.iter().enumerate() {
        if v > 0 {
            texts.push(cycled(CAPACITY[v - 1] + 1, v * 11));
        }
        texts.push(cycled(cap, v * 7));
    }
    texts.push(JOIN_CODE.into());
    texts
}

/// The vectors' file: for each code a line `text <text>`, a line `version <v> mask <m>`, its rows
/// of `1` (dark) and `0` (light), and a blank line.
fn vectors_file() -> String {
    let mut out = String::from(
        "# bramble-qr's golden vectors: each text's QR code (alphanumeric mode, level M), its rows\n\
         # from the top, 1 dark and 0 light, without the quiet zone of 4 a scanner wants around it.\n\n",
    );
    for text in vector_texts() {
        let code = encode(&text).unwrap();
        out.push_str(&format!(
            "text {text}\nversion {} mask {}\n",
            code.version(),
            code.mask()
        ));
        for row in modules(&code) {
            out.extend(row.iter().map(|&d| if d { '1' } else { '0' }));
            out.push('\n');
        }
        out.push('\n');
    }
    out
}

#[test]
fn the_vectors_hold() {
    let file = vectors_file();
    if std::env::var("BRAMBLE_QR_VECTORS").as_deref() == Ok("write") {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors/codes.txt");
        std::fs::write(path, &file).unwrap();
        return;
    }
    let held = include_str!("vectors/codes.txt").replace("\r\n", "\n");
    assert!(
        held == file,
        "the vectors changed: write them again only if that is meant"
    );
    // Each read back from its rows alone, as the file holds them.
    let mut versions = std::collections::BTreeSet::new();
    let mut count = 0;
    for block in held.split("\n\n").skip(1).filter(|b| !b.trim().is_empty()) {
        let mut lines = block.lines();
        let text = lines.next().unwrap().strip_prefix("text ").unwrap();
        let form = lines.next().unwrap();
        let rows: Vec<Vec<bool>> = lines
            .map(|l| l.chars().map(|c| c == '1').collect())
            .collect();
        let read = read(&rows).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(read.text, text);
        assert!(form.ends_with(&format!(" mask {}", read.mask)), "{form}");
        versions.insert((rows.len() - 17) / 4);
        count += 1;
    }
    assert_eq!(count, vector_texts().len());
    assert_eq!(versions.into_iter().collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6]);
    assert_eq!(JOIN_CODE.len(), 114);
    assert!(held.contains(&format!("text {JOIN_CODE}\nversion 5 ")));
}

#[test]
fn hello_world_is_version_1() {
    let code = encode("HELLO WORLD").unwrap();
    assert_eq!((code.version(), code.size()), (1, 21));
    assert_eq!(read(&modules(&code)).unwrap().text, "HELLO WORLD");
}

#[test]
fn what_no_code_holds_is_refused_in_words() {
    assert_eq!(
        encode("BRAMBLE-join"),
        Err(QrError::NotAlphanumeric { at: 8 })
    );
    assert_eq!(encode("ÄB"), Err(QrError::NotAlphanumeric { at: 0 }));
    assert_eq!(
        encode(&cycled(155, 0)),
        Err(QrError::TooLong { chars: 155 })
    );
    let words = QrError::NotAlphanumeric { at: 8 }.to_string();
    assert!(!words.contains("join"), "{words}");
    assert_eq!(
        QrError::TooLong { chars: 155 }.to_string(),
        "the text is 155 characters: a QR code of version 6 at level M holds 154"
    );
    assert!(!format!("{:?}", encode(JOIN_CODE).unwrap()).contains("BRAMBLE"));
}

proptest! {
    /// Every text of the alphabet up to 154 characters has a code of the smallest version that
    /// holds it, which reads back as the text under the mask it names.
    #[test]
    fn every_code_reads_back_as_its_text(text in proptest::collection::vec(0usize..45, 0..=154)) {
        let text: String = text.into_iter().map(|i| ALPHABET.as_bytes()[i] as char).collect();
        let code = encode(&text).unwrap();
        let smallest = CAPACITY.iter().position(|&c| text.len() <= c).unwrap() + 1;
        prop_assert_eq!(usize::from(code.version()), smallest);
        let read = read(&modules(&code)).map_err(TestCaseError::fail)?;
        prop_assert_eq!(read.text, text);
        prop_assert_eq!(read.mask, code.mask());
    }

    /// Outside the symbol every module is light: the quiet zone.
    #[test]
    fn the_quiet_zone_is_light(x in -8i32..50, y in -8i32..50) {
        let code = encode("AC-42").unwrap();
        let size = i32::from(code.size());
        if !(0..size).contains(&x) || !(0..size).contains(&y) {
            prop_assert!(!code.dark(x, y));
        }
    }
}
