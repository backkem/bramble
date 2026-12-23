//! The CBOR profile of `spec/records.md`, section 1: RFC 8949's core deterministic encoding,
//! narrowed. The encoder writes only the profile; the decoder refuses everything else, and is
//! safe on bytes from outside (every length is checked against the bytes left before anything is
//! read or allocated; nothing indexes, unwraps or overflows).
//!
//! Only what the records need: unsigned and negative integers, byte and text strings, arrays,
//! maps, `false` and `true`. No float, no `null`, no tag, no indefinite length.

use alloc::vec::Vec;

/// A record's largest encoding (`spec/records.md`, section 1): a decoder holds one whole record,
/// and gossip carries each behind a `u16` length.
pub(crate) const MAX_RECORD: usize = 16_384;

/// A text's most bytes: S3's own bound on an object key, so that a subresource can name any key.
pub(crate) const MAX_TEXT: usize = 1_024;

/// The latest time a record may state, in seconds: 2^40, so that adding milliseconds to it never
/// overflows a `u64`.
pub(crate) const MAX_TIME: u64 = 1 << 40;

/// How deep arrays and maps may nest, so that a decoder's recursion is bounded.
pub(crate) const MAX_DEPTH: u8 = 8;

/// Why bytes are not an item of the profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Bad {
    /// The bytes end inside an item.
    End,
    /// A major type, a value or a length other than the one expected here.
    Shape,
    /// An argument not in its shortest form.
    NotShortest,
    /// An indefinite length.
    Indefinite,
    /// A tag.
    Tag,
    /// A float.
    Float,
    /// A simple value but `false` and `true`.
    Simple,
    /// A map's keys, or an ascending array's elements, out of order or twice.
    Order,
    /// A key a closed map does not list.
    Unknown,
    /// A text longer than its bound, a record longer than its bound, a time past 2^40.
    Long,
    /// A text that is not UTF-8, or holds characters its place does not allow.
    Text,
    /// Arrays and maps nested deeper than [`MAX_DEPTH`].
    Deep,
    /// Bytes after the item.
    Trailing,
}

/// The profile's encoder.
#[derive(Debug, Default)]
pub(crate) struct Enc {
    pub(crate) out: Vec<u8>,
}

impl Enc {
    fn head(&mut self, major: u8, arg: u64) {
        let m = major << 5;
        let be = arg.to_be_bytes();
        let (info, from) = match arg {
            0..=23 => (u8::try_from(arg).unwrap_or(0), 8),
            24..=0xff => (24, 7),
            0x100..=0xffff => (25, 6),
            0x1_0000..=0xffff_ffff => (26, 4),
            _ => (27, 0),
        };
        self.out.push(m | info);
        self.out
            .extend_from_slice(be.get(from..).unwrap_or_default());
    }

    /// An unsigned integer.
    pub(crate) fn uint(&mut self, v: u64) {
        self.head(0, v);
    }

    /// An integer, positive or negative.
    pub(crate) fn int(&mut self, v: i64) {
        if v >= 0 {
            self.head(0, v.unsigned_abs());
        } else {
            // -1 - n = v, so n = |v| - 1, which never overflows for a negative v.
            self.head(1, v.unsigned_abs().saturating_sub(1));
        }
    }

    /// A byte string.
    pub(crate) fn bytes(&mut self, b: &[u8]) {
        self.head(2, b.len() as u64);
        self.out.extend_from_slice(b);
    }

    /// A text string.
    pub(crate) fn text(&mut self, t: &str) {
        self.head(3, t.len() as u64);
        self.out.extend_from_slice(t.as_bytes());
    }

    /// An array's head.
    pub(crate) fn array(&mut self, len: usize) {
        self.head(4, len as u64);
    }

    /// A map's head.
    pub(crate) fn map(&mut self, len: usize) {
        self.head(5, len as u64);
    }

    /// `false` or `true`.
    pub(crate) fn bool(&mut self, b: bool) {
        self.out.push(if b { 0xf5 } else { 0xf4 });
    }

    /// Bytes already in the profile, as they are.
    pub(crate) fn raw(&mut self, b: &[u8]) {
        self.out.extend_from_slice(b);
    }
}

/// One item's encoding on its own.
pub(crate) fn encoded(f: impl FnOnce(&mut Enc)) -> Vec<u8> {
    let mut e = Enc::default();
    f(&mut e);
    e.out
}

/// The profile's decoder over one item's bytes.
#[derive(Debug)]
pub(crate) struct Dec<'a> {
    buf: &'a [u8],
    pos: usize,
    depth: u8,
}

impl<'a> Dec<'a> {
    pub(crate) fn new(buf: &'a [u8]) -> Self {
        Dec {
            buf,
            pos: 0,
            depth: 0,
        }
    }

    fn left(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], Bad> {
        let end = self.pos.checked_add(n).ok_or(Bad::End)?;
        let s = self.buf.get(self.pos..end).ok_or(Bad::End)?;
        self.pos = end;
        Ok(s)
    }

    fn byte(&mut self) -> Result<u8, Bad> {
        self.take(1)?.first().copied().ok_or(Bad::End)
    }

    /// A head: the major type and its argument, in its shortest form.
    fn head(&mut self) -> Result<(u8, u64), Bad> {
        let b = self.byte()?;
        let (major, info) = (b >> 5, b & 0x1f);
        if major == 6 {
            return Err(Bad::Tag);
        }
        if major == 7 {
            return match info {
                20 | 21 => Ok((7, u64::from(info))),
                25..=27 => Err(Bad::Float),
                31 => Err(Bad::Indefinite),
                _ => Err(Bad::Simple),
            };
        }
        let arg = match info {
            0..=23 => u64::from(info),
            24 => {
                let v = u64::from(self.byte()?);
                if v < 24 {
                    return Err(Bad::NotShortest);
                }
                v
            }
            25 => {
                let v = u64::from(u16::from_be_bytes(self.fixed()?));
                if v <= 0xff {
                    return Err(Bad::NotShortest);
                }
                v
            }
            26 => {
                let v = u64::from(u32::from_be_bytes(self.fixed()?));
                if v <= 0xffff {
                    return Err(Bad::NotShortest);
                }
                v
            }
            27 => {
                let v = u64::from_be_bytes(self.fixed()?);
                if v <= 0xffff_ffff {
                    return Err(Bad::NotShortest);
                }
                v
            }
            31 => return Err(Bad::Indefinite),
            _ => return Err(Bad::Shape),
        };
        Ok((major, arg))
    }

    fn fixed<const N: usize>(&mut self) -> Result<[u8; N], Bad> {
        self.take(N)?.try_into().map_err(|_| Bad::End)
    }

    /// A length, at most the bytes left, so that it claims nothing the record does not hold.
    fn length(&self, arg: u64) -> Result<usize, Bad> {
        let n = usize::try_from(arg).map_err(|_| Bad::End)?;
        if n > self.left() {
            return Err(Bad::End);
        }
        Ok(n)
    }

    fn expect(&mut self, major: u8) -> Result<u64, Bad> {
        match self.head()? {
            (m, arg) if m == major => Ok(arg),
            _ => Err(Bad::Shape),
        }
    }

    /// The major type of the next item, without reading it.
    pub(crate) fn peek(&self) -> Result<u8, Bad> {
        self.buf.get(self.pos).map(|b| b >> 5).ok_or(Bad::End)
    }

    /// An unsigned integer.
    pub(crate) fn uint(&mut self) -> Result<u64, Bad> {
        self.expect(0)
    }

    /// An unsigned integer that fits a `u32`.
    pub(crate) fn u32(&mut self) -> Result<u32, Bad> {
        u32::try_from(self.uint()?).map_err(|_| Bad::Long)
    }

    /// A time: whole seconds, at most 2^40.
    pub(crate) fn time(&mut self) -> Result<u64, Bad> {
        let t = self.uint()?;
        if t > MAX_TIME {
            return Err(Bad::Long);
        }
        Ok(t)
    }

    /// An integer key: major type 0 or 1, within `i64`.
    pub(crate) fn key(&mut self) -> Result<i64, Bad> {
        match self.head()? {
            (0, n) => i64::try_from(n).map_err(|_| Bad::Unknown),
            (1, n) => i64::try_from(n)
                .ok()
                .and_then(|n| (-1i64).checked_sub(n))
                .ok_or(Bad::Unknown),
            _ => Err(Bad::Shape),
        }
    }

    /// A byte string.
    pub(crate) fn bytes(&mut self) -> Result<&'a [u8], Bad> {
        let arg = self.expect(2)?;
        let n = self.length(arg)?;
        self.take(n)
    }

    /// A byte string of exactly `N` bytes.
    pub(crate) fn bytes_n<const N: usize>(&mut self) -> Result<[u8; N], Bad> {
        self.bytes()?.try_into().map_err(|_| Bad::Shape)
    }

    /// A text string of at most [`MAX_TEXT`] bytes of UTF-8.
    pub(crate) fn text(&mut self) -> Result<&'a str, Bad> {
        let arg = self.expect(3)?;
        let n = self.length(arg)?;
        if n > MAX_TEXT {
            return Err(Bad::Long);
        }
        core::str::from_utf8(self.take(n)?).map_err(|_| Bad::Text)
    }

    fn enter(&mut self) -> Result<(), Bad> {
        self.depth = self.depth.checked_add(1).ok_or(Bad::Deep)?;
        if self.depth > MAX_DEPTH {
            return Err(Bad::Deep);
        }
        Ok(())
    }

    /// An array's head: its length, each element at least one byte of what is left.
    pub(crate) fn array(&mut self) -> Result<usize, Bad> {
        let arg = self.expect(4)?;
        let n = self.length(arg)?;
        self.enter()?;
        Ok(n)
    }

    /// A map's head: its length, each pair at least two bytes of what is left.
    pub(crate) fn map(&mut self) -> Result<usize, Bad> {
        let arg = self.expect(5)?;
        let n = self.length(arg)?;
        if n.saturating_mul(2) > self.left() {
            return Err(Bad::End);
        }
        self.enter()?;
        Ok(n)
    }

    /// Leaves an array or a map.
    pub(crate) fn end(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    /// `false` or `true`.
    pub(crate) fn bool(&mut self) -> Result<bool, Bad> {
        match self.head()? {
            (7, 20) => Ok(false),
            (7, 21) => Ok(true),
            _ => Err(Bad::Shape),
        }
    }

    /// The bytes read since `mark`.
    pub(crate) fn since(&self, mark: usize) -> &'a [u8] {
        self.buf.get(mark..self.pos).unwrap_or_default()
    }

    /// Where the decoder is.
    pub(crate) fn mark(&self) -> usize {
        self.pos
    }

    /// A closed map whose keys are integers: each key, in the bytewise order of its encoding and
    /// once, handed to `each`, which reads its value or refuses it as [`Bad::Unknown`].
    pub(crate) fn closed_map(
        &mut self,
        mut each: impl FnMut(&mut Dec<'a>, i64) -> Result<(), Bad>,
    ) -> Result<(), Bad> {
        let n = self.map()?;
        let mut last: Option<&[u8]> = None;
        for _ in 0..n {
            let mark = self.mark();
            let key = self.key()?;
            let enc = self.since(mark);
            if last.is_some_and(|l| enc <= l) {
                return Err(Bad::Order);
            }
            last = Some(enc);
            each(self, key)?;
        }
        self.end();
        Ok(())
    }

    /// An ascending array: its elements in the bytewise order of their encodings, each once,
    /// each read by `each`.
    pub(crate) fn ascending<T>(
        &mut self,
        mut each: impl FnMut(&mut Dec<'a>) -> Result<T, Bad>,
    ) -> Result<Vec<T>, Bad> {
        let n = self.array()?;
        let mut out = Vec::new();
        let mut last: Option<&[u8]> = None;
        for _ in 0..n {
            let mark = self.mark();
            let item = each(self)?;
            let enc = self.since(mark);
            if last.is_some_and(|l| enc <= l) {
                return Err(Bad::Order);
            }
            last = Some(enc);
            out.push(item);
        }
        self.end();
        Ok(out)
    }

    /// Refuses bytes after the item.
    pub(crate) fn finish(&self) -> Result<(), Bad> {
        if self.left() == 0 {
            Ok(())
        } else {
            Err(Bad::Trailing)
        }
    }
}
