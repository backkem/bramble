//! Numbers for things met while the bytes run by: given once, found again by a hash, taken back by a sweep.
//! All its memory is taken when it is made.

use alloc::vec;
use alloc::vec::Vec;

/// Which numbers are given. What a number stands for is its owner's to keep.
#[derive(Debug)]
pub(crate) struct Index {
    /// By hash, one after another where two meet; nought is an empty place, so nought is never given.
    places: Vec<u16>,
    /// The first number never given yet, and the end of them.
    next: u16,
    most: u16,
    /// Given once and taken back, the lowest last.
    free: Vec<u16>,
    first: u16,
}

impl Index {
    /// Gives the numbers from `first`, which is not nought, to before `most`.
    pub(crate) fn new(first: u16, most: u16) -> Self {
        Self {
            places: vec![0; (usize::from(most) * 2).next_power_of_two()],
            next: first,
            most,
            free: Vec::with_capacity(usize::from(most)),
            first,
        }
    }

    fn place(&self, hash: u32) -> usize {
        // The upper bits of a product with the golden ratio are well mixed.
        let bits = self.places.len().trailing_zeros();
        (hash.wrapping_mul(0x9e37_79b1) >> (32 - bits)) as usize
    }

    /// The number with this hash that `is` the one.
    pub(crate) fn find(&self, hash: u32, is: impl Fn(u16) -> bool) -> Option<u16> {
        let around = self.places.len() - 1;
        let mut at = self.place(hash);
        loop {
            // Never full: twice as many places as numbers.
            match self.places[at] {
                0 => return None,
                number if is(number) => return Some(number),
                _ => at = (at + 1) & around,
            }
        }
    }

    /// Gives a number to what has this hash and was not found. None if there is none left: sweep.
    pub(crate) fn give(&mut self, hash: u32) -> Option<u16> {
        let number = match self.free.pop() {
            Some(number) => number,
            None if self.next < self.most => {
                self.next += 1;
                self.next - 1
            }
            None => return None,
        };
        self.put(hash, number);
        Some(number)
    }

    fn put(&mut self, hash: u32, number: u16) {
        let around = self.places.len() - 1;
        let mut at = self.place(hash);
        while self.places[at] != 0 {
            at = (at + 1) & around;
        }
        self.places[at] = number;
    }

    /// Takes back every number that is not `live`. How many can be given after it.
    pub(crate) fn sweep(&mut self, live: impl Fn(u16) -> bool, hash: impl Fn(u16) -> u32) -> usize {
        self.places.fill(0);
        self.free.clear();
        for number in (self.first..self.next).rev() {
            if live(number) {
                self.put(hash(number), number);
            } else {
                self.free.push(number);
            }
        }
        self.free.len() + usize::from(self.most - self.next)
    }
}

/// Which numbers are in use, a bit each.
#[derive(Debug)]
pub(crate) struct Live(Vec<u64>);

impl Live {
    pub(crate) fn new() -> Self {
        Self(vec![0; 1 << 10])
    }

    pub(crate) fn clear(&mut self) {
        self.0.fill(0);
    }

    pub(crate) fn mark(&mut self, number: u16) {
        self.0[usize::from(number >> 6)] |= 1 << (number & 63);
    }

    /// Marks what is marked there too.
    pub(crate) fn join(&mut self, other: &Self) {
        for (word, more) in self.0.iter_mut().zip(&other.0) {
            *word |= more;
        }
    }

    /// How many are in use.
    pub(crate) fn count(&self) -> usize {
        self.0.iter().map(|word| word.count_ones() as usize).sum()
    }

    pub(crate) fn has(&self, number: u16) -> bool {
        self.0[usize::from(number >> 6)] & (1 << (number & 63)) != 0
    }
}

impl Index {
    /// How many numbers are given now.
    pub(crate) fn given(&self) -> usize {
        usize::from(self.next - self.first) - self.free.len()
    }

    /// The end of the numbers ever given.
    pub(crate) fn end(&self) -> u16 {
        self.next
    }
}
