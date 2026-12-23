//! A QR code of a text, as its modules: what a join code (decision 0090) is drawn as, dark on
//! light, on a page or in a terminal.
//!
//! One form of the symbol only, the one a join code needs: **alphanumeric mode** (`0`-`9`, `A`-`Z`,
//! space and `$%*+-./:`), **versions 1 to 6** (21 to 41 modules a side), **error correction level M**
//! (about 15 % of the symbol may be lost). The smallest version that holds the text is chosen, and
//! the mask by the standard's four penalty rules (ISO/IEC 18004:2015, section 7.8.3). Every other
//! character, and a text longer than 154 characters, is refused in words that never repeat the
//! text: a join code is a secret for five minutes.
//!
//! ```
//! let code = bramble_qr::encode("HELLO WORLD").unwrap();
//! assert_eq!((code.version(), code.size()), (1, 21));
//! // A finder pattern's corner is dark; outside the symbol is the quiet zone, light.
//! assert!(code.dark(0, 0) && !code.dark(-1, 0));
//! ```
//!
//! The drawer adds the quiet zone of 4 modules on every side and draws dark on light in every
//! theme, as scanners want. The crate is sans-IO: no allocation, no clock, no randomness.

#![no_std]

#[cfg(test)]
extern crate std;

mod rs;

use core::fmt;

/// The highest version encoded.
pub const MAX_VERSION: u8 = 6;

/// The most characters a code holds: version 6 at level M.
pub const MAX_CHARS: u32 = 154;

/// The widest symbol, in modules (version 6).
const MAX_SIZE: usize = 41;

/// Of each version at level M (table 9 of the standard): its codewords in all, the error
/// correction codewords of each block, and its blocks, all of one size up to version 6.
const BLOCKS: [(u16, u8, u8); 6] = [
    (26, 10, 1),
    (44, 16, 1),
    (70, 26, 1),
    (100, 18, 2),
    (134, 24, 2),
    (172, 16, 4),
];

/// The most data codewords of a version (version 6: 172 - 4 x 16).
const MAX_DATA: usize = 108;

/// A QR code's modules.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Code {
    version: u8,
    mask: u8,
    /// Row `y`'s modules, bit `x` set where dark.
    rows: [u64; MAX_SIZE],
}

impl Code {
    /// Its version, 1 to 6.
    pub fn version(&self) -> u8 {
        self.version
    }

    /// Its modules a side: 17 + 4 x version. The quiet zone is not counted.
    pub fn size(&self) -> u8 {
        17 + 4 * self.version
    }

    /// The mask pattern chosen, 0 to 7.
    pub fn mask(&self) -> u8 {
        self.mask
    }

    /// Whether the module in column `x`, row `y` is dark, from the top left at 0. Every module
    /// outside the symbol (the quiet zone and beyond) is light.
    pub fn dark(&self, x: i32, y: i32) -> bool {
        let size = i32::from(self.size());
        if !(0..size).contains(&x) || !(0..size).contains(&y) {
            return false;
        }
        let (x, y) = (x as u32, y as usize);
        self.rows.get(y).is_some_and(|r| r >> x & 1 == 1)
    }
}

impl fmt::Debug for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // What it encodes may be a secret: its form only.
        f.debug_struct("Code")
            .field("version", &self.version)
            .field("mask", &self.mask)
            .finish_non_exhaustive()
    }
}

/// Why a text has no code. The words never repeat the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum QrError {
    /// A character alphanumeric mode does not hold, at this place (counted in characters, from 0).
    NotAlphanumeric {
        /// The character's place.
        at: u32,
    },
    /// More characters than version 6 holds at level M.
    TooLong {
        /// How many characters the text has.
        chars: u32,
    },
}

impl fmt::Display for QrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QrError::NotAlphanumeric { at } => write!(
                f,
                "character {at} is none of a QR code's alphanumeric mode (0-9, A-Z, space, $%*+-./:)"
            ),
            QrError::TooLong { chars } => write!(
                f,
                "the text is {chars} characters: a QR code of version {MAX_VERSION} at level M \
                 holds {MAX_CHARS}"
            ),
        }
    }
}

/// The value of a character in alphanumeric mode (table 5 of the standard).
fn alphanumeric(c: char) -> Option<u32> {
    Some(match c {
        '0'..='9' => c as u32 - '0' as u32,
        'A'..='Z' => c as u32 - 'A' as u32 + 10,
        ' ' => 36,
        '$' => 37,
        '%' => 38,
        '*' => 39,
        '+' => 40,
        '-' => 41,
        '.' => 42,
        '/' => 43,
        ':' => 44,
        _ => return None,
    })
}

/// The bits a segment of `chars` characters takes: the mode, the count (9 bits up to version 9),
/// 11 bits a pair and 6 for a last one alone.
fn segment_bits(chars: u32) -> u32 {
    4 + 9 + 11 * (chars / 2) + 6 * (chars % 2)
}

/// The QR code of `text`: the smallest version that holds it, the mask of least penalty.
pub fn encode(text: &str) -> Result<Code, QrError> {
    let mut chars = 0u32;
    for (at, c) in text.chars().enumerate() {
        if alphanumeric(c).is_none() {
            return Err(QrError::NotAlphanumeric {
                at: u32::try_from(at).unwrap_or(u32::MAX),
            });
        }
        chars = chars.saturating_add(1);
    }
    if chars > MAX_CHARS {
        return Err(QrError::TooLong { chars });
    }
    let (version, &(total, ec, blocks)) = (1u8..)
        .zip(BLOCKS.iter())
        .find(|(_, (total, ec, blocks))| {
            segment_bits(chars) <= (u32::from(*total) - u32::from(*ec) * u32::from(*blocks)) * 8
        })
        .ok_or(QrError::TooLong { chars })?;
    let data_len = usize::from(total) - usize::from(ec) * usize::from(blocks);
    let mut bits = segment(text, chars);
    let capacity = u32::try_from(data_len * 8).unwrap_or(0);
    bits.push(0, (capacity - bits.len).min(4) as u8);
    bits.push(0, ((8 - bits.len % 8) % 8) as u8);
    for pad in [0xEC, 0x11].into_iter().cycle() {
        if bits.len >= capacity {
            break;
        }
        bits.push(pad, 8);
    }
    let data = bits.buf.get(..data_len).unwrap_or(&[]);

    // The blocks' error correction, and the codewords interleaved (section 7.6).
    let mut codewords = [0u8; 172];
    let block_len = data_len / usize::from(blocks);
    let ec = usize::from(ec);
    let mut i = 0;
    for k in 0..block_len {
        for b in 0..usize::from(blocks) {
            set(
                &mut codewords,
                i,
                data.get(b * block_len + k).copied().unwrap_or(0),
            );
            i += 1;
        }
    }
    let mut ecc = [[0u8; 26]; 4];
    for (b, out) in ecc.iter_mut().enumerate().take(usize::from(blocks)) {
        let block = data.get(b * block_len..(b + 1) * block_len).unwrap_or(&[]);
        rs::remainder(block, out.get_mut(..ec).unwrap_or(&mut []));
    }
    for k in 0..ec {
        for out in ecc.iter().take(usize::from(blocks)) {
            set(&mut codewords, i, out.get(k).copied().unwrap_or(0));
            i += 1;
        }
    }
    let codewords = codewords.get(..usize::from(total)).unwrap_or(&[]);

    // The symbol (section 7.7): function patterns, the codewords, the mask of least penalty.
    let mut m = Matrix::new(version);
    m.functions();
    m.place(codewords);
    let mut best = (u32::MAX, 0u8);
    for mask in 0..8 {
        m.apply(mask);
        m.format(mask);
        let penalty = m.penalty();
        if penalty < best.0 {
            best = (penalty, mask);
        }
        m.apply(mask);
    }
    m.apply(best.1);
    m.format(best.1);
    Ok(Code {
        version,
        mask: best.1,
        rows: m.dark,
    })
}

/// The data codewords' start (section 7.4): the mode, the count of `chars` characters, the
/// characters of `text`, each alphanumeric.
fn segment(text: &str, chars: u32) -> Bits {
    let mut bits = Bits {
        buf: [0; MAX_DATA],
        len: 0,
    };
    bits.push(0b0010, 4);
    bits.push(chars, 9);
    let mut values = text.chars().filter_map(alphanumeric);
    while let Some(a) = values.next() {
        match values.next() {
            Some(b) => bits.push(a * 45 + b, 11),
            None => bits.push(a, 6),
        }
    }
    bits
}

/// `buf[i] = v`, where `i` is in range by construction.
fn set(buf: &mut [u8], i: usize, v: u8) {
    if let Some(b) = buf.get_mut(i) {
        *b = v;
    }
}

/// Bits written from the most significant.
struct Bits {
    buf: [u8; MAX_DATA],
    len: u32,
}

impl Bits {
    /// Appends the low `n` bits of `value`.
    fn push(&mut self, value: u32, n: u8) {
        for i in (0..n).rev() {
            let bit = (value >> i & 1) as u8;
            let at = (self.len / 8) as usize;
            if let Some(b) = self.buf.get_mut(at) {
                *b |= bit << (7 - self.len % 8);
            }
            self.len += 1;
        }
    }
}

/// A symbol being drawn: its dark modules, and which are function patterns.
struct Matrix {
    size: u32,
    version: u8,
    dark: [u64; MAX_SIZE],
    function: [u64; MAX_SIZE],
}

impl Matrix {
    fn new(version: u8) -> Matrix {
        Matrix {
            size: 17 + 4 * u32::from(version),
            version,
            dark: [0; MAX_SIZE],
            function: [0; MAX_SIZE],
        }
    }

    fn get(&self, x: u32, y: u32) -> bool {
        self.dark.get(y as usize).is_some_and(|r| r >> x & 1 == 1)
    }

    fn is_function(&self, x: u32, y: u32) -> bool {
        self.function
            .get(y as usize)
            .is_some_and(|r| r >> x & 1 == 1)
    }

    fn put(&mut self, x: u32, y: u32, dark: bool) {
        if let Some(r) = self.dark.get_mut(y as usize) {
            *r = (*r & !(1 << x)) | (u64::from(dark) << x);
        }
    }

    /// A function pattern's module: drawn, and kept from the data and the mask.
    fn function(&mut self, x: u32, y: u32, dark: bool) {
        if x < self.size && y < self.size {
            self.put(x, y, dark);
            if let Some(r) = self.function.get_mut(y as usize) {
                *r |= 1 << x;
            }
        }
    }

    /// The finder patterns with their separators, the timing patterns, the alignment pattern
    /// (versions 2 to 6 have one), the dark module and the format's place.
    fn functions(&mut self) {
        let s = self.size;
        for i in 0..s {
            self.function(6, i, i % 2 == 0);
            self.function(i, 6, i % 2 == 0);
        }
        for (cx, cy) in [(3, 3), (s - 4, 3), (3, s - 4)] {
            for dy in -4i32..=4 {
                for dx in -4i32..=4 {
                    let (x, y) = (cx as i32 + dx, cy as i32 + dy);
                    let ring = dx.abs().max(dy.abs());
                    if x >= 0 && y >= 0 {
                        self.function(x as u32, y as u32, ring != 2 && ring != 4);
                    }
                }
            }
        }
        if self.version >= 2 {
            let c = s - 7;
            for dy in -2i32..=2 {
                for dx in -2i32..=2 {
                    let ring = dx.abs().max(dy.abs());
                    self.function((c as i32 + dx) as u32, (c as i32 + dy) as u32, ring != 1);
                }
            }
        }
        self.format(0);
    }

    /// The format information of level M and `mask` (section 7.9), both copies, and the dark
    /// module.
    fn format(&mut self, mask: u8) {
        let bits = format_bits(mask);
        let bit = |i: u32| bits >> i & 1 == 1;
        let s = self.size;
        for i in 0..6 {
            self.function(8, i, bit(i));
        }
        self.function(8, 7, bit(6));
        self.function(8, 8, bit(7));
        self.function(7, 8, bit(8));
        for i in 9..15 {
            self.function(14 - i, 8, bit(i));
        }
        for i in 0..8 {
            self.function(s - 1 - i, 8, bit(i));
        }
        for i in 8..15 {
            self.function(8, s - 15 + i, bit(i));
        }
        self.function(8, s - 8, true);
    }

    /// The codewords, two columns at a time from the right, up and down in turn (section 7.7.3);
    /// the remainder bits stay light.
    fn place(&mut self, codewords: &[u8]) {
        let total = codewords.len() as u32 * 8;
        let mut i = 0u32;
        let mut right = self.size - 1;
        loop {
            if right == 6 {
                right = 5;
            }
            for vert in 0..self.size {
                for j in 0..2 {
                    let x = right - j;
                    let upward = (right + 1) & 2 == 0;
                    let y = if upward { self.size - 1 - vert } else { vert };
                    if !self.is_function(x, y) && i < total {
                        let byte = codewords.get((i / 8) as usize).copied().unwrap_or(0);
                        self.put(x, y, byte >> (7 - i % 8) & 1 == 1);
                        i += 1;
                    }
                }
            }
            if right < 3 {
                break;
            }
            right -= 2;
        }
    }

    /// Flips every module but the function patterns' where `mask`'s condition holds (table 10).
    fn apply(&mut self, mask: u8) {
        for y in 0..self.size {
            for x in 0..self.size {
                if !self.is_function(x, y) && masked(mask, x, y) {
                    let d = self.get(x, y);
                    self.put(x, y, !d);
                }
            }
        }
    }

    /// The penalty of the symbol as it stands (section 7.8.3).
    fn penalty(&self) -> u32 {
        let s = self.size;
        let mut p = 0;
        // Rules 1 and 3, along each row and each column.
        for line in 0..s {
            for along_rows in [true, false] {
                let at = |i: u32| {
                    if along_rows {
                        self.get(i, line)
                    } else {
                        self.get(line, i)
                    }
                };
                let mut run = 1;
                for i in 1..s {
                    if at(i) == at(i - 1) {
                        run += 1;
                    } else {
                        if run >= 5 {
                            p += 3 + run - 5;
                        }
                        run = 1;
                    }
                }
                if run >= 5 {
                    p += 3 + run - 5;
                }
                const FINDER: [bool; 11] = [
                    true, false, true, true, true, false, true, false, false, false, false,
                ];
                for i in 0..s.saturating_sub(10) {
                    let ahead = (0..11).all(|k| at(i + k) == FINDER[k as usize]);
                    let behind = (0..11).all(|k| at(i + k) == FINDER[10 - k as usize]);
                    p += 40 * (u32::from(ahead) + u32::from(behind));
                }
            }
        }
        // Rule 2: blocks of 2 x 2 of one colour.
        for y in 0..s - 1 {
            for x in 0..s - 1 {
                let c = self.get(x, y);
                if c == self.get(x + 1, y) && c == self.get(x, y + 1) && c == self.get(x + 1, y + 1)
                {
                    p += 3;
                }
            }
        }
        // Rule 4: 10 for every 5 % the dark modules are away from half.
        let dark: u32 = self.dark.iter().map(|r| r.count_ones()).sum();
        let all = s * s;
        p += 10 * ((dark * 20).abs_diff(all * 10) / all);
        p
    }
}

/// Whether mask `mask`'s condition holds at column `x`, row `y` (table 10 of the standard, `i`
/// the row and `j` the column).
fn masked(mask: u8, x: u32, y: u32) -> bool {
    let (i, j) = (y, x);
    match mask {
        0 => (i + j) % 2 == 0,
        1 => i % 2 == 0,
        2 => j % 3 == 0,
        3 => (i + j) % 3 == 0,
        4 => (i / 2 + j / 3) % 2 == 0,
        5 => (i * j) % 2 + (i * j) % 3 == 0,
        6 => ((i * j) % 2 + (i * j) % 3) % 2 == 0,
        _ => ((i * j) % 3 + (i + j) % 2) % 2 == 0,
    }
}

/// The 15 format bits of level M (`00`) and `mask`: a BCH (15, 5) code with the generator
/// `x^10 + x^8 + x^5 + x^4 + x^2 + x + 1`, then masked with `101010000010010` (section 7.9.1).
fn format_bits(mask: u8) -> u32 {
    let data = u32::from(mask & 7);
    let mut rem = data;
    for _ in 0..10 {
        rem = (rem << 1) ^ ((rem >> 9) * 0x537);
    }
    ((data << 10) | rem) ^ 0x5412
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_format_bits_are_the_standards_table() {
        // Table C.1 of the standard, level M, masks 0 to 7.
        let table = [
            0b101010000010010,
            0b101000100100101,
            0b101111001111100,
            0b101101101001011,
            0b100010111111001,
            0b100000011001110,
            0b100111110010111,
            0b100101010100000,
        ];
        for (mask, want) in (0u8..).zip(table) {
            assert_eq!(format_bits(mask), want, "mask {mask}");
        }
    }

    #[test]
    fn the_capacities_are_the_standards() {
        // Table 7 of the standard: alphanumeric characters at level M, versions 1 to 6.
        let want = [20, 38, 61, 90, 122, 154];
        for (&(total, ec, blocks), want) in BLOCKS.iter().zip(want) {
            let bits = (u32::from(total) - u32::from(ec) * u32::from(blocks)) * 8;
            assert!(segment_bits(want) <= bits && segment_bits(want + 1) > bits);
        }
    }

    #[test]
    fn ac_42_is_the_standards_bit_stream() {
        // Section 7.4.4's example: "AC-42" in alphanumeric mode.
        let bits = segment("AC-42", 5);
        let want = "0010 000000101 00111001110 11100111001 000010".replace(' ', "");
        let got: std::string::String = (0..bits.len)
            .map(|i| match bits.buf[(i / 8) as usize] >> (7 - i % 8) & 1 {
                1 => '1',
                _ => '0',
            })
            .collect();
        assert_eq!(got, want);
    }
}
