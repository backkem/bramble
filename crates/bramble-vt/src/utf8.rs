//! Characters out of bytes that may be cut anywhere.

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Read {
    /// A character, and how many bytes it took.
    One(char, usize),
    /// So many bytes are none, and stand for one that is unknown.
    Bad(usize),
    /// Right so far, and not all there.
    Cut,
}

/// Reads one character at the front of `bytes`, which are not empty.
pub(crate) fn read(bytes: &[u8]) -> Read {
    let Some(&first) = bytes.first() else {
        return Read::Cut;
    };
    let (length, second, start) = match first {
        0..=0x7f => return Read::One(char::from(first), 1),
        0xc2..=0xdf => (2, 0x80..=0xbf, first & 0x1f),
        0xe0 => (3, 0xa0..=0xbf, 0),
        0xed => (3, 0x80..=0x9f, 0x0d),
        0xe1..=0xef => (3, 0x80..=0xbf, first & 0x0f),
        0xf0 => (4, 0x90..=0xbf, 0),
        0xf4 => (4, 0x80..=0x8f, 4),
        0xf1..=0xf3 => (4, 0x80..=0xbf, first & 0x07),
        _ => return Read::Bad(1),
    };
    let mut code = u32::from(start);
    for at in 1..length {
        let allowed = if at == 1 { second.clone() } else { 0x80..=0xbf };
        match bytes.get(at) {
            None => return Read::Cut,
            Some(byte) if allowed.contains(byte) => code = code << 6 | u32::from(byte & 0x3f),
            Some(_) => return Read::Bad(at),
        }
    }
    char::from_u32(code).map_or(Read::Bad(length), |c| Read::One(c, length))
}

/// How many bytes at the front are plain: a printable character of ASCII each.
pub(crate) fn plain(bytes: &[u8]) -> usize {
    const HIGH: u64 = 0x8080_8080_8080_8080;
    const ONES: u64 = 0x0101_0101_0101_0101;
    let (eights, _) = bytes.as_chunks::<8>();
    let mut at = 0;
    for eight in eights {
        let eight = u64::from_le_bytes(*eight);
        // Of each byte the upper bit is set if it is over 0x7f, is 0x7f, or is under 0x20.
        let del = (eight ^ (ONES * 0x7f)).wrapping_sub(ONES);
        let control = eight.wrapping_sub(ONES * 0x20);
        let other = (eight | del | control) & HIGH;
        if other != 0 {
            // The lowest one marked is truly one; a borrow only reaches those above it.
            return at + (other.trailing_zeros() / 8) as usize;
        }
        at += 8;
    }
    let plain = |byte: &&u8| matches!(byte, 0x20..=0x7e);
    at + bytes[at..].iter().take_while(plain).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// What is read is what the standard library reads, unknown characters among it.
        #[test]
        fn reads_as_the_library_does(bytes in proptest::collection::vec(any::<u8>(), 0..40)) {
            let (mut read_here, mut rest) = (std::string::String::new(), &bytes[..]);
            while !rest.is_empty() {
                let took = match read(rest) {
                    Read::One(c, took) => { read_here.push(c); took }
                    Read::Bad(took) => { read_here.push(char::REPLACEMENT_CHARACTER); took }
                    Read::Cut => { read_here.push(char::REPLACEMENT_CHARACTER); rest.len() }
                };
                rest = &rest[took..];
            }
            prop_assert_eq!(read_here, std::string::String::from_utf8_lossy(&bytes));
        }

        #[test]
        fn plain_counts_the_printable(
            bytes in proptest::collection::vec(prop_oneof![20 => 0x20_u8..0x7f, 1 => any::<u8>()], 0..60)
        ) {
            let one_by_one = bytes.iter().take_while(|b| (0x20..0x7f).contains(*b)).count();
            prop_assert_eq!(plain(&bytes), one_by_one);
        }
    }
}
