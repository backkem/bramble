//! A large file packed so that any range of it is read alone: cut in pieces of at most 64 KB, equal
//! pieces kept once, each deflated.
//!
//! What it is for: the root filesystem of a device a box's owner brings (decision 0117). Such an image
//! is a tar with the same large files in it several times over, of which a guest touches a part; so it
//! is stored small, and never unpacked whole.
//!
//! The form, version 1, numbers little-endian:
//!
//! | Bytes | What |
//! |---|---|
//! | 16 | `\0bramble-packed\x01`; a tar never begins with a zero byte, nor does any text |
//! | 8 | the file's length |
//! | 8 | where the table is |
//! | 4 | how many different pieces there are |
//! | 4 | how many pieces the file has |
//! | … | the different pieces, each deflated, one after another |
//! | table | for each different piece the number of its bytes, unpacked and packed, 4 each; for each piece of the file which one it is, 4 |
//!
//! The table ends the file. Who packs says where pieces should begin ([`Packer::cut`]): a file inside a tar that
//! begins a piece of its own is found equal wherever it lies.
//!
//! Sans-IO: a [`Packer`] hands out the bytes to write in order, but for the head, which is known last;
//! a [`Packed`] says which range of the packed file it needs next.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use miniz_oxide::deflate::compress_to_vec;
use miniz_oxide::inflate::decompress_to_vec_with_limit;

/// What a packed file begins with.
pub const MAGIC: [u8; 16] = *b"\0bramble-packed\x01";
/// The length of a packed file's head.
pub const HEAD: usize = 40;
/// The most bytes in a piece, unpacked.
pub const PIECE: usize = 64 * 1024;
/// How hard the deflater tries, 0 to 10.
const LEVEL: u8 = 9;

/// Packs a file, a piece at a time.
#[derive(Debug, Default)]
pub struct Packer {
    /// Bytes not yet in a piece, fewer than [`PIECE`].
    waiting: Vec<u8>,
    length: u64,
    written: u64,
    /// The different pieces by their bytes' hash, packed form compared before two are called equal.
    known: BTreeMap<u64, Vec<u32>>,
    /// Each different piece's lengths, and a second hash of another kind.
    different: Vec<Piece>,
    order: Vec<u32>,
}

#[derive(Debug, Clone, Copy)]
struct Piece {
    unpacked: u32,
    packed: u32,
    second: u64,
}

impl Packer {
    /// Begins one. The first [`HEAD`] bytes of the packed file are the caller's to leave free: what
    /// [`Packer::end`] returns goes there.
    pub fn new() -> Self {
        Self::default()
    }

    /// The next bytes of the file; `out` is given what to append to the packed one.
    pub fn push(&mut self, mut bytes: &[u8], out: &mut Vec<u8>) {
        while !bytes.is_empty() {
            let room = PIECE.saturating_sub(self.waiting.len());
            let (now, later) = bytes.split_at(room.min(bytes.len()));
            self.waiting.extend_from_slice(now);
            bytes = later;
            if self.waiting.len() >= PIECE {
                self.cut(out);
            }
        }
    }

    /// The next byte pushed begins a piece.
    pub fn cut(&mut self, out: &mut Vec<u8>) {
        if self.waiting.is_empty() {
            return;
        }
        let bytes = core::mem::take(&mut self.waiting);
        self.length += bytes.len() as u64;
        let (first, second) = (hash(&bytes, FNV), hash(&bytes, !FNV));
        // Equal by length and 128 bits of two hashes: enough against chance, and who packs a file
        // is not an adversary of its own.
        let same = self.known.entry(first).or_default();
        let found = same.iter().copied().find(|i| {
            let piece = usize::try_from(*i).ok().and_then(|i| self.different.get(i));
            piece.is_some_and(|p| p.second == second && p.unpacked as usize == bytes.len())
        });
        let which = found.unwrap_or_else(|| {
            let packed = compress_to_vec(&bytes, LEVEL);
            let which = self.different.len() as u32;
            self.different.push(Piece {
                unpacked: bytes.len() as u32,
                packed: packed.len() as u32,
                second,
            });
            self.written += packed.len() as u64;
            out.extend_from_slice(&packed);
            same.push(which);
            which
        });
        self.order.push(which);
    }

    /// Ends the file: `out` is given the last bytes to append, and the head is returned.
    pub fn end(mut self, out: &mut Vec<u8>) -> [u8; HEAD] {
        self.cut(out);
        for piece in &self.different {
            out.extend_from_slice(&piece.unpacked.to_le_bytes());
            out.extend_from_slice(&piece.packed.to_le_bytes());
        }
        for which in &self.order {
            out.extend_from_slice(&which.to_le_bytes());
        }
        let head = MAGIC
            .into_iter()
            .chain(self.length.to_le_bytes())
            .chain((HEAD as u64 + self.written).to_le_bytes())
            .chain((self.different.len() as u32).to_le_bytes())
            .chain((self.order.len() as u32).to_le_bytes());
        let mut all = [0; HEAD];
        all.iter_mut().zip(head).for_each(|(to, from)| *to = from);
        all
    }
}

const FNV: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a over words of eight bytes, folded, from `state`.
fn hash(bytes: &[u8], mut state: u64) -> u64 {
    for word in bytes.chunks(8) {
        let word = word.iter().fold(0u64, |w, b| w << 8 | u64::from(*b));
        state = (state ^ word).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        state ^= state >> 29;
    }
    state
}

/// Why a packed file cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refused {
    /// It does not begin as one does.
    NotPacked,
    /// Its table does not hold together, or a piece is not what the table says.
    Damaged,
    /// What is asked for goes past the file's end.
    PastTheEnd,
}

impl core::fmt::Display for Refused {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Refused::NotPacked => "not a packed file",
            Refused::Damaged => "the packed file is damaged",
            Refused::PastTheEnd => "past the end of the packed file",
        })
    }
}

impl core::error::Error for Refused {}

/// A range of the packed file: where it begins and how long it is.
pub type Range = (u64, u32);

/// A packed file's head, read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Head {
    length: u64,
    table: u64,
    different: u32,
    pieces: u32,
}

impl Head {
    /// Reads the first [`HEAD`] bytes of a file.
    pub fn read(bytes: &[u8]) -> Result<Head, Refused> {
        let bytes = bytes.strip_prefix(&MAGIC).ok_or(Refused::NotPacked)?;
        let mut numbers = Numbers(bytes);
        let mut next = || {
            Some(Head {
                length: numbers.long()?,
                table: numbers.long()?,
                different: numbers.short()?,
                pieces: numbers.short()?,
            })
        };
        next().ok_or(Refused::NotPacked)
    }

    /// Where the table is.
    pub fn table(&self) -> Result<Range, Refused> {
        let bytes = u64::from(self.different) * 8 + u64::from(self.pieces) * 4;
        let bytes = u32::try_from(bytes).map_err(|_| Refused::Damaged)?;
        Ok((self.table, bytes))
    }
}

/// A packed file's table, and its pieces' places.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packed {
    length: u64,
    /// The different pieces: where each is and how long it is, packed and unpacked.
    different: Vec<(u64, u32, u32)>,
    /// The file's pieces in order: where each ends in the file, and which it is.
    pieces: Vec<(u64, u32)>,
}

impl Packed {
    /// Reads the table, the bytes [`Head::table`] names.
    pub fn read(head: &Head, table: &[u8]) -> Result<Packed, Refused> {
        let (_, bytes) = head.table()?;
        if table.len() != bytes as usize {
            return Err(Refused::Damaged);
        }
        let mut numbers = Numbers(table);
        let mut different = Vec::with_capacity(head.different as usize);
        let mut at = HEAD as u64;
        for _ in 0..head.different {
            let (unpacked, packed) = (numbers.short(), numbers.short());
            let (unpacked, packed) = unpacked.zip(packed).ok_or(Refused::Damaged)?;
            if unpacked == 0 || unpacked as usize > PIECE {
                return Err(Refused::Damaged);
            }
            different.push((at, packed, unpacked));
            at = at.checked_add(u64::from(packed)).ok_or(Refused::Damaged)?;
        }
        if at != head.table {
            return Err(Refused::Damaged);
        }
        let (mut pieces, mut end) = (Vec::with_capacity(head.pieces as usize), 0u64);
        for _ in 0..head.pieces {
            let which = numbers.short().ok_or(Refused::Damaged)?;
            let piece = different.get(which as usize).ok_or(Refused::Damaged)?;
            end = end
                .checked_add(u64::from(piece.2))
                .ok_or(Refused::Damaged)?;
            pieces.push((end, which));
        }
        if end != head.length {
            return Err(Refused::Damaged);
        }
        Ok(Packed {
            length: end,
            different,
            pieces,
        })
    }

    /// The file's length, unpacked.
    pub fn length(&self) -> u64 {
        self.length
    }

    /// The `len` bytes of the file from `offset`, with `piece` to give a piece's packed bytes and
    /// `unpacked` to keep the last ones unpacked.
    pub fn bytes<E: From<Refused>>(
        &self,
        offset: u64,
        len: u32,
        unpacked: &mut Kept,
        piece: &mut dyn FnMut(Range) -> Result<Vec<u8>, E>,
    ) -> Result<Vec<u8>, E> {
        let end = offset.checked_add(u64::from(len));
        let end = end
            .filter(|end| *end <= self.length)
            .ok_or(Refused::PastTheEnd)?;
        let mut out = Vec::with_capacity(len as usize);
        let mut at = offset;
        let first = self.pieces.partition_point(|(end, _)| *end <= offset);
        for (piece_end, which) in self.pieces.iter().skip(first) {
            if at >= end {
                break;
            }
            let (from, packed, size) =
                (self.different.get(*which as usize).copied()).ok_or(Refused::Damaged)?;
            let bytes = unpacked.get(*which, || -> Result<Vec<u8>, E> {
                let bytes = decompress_to_vec_with_limit(&piece((from, packed))?, PIECE);
                let bytes = bytes.ok().filter(|b| b.len() == size as usize);
                bytes.ok_or_else(|| Refused::Damaged.into())
            })?;
            let begins = piece_end - u64::from(size);
            let part = usize::try_from(at - begins)
                .ok()
                .zip(usize::try_from(end.min(*piece_end) - begins).ok());
            let part = part.and_then(|(a, b)| bytes.get(a..b));
            out.extend_from_slice(part.ok_or(Refused::Damaged)?);
            at = *piece_end;
        }
        Ok(out)
    }
}

/// The pieces unpacked last, so that a file read bit by bit is not unpacked bit by bit.
#[derive(Debug, Clone)]
pub struct Kept {
    most: usize,
    /// The one used last is last.
    pieces: Vec<(u32, Vec<u8>)>,
}

impl Kept {
    /// Keeps at most `most` pieces, one at least.
    pub fn new(most: usize) -> Self {
        Kept {
            most: most.max(1),
            pieces: Vec::new(),
        }
    }

    fn get<E>(
        &mut self,
        which: u32,
        unpack: impl FnOnce() -> Result<Vec<u8>, E>,
    ) -> Result<&[u8], E> {
        let piece = match self.pieces.iter().position(|(w, _)| *w == which) {
            Some(i) => self.pieces.remove(i),
            None => {
                let piece = (which, unpack()?);
                if self.pieces.len() >= self.most {
                    self.pieces.remove(0);
                }
                piece
            }
        };
        self.pieces.push(piece);
        Ok(self.pieces.last().map_or(&[], |(_, bytes)| bytes))
    }
}

/// Little-endian numbers, one after another.
struct Numbers<'a>(&'a [u8]);

impl Numbers<'_> {
    fn short(&mut self) -> Option<u32> {
        let (number, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(u32::from_le_bytes(*number))
    }

    fn long(&mut self) -> Option<u64> {
        let (number, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(u64::from_le_bytes(*number))
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use proptest::prelude::*;

    use super::*;

    /// `parts` packed, a piece begun at each.
    fn packed(parts: &[Vec<u8>]) -> Vec<u8> {
        let (mut packer, mut out) = (Packer::new(), vec![0; HEAD]);
        for part in parts {
            packer.cut(&mut out);
            packer.push(part, &mut out);
        }
        let head = packer.end(&mut out);
        out[..HEAD].copy_from_slice(&head);
        out
    }

    fn open(file: &[u8]) -> Result<Packed, Refused> {
        let head = Head::read(file)?;
        let (at, len) = head.table()?;
        let table = usize::try_from(at).ok().and_then(|at| file.get(at..));
        let table = table.and_then(|t| t.get(..len as usize));
        Packed::read(&head, table.ok_or(Refused::Damaged)?)
    }

    fn read(file: &[u8], offset: u64, len: u32, most: usize) -> Result<Vec<u8>, Refused> {
        let packed = open(file)?;
        packed.bytes(offset, len, &mut Kept::new(most), &mut |(at, len)| {
            let at = usize::try_from(at).unwrap();
            let piece = file.get(at..).and_then(|f| f.get(..len as usize));
            piece.map(<[u8]>::to_vec).ok_or(Refused::Damaged)
        })
    }

    /// Bytes that do not deflate well, `n` of them.
    fn noise(n: usize, seed: u64) -> Vec<u8> {
        (0..n)
            .map(|i| (hash(&(i as u64).to_le_bytes(), seed) >> 13) as u8)
            .collect()
    }

    #[test]
    fn equal_files_are_kept_once_wherever_they_lie() {
        let large = noise(200_000, 7);
        let one = packed(&[b"a".to_vec(), large.clone()]);
        let four = packed(&[
            b"a".to_vec(),
            large.clone(),
            b"something else".to_vec(),
            large.clone(),
            large.clone(),
            large,
        ]);
        assert!(four.len() < one.len() + 200, "{} {}", one.len(), four.len());
        assert_eq!(open(&four).unwrap().length(), 800_015);
    }

    #[test]
    fn a_damaged_file_is_refused_and_never_a_panic() {
        let file = packed(&[noise(70_000, 1), vec![3; 70_000]]);
        assert_eq!(read(b"a tar", 0, 1, 1), Err(Refused::NotPacked));
        assert_eq!(read(&file, 139_999, 2, 1), Err(Refused::PastTheEnd));
        assert_eq!(read(&file, u64::MAX, 2, 1), Err(Refused::PastTheEnd));
        for cut in [0, 15, 16, HEAD - 1, HEAD, file.len() - 1] {
            assert!(read(&file[..cut], 0, 140_000, 1).is_err(), "{cut}");
        }
        for at in (0..HEAD).chain(file.len() - 40..file.len()) {
            for bit in [1, 0x80] {
                let mut bad = file.clone();
                bad[at] ^= bit;
                drop(read(&bad, 0, 140_000, 1));
            }
        }
    }

    proptest! {
        /// Any range of the file is there, whatever pieces it was cut in and however few are kept.
        #[test]
        fn what_is_packed_is_read(
            parts in proptest::collection::vec((0usize..150_000, 0u64..4), 0..5),
            at in 0.0f64..1.0, len in 0.0f64..1.0, most in 0usize..4,
        ) {
            let parts: Vec<_> = parts.into_iter().map(|(n, seed)| noise(n, seed)).collect();
            let file = packed(&parts);
            let whole = parts.concat();
            prop_assert_eq!(open(&file).unwrap().length(), whole.len() as u64);
            let from = (whole.len() as f64 * at) as usize;
            let to = from + ((whole.len() - from) as f64 * len) as usize;
            let got = read(&file, from as u64, (to - from) as u32, most).unwrap();
            prop_assert!(got == whole[from..to]);
        }
    }
}
