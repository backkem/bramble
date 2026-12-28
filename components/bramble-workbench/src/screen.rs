//! The console as the pages see it: what the program wrote lately, and what is typed to it.

use std::collections::VecDeque;

/// How much of the output is kept for a page that opens: enough for a full screen drawn anew
/// and the lines before it.
pub const KEPT: usize = 256 * 1024;
/// How much a slow page may be behind before it is let go: it opens the screen again.
const BEHIND: usize = 4 * 1024 * 1024;

/// What the program wrote, by its place in all it ever wrote.
#[derive(Debug, Default)]
pub struct Screen {
    bytes: VecDeque<u8>,
    end: u64,
}

impl Screen {
    /// The program wrote `data`.
    pub fn write(&mut self, data: &[u8]) {
        self.bytes.extend(data);
        self.end = self.end.saturating_add(data.len() as u64);
        let over = self.bytes.len().saturating_sub(BEHIND);
        self.bytes.drain(..over);
    }

    /// Where all it wrote ends.
    pub fn end(&self) -> u64 {
        self.end
    }

    /// Where a page that opens now starts: the last [`KEPT`] bytes.
    pub fn start(&self) -> u64 {
        self.end.saturating_sub(self.bytes.len().min(KEPT) as u64)
    }

    /// Up to `max` bytes from place `at`; none when that far back is no longer kept.
    pub fn from(&self, at: u64, max: usize) -> Option<Vec<u8>> {
        let back = usize::try_from(self.end.checked_sub(at)?).ok()?;
        let skip = self.bytes.len().checked_sub(back)?;
        Some(self.bytes.iter().skip(skip).take(max).copied().collect())
    }
}

/// The window size as wasmshim's console takes it in its input: columns, rows.
pub fn resized((columns, rows): (u16, u16)) -> Vec<u8> {
    format!("\x1b[48;{rows};{columns};0;0t").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// A page that follows gets every byte once, in order, whatever the pieces.
        #[test]
        fn a_page_that_follows_misses_nothing(
            writes in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..50), 0..20),
            max in 1usize..40,
        ) {
            let mut screen = Screen::default();
            let (mut at, mut got, mut wrote) = (screen.start(), Vec::new(), Vec::new());
            for w in writes {
                screen.write(&w);
                wrote.extend_from_slice(&w);
                while at < screen.end() {
                    let piece = screen.from(at, max).unwrap();
                    prop_assert!(!piece.is_empty() && piece.len() <= max);
                    at += piece.len() as u64;
                    got.extend(piece);
                }
            }
            prop_assert_eq!(got, wrote);
        }
    }

    #[test]
    fn a_page_far_behind_is_let_go() {
        let mut screen = Screen::default();
        screen.write(&vec![b'a'; BEHIND]);
        assert_eq!(screen.from(0, 1), Some(b"a".to_vec()));
        screen.write(b"b");
        assert_eq!(screen.from(0, 1), None);
        assert_eq!(screen.from(screen.end(), 1), Some(Vec::new()));
        assert_eq!(screen.end() - screen.start(), KEPT as u64);
    }
}
