//! A root filesystem image kept as a file beside a workbench: wasmshim's `linux:host/blob` served
//! from the device's own files (decision 0096).
//!
//! The image is a tar of any size, plain or packed ([`bramble_packed`], decision 0117). The host
//! serves the directory a workbench came with, or the files inside a development environment's one
//! file, as a disk nobody writes; a range of the file is read when the guest first touches it, so
//! the image is in no component and is never held whole. The guest reads it as words (`blob-words`),
//! as every image provider composed with wasmshim's node serves it.

use bramble_packed::{Head, Kept, Packed, Refused};

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;

/// The disk the image is a file of, when the device's config names none (`app.bramble.files`): the one a
/// box's host serves a workbench's files as.
pub const DISK: &str = "workbench-files";

/// How many pieces of a packed image are kept unpacked: 2 MB.
const KEPT: usize = 32;

/// How many of a file's first bytes [`Image::open`] wants.
pub const FIRST: usize = bramble_packed::HEAD;

/// An image: how long it is, and how its bytes are read.
#[derive(Debug)]
pub struct Image {
    length: u64,
    packed: Option<(Packed, Kept)>,
}

/// Why an image's bytes are not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// They are asked for past its end.
    PastTheEnd,
    /// It is damaged, and how.
    Damaged(String),
}

impl From<Refused> for Trouble {
    fn from(e: Refused) -> Self {
        match e {
            Refused::PastTheEnd => Trouble::PastTheEnd,
            e => Trouble::Damaged(format!("the image: {e}")),
        }
    }
}

/// What goes wrong while a packed image is read: with it, or in reading its file.
enum Either<E> {
    Packed(Refused),
    Read(E),
}

impl<E> From<Refused> for Either<E> {
    fn from(e: Refused) -> Self {
        Either::Packed(e)
    }
}

impl Image {
    /// The image in a file of `length` bytes that begins with `head`, its first [`FIRST`] or all it has;
    /// `range` reads the file as it is.
    pub fn open<E: From<Trouble>>(
        length: u64,
        head: &[u8],
        range: impl FnOnce(u64, u32) -> Result<Vec<u8>, E>,
    ) -> Result<Image, E> {
        if !head.starts_with(&bramble_packed::MAGIC) {
            return Ok(Image {
                length,
                packed: None,
            });
        }
        let head = Head::read(head).map_err(Trouble::from)?;
        let (at, len) = head.table().map_err(Trouble::from)?;
        let packed = Packed::read(&head, &range(at, len)?).map_err(Trouble::from)?;
        Ok(Image {
            length: packed.length(),
            packed: Some((packed, Kept::new(KEPT))),
        })
    }

    /// The image's length, unpacked.
    pub fn length(&self) -> u64 {
        self.length
    }

    /// Exactly `len` bytes of the image from `offset`; `range` reads the file as it is.
    pub fn read<E: From<Trouble>>(
        &mut self,
        offset: u64,
        len: u32,
        range: impl Fn(u64, u32) -> Result<Vec<u8>, E>,
    ) -> Result<Vec<u8>, E> {
        let Some((packed, kept)) = &mut self.packed else {
            return range(offset, len);
        };
        let read = packed.bytes(offset, len, kept, &mut |(at, len)| {
            range(at, len).map_err(Either::Read)
        });
        read.map_err(|e| match e {
            Either::Packed(e) => Trouble::from(e).into(),
            Either::Read(e) => e,
        })
    }
}

/// `bytes` as little-endian words, the last one filled up with zeros.
pub fn words(bytes: &[u8]) -> Vec<u64> {
    bytes
        .chunks(8)
        .map(|c| {
            let mut w = [0u8; 8];
            for (to, from) in w.iter_mut().zip(c) {
                *to = *from;
            }
            u64::from_le_bytes(w)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use bramble_packed::Packer;
    use proptest::prelude::*;

    use super::*;

    fn at(file: &[u8], from: u64, len: u32) -> Result<Vec<u8>, Trouble> {
        let from = usize::try_from(from).unwrap();
        let part = file.get(from..).and_then(|f| f.get(..len as usize));
        part.map(<[u8]>::to_vec).ok_or(Trouble::PastTheEnd)
    }

    #[test]
    fn a_tar_is_read_the_same_plain_and_packed() {
        let tar: Vec<u8> = (0..300_000u32).map(|i| (i / 7) as u8 | 1).collect();
        let (mut packer, mut packed) = (Packer::new(), vec![0; FIRST]);
        packer.push(&tar, &mut packed);
        let head = packer.end(&mut packed);
        packed[..FIRST].copy_from_slice(&head);
        for file in [&tar, &packed] {
            let first = &file[..FIRST];
            let mut image = Image::open(file.len() as u64, first, |a, n| at(file, a, n)).unwrap();
            assert_eq!(image.length(), 300_000);
            let mut read = |a, n| image.read(a, n, |a, n| at(file, a, n));
            for (a, n) in [(0, 512), (65_000, 2_000), (299_999, 1), (300_000, 0)] {
                assert_eq!(read(a, n).unwrap(), tar[a as usize..][..n as usize]);
            }
            assert_eq!(read(299_999, 2), Err(Trouble::PastTheEnd));
        }
        packed[20] ^= 1;
        let open = Image::open(1, &packed[..FIRST], |a, n| at(&packed, a, n));
        assert!(matches!(open, Err(Trouble::Damaged(_))));
    }

    proptest! {
        /// The words hold the bytes, in order, and nothing but zeros after them.
        #[test]
        fn words_hold_the_bytes(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
            let words = super::words(&bytes);
            prop_assert_eq!(words.len(), bytes.len().div_ceil(8));
            let back: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
            prop_assert_eq!(&back[..bytes.len()], &bytes[..]);
            prop_assert!(back[bytes.len()..].iter().all(|b| *b == 0));
        }
    }
}
