//! What stands in a cell: a character, half of a wide one, or a letter with its marks; a number for each met.

use crate::index::{Index, Live};
use alloc::vec;
use alloc::vec::Vec;
use unicode_width::UnicodeWidthChar;

/// The character in the lower 21 bits, or a cluster's number; above it what kind of entry it is.
type Entry = u32;
const CLUSTER: Entry = 1 << 24;
const RIGHT: Entry = 1 << 25;
/// What tells one entry from another; the rest follows from it.
const KEY: Entry = (1 << 26) - 1;
const WIDE: Entry = 1 << 26;
const MARK: Entry = 1 << 27;

/// Characters of one cluster at most; what comes on top is left out.
const LONGEST: usize = 12;

/// How many cells a character takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Takes {
    /// None: it goes onto the character before it.
    None,
    One,
    /// Two, and the number of its right half.
    Two(u16),
}

/// What cells can hold, each by its number. Below 256 a number is the character itself; nought is a cell
/// never written.
#[derive(Debug)]
pub struct Glyphs {
    all: Vec<Entry>,
    index: Index,
    /// Of each cluster where its characters begin, how many they are, and the number it was given.
    clusters: Vec<(u32, u8, u16)>,
    text: Vec<char>,
    turn: u32,
}

/// What a cell holds, for whoever draws or copies it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph<'a> {
    /// Nothing was ever written there.
    Blank,
    /// The character.
    One(char),
    /// The right half of a wide one.
    Right(char),
    /// A character and what goes onto it.
    Cluster(&'a [char]),
}

fn hash_all(text: &[char]) -> u32 {
    text.iter().fold(CLUSTER, |hash, c| {
        (hash.rotate_left(5) ^ u32::from(*c)).wrapping_mul(0x9e37_79b1)
    })
}

impl Glyphs {
    /// How many there are at most.
    pub const MOST: u16 = u16::MAX;
    /// The first number that is not the character itself.
    const FIRST: u16 = 256;
    const CLUSTERS: usize = 8192;

    pub(crate) fn new() -> Self {
        let mut all = vec![0; usize::from(Self::MOST)];
        for (entry, c) in all.iter_mut().zip(0..u32::from(Self::FIRST)) {
            *entry = c;
        }
        let mut glyphs = Self {
            all,
            index: Index::new(Self::FIRST, Self::MOST),
            clusters: Vec::with_capacity(Self::CLUSTERS),
            text: Vec::with_capacity(Self::CLUSTERS * 4),
            turn: 0,
        };
        // Always there, for what finds no room.
        glyphs.entry(u32::from(char::REPLACEMENT_CHARACTER));
        glyphs
    }

    /// What number this is.
    pub(crate) const UNKNOWN: u16 = Self::FIRST;

    /// Counts how often numbers were taken back: after that, one may stand for something else.
    #[must_use]
    pub fn turn(&self) -> u32 {
        self.turn
    }

    /// What this number stands for.
    #[must_use]
    pub fn get(&self, number: u16) -> Glyph<'_> {
        let entry = self.all.get(usize::from(number)).copied().unwrap_or(0);
        if entry & CLUSTER != 0 {
            return Glyph::Cluster(self.cluster(entry));
        }
        let c = char::from_u32(entry & 0x1f_ffff).unwrap_or(char::REPLACEMENT_CHARACTER);
        match c {
            '\0' => Glyph::Blank,
            _ if entry & RIGHT != 0 => Glyph::Right(c),
            _ => Glyph::One(c),
        }
    }

    fn cluster(&self, entry: Entry) -> &[char] {
        let of = self.clusters.get((entry & 0x1f_ffff) as usize);
        let (start, length, _) = of.copied().unwrap_or_default();
        let start = start as usize;
        self.text
            .get(start..start + usize::from(length))
            .unwrap_or_default()
    }

    pub(crate) fn is_half_full(&self) -> bool {
        self.index.given() > usize::from(Self::MOST) / 2 || self.clusters.len() > Self::CLUSTERS / 2
    }

    /// Whether this is the left half of a wide character.
    #[must_use]
    pub fn is_wide(&self, number: u16) -> bool {
        number >= Self::FIRST && self.all[usize::from(number)] & WIDE != 0
    }

    /// Whether this is the right half of one.
    pub(crate) fn is_right(&self, number: u16) -> bool {
        number >= Self::FIRST && self.all[usize::from(number)] & RIGHT != 0
    }

    /// The number of a character that is not among the first 256, and what it takes. None: no number is left.
    pub(crate) fn number(&mut self, c: char) -> Option<(u16, Takes)> {
        let code = u32::from(c);
        if code < u32::from(Self::FIRST) {
            return Some((code as u16, Takes::One));
        }
        let number = self.entry(code)?;
        let entry = self.all[usize::from(number)];
        let takes = if entry & WIDE != 0 {
            Takes::Two(self.entry(code | RIGHT)?)
        } else if entry & MARK != 0 {
            Takes::None
        } else {
            Takes::One
        };
        Some((number, takes))
    }

    fn entry(&mut self, key: Entry) -> Option<u16> {
        let all = &self.all;
        if let Some(number) = self.index.find(key, |n| all[usize::from(n)] & KEY == key) {
            return Some(number);
        }
        let number = self.index.give(key)?;
        let kind = if key & RIGHT != 0 {
            0
        } else {
            match char::from_u32(key).and_then(UnicodeWidthChar::width) {
                Some(0) => MARK,
                Some(2) => WIDE,
                _ => 0,
            }
        };
        self.all[usize::from(number)] = key | kind;
        Some(number)
    }

    /// The number of what `number` stands for with `mark` on it. None: no number is left.
    pub(crate) fn with(&mut self, number: u16, mark: char) -> Option<u16> {
        let mut text = ['\0'; LONGEST];
        let mut length = 0;
        let entry = self.all[usize::from(number)];
        match self.get(number) {
            Glyph::Cluster(all) => {
                length = all.len();
                text[..length].copy_from_slice(all);
            }
            Glyph::One(c) => {
                text[0] = c;
                length = 1;
            }
            Glyph::Blank | Glyph::Right(_) => {}
        }
        if length == LONGEST || length == 0 {
            return Some(number);
        }
        text[length] = mark;
        let text = &text[..=length];
        let hash = hash_all(text);
        let same = |n| {
            let entry = self.all[usize::from(n)];
            entry & CLUSTER != 0 && self.cluster(entry) == text
        };
        if let Some(number) = self.index.find(hash, same) {
            return Some(number);
        }
        if self.clusters.len() == Self::CLUSTERS
            || self.text.len() + text.len() > self.text.capacity()
        {
            return None;
        }
        let number = self.index.give(hash)?;
        self.all[usize::from(number)] = CLUSTER | entry & WIDE | self.clusters.len() as u32;
        self.clusters
            .push((self.text.len() as u32, text.len() as u8, number));
        self.text.extend_from_slice(text);
        Some(number)
    }

    /// Takes back what no cell holds. How many can be given after it.
    pub(crate) fn sweep(&mut self, live: &Live) -> usize {
        let live = |n| n == Self::UNKNOWN || live.has(n);
        self.turn = self.turn.wrapping_add(1);
        // The clusters that live move together, in the order they came.
        let (mut kept, mut end) = (0, 0);
        for old in 0..self.clusters.len() {
            let (start, length, number) = self.clusters[old];
            if !live(number) {
                continue;
            }
            let start = start as usize;
            self.text
                .copy_within(start..start + usize::from(length), end);
            self.clusters[kept] = (end as u32, length, number);
            let holder = &mut self.all[usize::from(number)];
            *holder = CLUSTER | *holder & WIDE | kept as u32;
            kept += 1;
            end += usize::from(length);
        }
        self.clusters.truncate(kept);
        self.text.truncate(end);
        let this = &self.all;
        let (clusters, text) = (&self.clusters, &self.text);
        let numbers = self.index.sweep(live, |n| {
            let entry = this[usize::from(n)];
            if entry & CLUSTER == 0 {
                return entry & KEY;
            }
            let (start, length, _) = clusters[(entry & 0x1f_ffff) as usize];
            let start = start as usize;
            hash_all(&text[start..start + usize::from(length)])
        });
        // Room for clusters counts as eight times what it is, since so much rarer are they.
        let clusters = (Self::CLUSTERS - kept).min((self.text.capacity() - end) / 4);
        numbers.min(clusters * 8)
    }
}
