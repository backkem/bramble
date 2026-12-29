//! A picture as a PNG file, for the eye of who checks or of who drives a view from afar. Runs of the same are written
//! short and nothing else is: what a view draws is mostly even ground.

use crate::Pixels;

impl Pixels {
    /// The picture as a PNG file.
    pub fn png(&self) -> Vec<u8> {
        let row = self.width as usize * 4;
        // What differs from the row above, so that even ground is nought.
        let mut raw = Vec::with_capacity((row + 1) * self.height as usize);
        let above = vec![0; row];
        let mut last = &above[..];
        for now in self.bytes.chunks_exact(row) {
            raw.push(2);
            raw.extend(
                now.iter()
                    .zip(last)
                    .map(|(now, last)| now.wrapping_sub(*last)),
            );
            last = now;
        }
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let size = [self.width.to_be_bytes(), self.height.to_be_bytes()].concat();
        part(&mut out, b"IHDR", &[&size[..], &[8, 6, 0, 0, 0]].concat());
        part(&mut out, b"IDAT", &zlib(&raw));
        part(&mut out, b"IEND", b"");
        out
    }
}

fn part(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut at = 0;
        while at < 256 {
            let (mut sum, mut bit) = (at as u32, 0);
            while bit < 8 {
                sum = sum >> 1 ^ (0xEDB8_8320 & (sum & 1).wrapping_neg());
                bit += 1;
            }
            table[at] = sum;
            at += 1;
        }
        table
    };
    let all = kind.iter().chain(data);
    let sum = all.fold(!0u32, |sum, byte| {
        TABLE[usize::from(sum as u8 ^ byte)] ^ sum >> 8
    });
    out.extend((data.len() as u32).to_be_bytes());
    out.extend(kind);
    out.extend(data);
    out.extend((!sum).to_be_bytes());
}

/// RFC 1950 and 1951: one block of the fixed codes, where a run is a match one pixel back.
fn zlib(raw: &[u8]) -> Vec<u8> {
    const BACK: usize = 4;
    const LONGEST: usize = 258;
    let mut bits = Bits {
        out: vec![0x78, 0x01],
        kept: 0,
        count: 0,
    };
    bits.put(0b011, 3);
    let mut at = 0;
    while at < raw.len() {
        let same = |run: &usize| at >= BACK && raw.get(at + run) == raw.get(at + run - BACK);
        let most = LONGEST.min(raw.len() - at);
        let run = (0..most).take_while(same).count();
        if run < 3 {
            bits.symbol(u16::from(raw[at]));
            at += 1;
        } else {
            bits.length(run as u16);
            // Four back is the distance code 3, with nothing after it.
            bits.code(3, 5);
            at += run;
        }
    }
    bits.symbol(256);
    let mut out = bits.end();
    let (mut a, mut b) = (1u32, 0u32);
    // The most bytes whose sums stay within 32 bits.
    for some in raw.chunks(5552) {
        for byte in some {
            a += u32::from(*byte);
            b += a;
        }
        (a, b) = (a % 65521, b % 65521);
    }
    out.extend((b << 16 | a).to_be_bytes());
    out
}

struct Bits {
    out: Vec<u8>,
    kept: u32,
    count: u32,
}

impl Bits {
    /// The lowest bit first.
    fn put(&mut self, bits: u32, count: u32) {
        self.kept |= bits << self.count;
        self.count += count;
        while self.count >= 8 {
            self.out.push(self.kept as u8);
            self.kept >>= 8;
            self.count -= 8;
        }
    }

    /// A code: the highest bit first.
    fn code(&mut self, code: u32, count: u32) {
        self.put(code.reverse_bits() >> (32 - count), count);
    }

    /// The fixed codes for bytes, the end and lengths.
    fn symbol(&mut self, symbol: u16) {
        let is = u32::from(symbol);
        match symbol {
            0..=143 => self.code(0x30 + is, 8),
            144..=255 => self.code(0x190 + is - 144, 9),
            256..=279 => self.code(is - 256, 7),
            _ => self.code(0xC0 + is - 280, 8),
        }
    }

    fn length(&mut self, long: u16) {
        match long {
            258 => self.symbol(285),
            3..=10 => self.symbol(254 + long),
            _ => {
                // Four codes for each number of bits that follow them.
                let past = long - 3;
                let more = past.ilog2() - 2;
                self.symbol(257 + 4 * more as u16 + (past >> more));
                self.put(u32::from(past) & ((1 << more) - 1), more);
            }
        }
    }

    fn end(mut self) -> Vec<u8> {
        self.put(0, 7);
        self.out
    }
}
