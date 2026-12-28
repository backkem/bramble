//! The numbers of a control sequence.

/// At most so many; more are left out.
const MOST: usize = 32;

/// The numbers between `CSI` and the letter that ends it.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Args {
    values: [u16; MOST],
    /// Of each number whether a colon stood before it: it says more of the one before.
    joined: u32,
    count: usize,
}

impl Args {
    pub(crate) fn digit(&mut self, digit: u8) {
        self.count = self.count.max(1);
        if let Some(value) = self.values.get_mut(self.count - 1) {
            *value = value.saturating_mul(10).saturating_add(u16::from(digit));
        }
    }

    pub(crate) fn next(&mut self, joined: bool) {
        self.count = self.count.max(1);
        if self.count < MOST {
            self.values[self.count] = 0;
            self.joined |= u32::from(joined) << self.count;
        }
        self.count = (self.count + 1).min(MOST + 1);
    }

    pub(crate) fn len(&self) -> usize {
        self.count.min(MOST)
    }

    /// The number at `at`; nought where nothing was said.
    pub(crate) fn get(&self, at: usize) -> u16 {
        if at < self.len() { self.values[at] } else { 0 }
    }

    /// The number at `at` as a count: at least one.
    pub(crate) fn many(&self, at: usize) -> usize {
        usize::from(self.get(at).max(1))
    }

    /// How many numbers after `at` say more of it.
    pub(crate) fn more(&self, at: usize) -> usize {
        (at + 1..self.len())
            .take_while(|next| self.joined & (1 << next) != 0)
            .count()
    }
}
