//! Sound as a WAV file, for the ear of who checks it elsewhere.

/// These samples, `rate` a second for each of `channels`, turn about.
pub(crate) fn wav(rate: u32, channels: u8, samples: impl ExactSizeIterator<Item = i16>) -> Vec<u8> {
    let frame = u16::from(channels) * 2;
    let long = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend(b"RIFF");
    out.extend((36 + long).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    // Whole numbers, one after another.
    out.extend(1u16.to_le_bytes());
    out.extend(u16::from(channels).to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * u32::from(frame)).to_le_bytes());
    out.extend(frame.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(long.to_le_bytes());
    out.extend(samples.flat_map(i16::to_le_bytes));
    out
}

#[cfg(test)]
mod tests {
    use super::wav;

    #[test]
    fn a_file_says_what_it_holds() {
        let file = wav(48_000, 2, [1i16, -1, 2, -2].into_iter());
        let number = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap());
        assert_eq!((file.len(), number(4), number(40)), (52, 44, 8));
        assert_eq!((number(24), number(28)), (48_000, 192_000));
        assert_eq!(file[44..48], [1, 0, 255, 255]);
    }
}
