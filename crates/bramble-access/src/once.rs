//! What the core remembers so that a credential is taken once (`spec/adapters.md`, section 1,
//! rule 7, and section 2): a hash of each, until its window ends.
//!
//! Bounded by memory, never by forgetting: when it holds [`ONCE_AT_MOST`] it refuses a new one
//! (`429`) rather than drop one whose window is still open, since a hash dropped early is a
//! request that can be sent again. The caller supplies the time; nothing survives a restart, which
//! is why the core refuses what is dated at or before its start.

use alloc::collections::{BTreeMap, BTreeSet};

use crate::hook::Millis;

/// How many the core remembers at once: 65,536, about 6 MiB (two ordered entries of 40 bytes
/// each, with their trees). Fifteen minutes of a window at that bound is 72 requests taken once
/// a second, past what a household's tools send.
pub(crate) const ONCE_AT_MOST: usize = 65_536;

/// Why a credential was not taken once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotTaken {
    /// It was taken before, and its window has not ended.
    Again,
    /// The memory is full: the first window ends at this time.
    Full(Millis),
}

/// The hashes taken, each until the end of its window.
#[derive(Clone, Debug, Default)]
pub(crate) struct Once {
    pub(crate) at_most: usize,
    until: BTreeMap<[u8; 32], Millis>,
    order: BTreeSet<(Millis, [u8; 32])>,
}

impl Once {
    /// A memory of at most `at_most` hashes.
    pub(crate) fn new(at_most: usize) -> Once {
        Once {
            at_most,
            until: BTreeMap::new(),
            order: BTreeSet::new(),
        }
    }

    /// How many are remembered.
    pub(crate) fn len(&self) -> usize {
        self.until.len()
    }

    /// Whether `hash` is remembered at `now`.
    #[cfg(test)]
    pub(crate) fn holds(&self, hash: &[u8; 32], now: Millis) -> bool {
        self.until.get(hash).is_some_and(|&u| u >= now)
    }

    /// The latest end of a window remembered, if any.
    #[cfg(test)]
    pub(crate) fn oldest(&self) -> Option<Millis> {
        self.order.first().map(|(u, _)| *u)
    }

    /// Takes `hash` at `now`, to be remembered until `until` (its window's end, inclusive).
    pub(crate) fn take(
        &mut self,
        hash: [u8; 32],
        until: Millis,
        now: Millis,
    ) -> Result<(), NotTaken> {
        self.forget(now);
        if self.until.contains_key(&hash) {
            return Err(NotTaken::Again);
        }
        if self.until.len() >= self.at_most {
            let first = self.order.first().map_or(now, |(u, _)| *u);
            return Err(NotTaken::Full(first.saturating_add(1)));
        }
        if until < now {
            // Its window has ended: nothing to remember, and the verifier refuses it anyway.
            return Ok(());
        }
        self.until.insert(hash, until);
        self.order.insert((until, hash));
        Ok(())
    }

    /// Forgets what ended before `now`.
    fn forget(&mut self, now: Millis) {
        while let Some(&(until, hash)) = self.order.first() {
            if until >= now {
                break;
            }
            self.order.pop_first();
            self.until.remove(&hash);
        }
    }
}
