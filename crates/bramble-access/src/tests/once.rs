//! The once-only memory (`spec/adapters.md`, section 1, rule 7): nothing taken twice inside its
//! window, nothing remembered beyond it, and a full memory refuses rather than forgets.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use proptest::prelude::*;

use crate::hook::Millis;
use crate::once::{NotTaken, Once};

/// How many cases the property runs (the hand-back tier states it).
pub(super) const ONCE_CASES: u32 = 1_024;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(ONCE_CASES))]

    /// Steps of a clock that never goes back, each taking one of eight hashes with a window of
    /// its own, into a memory of at most four.
    #[test]
    fn nothing_twice_and_nothing_beyond(
        steps in prop::collection::vec((0u8..8, 0u64..2_000, 0u64..3_000), 1..200),
    ) {
        let mut once = Once::new(4);
        let mut now: Millis = 10_000;
        // What the memory took, and until when: the model it is held to.
        let mut taken: BTreeMap<u8, Millis> = BTreeMap::new();
        for (key, gap, window) in steps {
            now += gap;
            let hash = [key; 32];
            let until = now + window;
            let open: Vec<u8> = taken.iter().filter(|(_, u)| **u >= now).map(|(k, _)| *k).collect();
            match once.take(hash, until, now) {
                Ok(()) => {
                    // Never twice inside a window that has not ended.
                    prop_assert!(!open.contains(&key), "{key} taken twice at {now}");
                    prop_assert!(open.len() < 4, "taken past the bound");
                    taken.insert(key, until);
                }
                Err(NotTaken::Again) => prop_assert!(open.contains(&key)),
                Err(NotTaken::Full(free)) => {
                    // Full: it remembers four whose windows are open, and says when one ends.
                    prop_assert!(!open.contains(&key));
                    prop_assert_eq!(open.len(), 4);
                    let first = taken.values().filter(|u| **u >= now).min().copied();
                    prop_assert_eq!(Some(free), first.map(|f| f + 1));
                }
            }
            // Nothing is remembered beyond its window.
            prop_assert!(once.len() <= 4);
            prop_assert!(once.oldest().is_none_or(|o| o >= now));
            for k in 0u8..8 {
                let open = taken.get(&k).is_some_and(|u| *u >= now);
                prop_assert_eq!(once.holds(&[k; 32], now), open, "{} at {}", k, now);
            }
        }
    }
}

#[test]
fn a_window_that_has_ended_is_forgotten() {
    let mut once = Once::new(1);
    assert_eq!(once.take([1; 32], 100, 50), Ok(()));
    assert_eq!(once.take([1; 32], 100, 100), Err(NotTaken::Again));
    assert_eq!(once.take([2; 32], 300, 100), Err(NotTaken::Full(101)));
    assert_eq!(once.take([2; 32], 300, 101), Ok(()));
    assert_eq!(once.take([1; 32], 400, 101), Err(NotTaken::Full(301)));
}
