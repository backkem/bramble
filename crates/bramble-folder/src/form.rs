//! The outermost form of a WebAssembly file, a module's and a component's alike: sections one after another, each a
//! number, a length and that many bytes.

use alloc::vec::Vec;

/// How a module begins, and how a component does.
pub(crate) const MODULE: [u8; 8] = *b"\0asm\x01\0\0\0";
pub(crate) const COMPONENT: [u8; 8] = *b"\0asm\x0d\0\x01\0";
/// A component's sections that hold a module, and another component.
pub(crate) const CORE_MODULE: u8 = 1;
pub(crate) const INNER: u8 = 4;

/// Bytes read in order; `None` past the end or for what is not the form read.
#[derive(Clone)]
pub(crate) struct Reader<'a>(pub(crate) &'a [u8]);

impl<'a> Reader<'a> {
    pub(crate) fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }
    pub(crate) fn byte(&mut self) -> Option<u8> {
        self.take(1)?.first().copied()
    }
    pub(crate) fn number(&mut self) -> Option<u32> {
        let mut value = 0u64;
        for shift in [0, 7, 14, 21, 28] {
            let b = self.byte()?;
            value |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return u32::try_from(value).ok();
            }
        }
        None
    }
    pub(crate) fn sized(&mut self) -> Option<&'a [u8]> {
        let n = self.number()?;
        self.take(usize::try_from(n).ok()?)
    }
    pub(crate) fn name(&mut self) -> Option<&'a str> {
        core::str::from_utf8(self.sized()?).ok()
    }
}

/// The sections of a module or a component: each one's number and content.
pub(crate) fn sections<'a>(bytes: &'a [u8], magic: &[u8; 8]) -> Option<Vec<(u8, &'a [u8])>> {
    let mut r = Reader(bytes.strip_prefix(magic)?);
    let mut out = Vec::new();
    while !r.0.is_empty() {
        out.push((r.byte()?, r.sized()?));
    }
    Some(out)
}

pub(crate) fn put_number(out: &mut Vec<u8>, mut n: usize) {
    while n >= 0x80 {
        out.push((n & 0x7f) as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

pub(crate) fn put_section(out: &mut Vec<u8>, id: u8, content: &[u8]) {
    out.push(id);
    put_number(out, content.len());
    out.extend_from_slice(content);
}
