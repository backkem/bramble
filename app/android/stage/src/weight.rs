//! What memory it takes to make a file ready, said before that is begun: one that the phone has none for is refused.

use std::io::{self, Read, Seek, SeekFrom};

/// What the compiler takes for each byte of a file that is compiled. Of those measured the large ones took 11 to 25,
/// small ones 35 with [`BESIDE`] not counted; no file is held to it, and one made to be hard may take more.
const TIMES: u64 = 25;

/// What is taken beside that, whatever the file: in bytes.
const BESIDE: u64 = 50_000_000;

/// The memory, in bytes, that is wanted to make this file ready.
///
/// Counted is what is compiled: every section but the custom ones at the file's own level, by which an environment
/// brings its files. All of the file is held while it is compiled, so that is counted once.
///
/// # Errors
/// It cannot be read.
pub fn takes(file: &mut (impl Read + Seek)) -> io::Result<u64> {
    let long = file.seek(SeekFrom::End(0))?;
    let compiled = compiled(file, long)?;
    Ok(compiled
        .saturating_mul(TIMES)
        .saturating_add(BESIDE)
        .saturating_add(long))
}

/// How much is compiled of a file that ends at `end`, as its sections say. What is damaged ends the count: that it is, the
/// engine says.
fn compiled(file: &mut (impl Read + Seek), end: u64) -> io::Result<u64> {
    // The magic number and the version.
    let (mut at, mut sum) = (8_u64, 0_u64);
    while at < end {
        file.seek(SeekFrom::Start(at))?;
        // Its kind and its length, which is no longer than five bytes.
        let mut head = Vec::with_capacity(6);
        file.by_ref().take(6).read_to_end(&mut head)?;
        let Some((&kind, after)) = head.split_first() else {
            break;
        };
        let Some((long, taken)) = number(after) else {
            break;
        };
        let next = at + 1 + taken + u64::from(long);
        // The first number of a custom section is zero, in a module as in a component.
        if kind != 0 {
            sum += next.min(end) - at;
        }
        at = next;
    }
    Ok(sum)
}

/// The LEB128 number of 32 bits at the beginning, and how many bytes it took.
fn number(bytes: &[u8]) -> Option<(u32, u64)> {
    let mut number = 0_u64;
    for (n, byte) in bytes.iter().take(5).enumerate() {
        number |= u64::from(byte & 0x7f) << (7 * n);
        if byte & 0x80 == 0 {
            return Some((u32::try_from(number).ok()?, n as u64 + 1));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn section(kind: u8, long: usize) -> Vec<u8> {
        let mut bytes = vec![kind];
        let mut left = long;
        loop {
            let low = (left & 0x7f) as u8;
            left >>= 7;
            bytes.push(low | if left > 0 { 0x80 } else { 0 });
            if left == 0 {
                break;
            }
        }
        bytes.resize(bytes.len() + long, 0xff);
        bytes
    }

    fn file(sections: &[(u8, usize)]) -> Vec<u8> {
        let sections = sections
            .iter()
            .flat_map(|(kind, long)| section(*kind, *long));
        b"\0asm\x0d\0\x01\0"
            .iter()
            .copied()
            .chain(sections)
            .collect()
    }

    fn weighs(bytes: &[u8]) -> u64 {
        takes(&mut Cursor::new(bytes)).unwrap() - bytes.len() as u64
    }

    #[test]
    fn custom_sections_are_not_compiled() {
        let bytes = file(&[(1, 1000), (0, 300_000), (7, 20), (0, 0)]);
        assert_eq!(weighs(&bytes), BESIDE + TIMES * (1003 + 22));
    }

    #[test]
    fn what_is_no_file_of_the_kind_is_no_panic() {
        for bytes in [
            &b""[..],
            b"\0asm",
            b"\0asm\x0d\0\x01\0",
            b"\0asm\x0d\0\x01\0\x01",
        ] {
            assert_eq!(weighs(bytes), BESIDE);
        }
        let mut endless = file(&[]);
        endless.extend([1, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
        assert_eq!(weighs(&endless), BESIDE);
        // A section that says it goes on past the end.
        let cut = file(&[(1, 1000)]);
        assert_eq!(weighs(&cut[..500]), BESIDE + TIMES * 492);
    }
}
