//! The relay's proof of work (siggy's `admission-pow.md`, section 3), found a slice at a time.
//!
//! siggy's solver finds a solution in one call. On a device whose every instant is bounded (its
//! fuel), one late solution would use up that bound, and the device would trap. Here a place
//! spends at most [`SLICE`] hashes in one instant on all its proofs together, and goes on in the
//! next. A search that passes [`TIMES`] times the work it should take gives up, so that a
//! request is never held for ever.
//!
//! The credentials are tried in siggy's order, `u64be(0)`, `u64be(1)`, and so on, so the
//! solution is the one siggy's `solve` gives.

use sha2::{Digest as _, Sha256};

/// The most hashes one instant of a place spends on proofs of work, every meeting's together.
pub(crate) const SLICE: u64 = 1 << 14;

/// How many times its expected work (`2^bits` hashes) a search may take before it gives up.
pub(crate) const TIMES: u64 = 32;

/// The inline hash's prefix (`admission-pow.md`, section 3). siggy keeps it private; the tests
/// hold this copy to siggy's `verify` and `solve`.
const INLINE_PREFIX: &[u8] = b"siggy-pow";

#[cfg(test)]
thread_local! {
    /// Every hash this thread's searches took, for the laws that bound an instant.
    pub(crate) static SPENT: core::cell::Cell<u64> = const { core::cell::Cell::new(0) };
}

/// One search for a credential.
#[derive(Clone)]
pub(crate) struct Work {
    prefix: Sha256,
    bits: u8,
    next: u64,
    limit: u64,
}

/// What a slice of a search found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    /// The credential.
    Credential([u8; 8]),
    /// Nothing yet: the budget is spent.
    More,
    /// Nothing in [`TIMES`] times the expected work.
    GivenUp,
}

impl Work {
    /// A search over `proof` (the request's canonical `RequestProof`) at `bits` (`1..=32`).
    pub(crate) fn new(proof: &[u8], bits: u8) -> Work {
        let mut prefix = Sha256::new();
        prefix.update(INLINE_PREFIX);
        prefix.update(proof);
        Work {
            prefix,
            bits,
            next: 0,
            limit: TIMES << bits.min(32),
        }
    }

    /// Its difficulty.
    pub(crate) fn bits(&self) -> u8 {
        self.bits
    }

    /// How many credentials it tried.
    pub(crate) fn tried(&self) -> u64 {
        self.next
    }

    /// Tries credentials while `budget` lasts, taking one from it for each.
    pub(crate) fn step(&mut self, budget: &mut u64) -> Found {
        while *budget > 0 {
            if self.next >= self.limit {
                return Found::GivenUp;
            }
            let credential = self.next.to_be_bytes();
            let mut h = self.prefix.clone();
            h.update(credential);
            let digest: [u8; 32] = h.finalize().into();
            *budget -= 1;
            self.next += 1;
            #[cfg(test)]
            SPENT.set(SPENT.get() + 1);
            if leading_zero_bits(&digest) >= u32::from(self.bits) {
                return Found::Credential(credential);
            }
        }
        if self.next >= self.limit {
            Found::GivenUp
        } else {
            Found::More
        }
    }
}

/// The number of leading zero bits of `hash`.
fn leading_zero_bits(hash: &[u8]) -> u32 {
    let mut n = 0;
    for &b in hash {
        if b == 0 {
            n += 8;
        } else {
            return n + b.leading_zeros();
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// A search to its end in slices, each slice's hashes kept.
    fn search(proof: &[u8], bits: u8, slice: u64) -> (Found, Vec<u64>) {
        let mut w = Work::new(proof, bits);
        let mut slices = Vec::new();
        loop {
            let mut budget = slice;
            let found = w.step(&mut budget);
            slices.push(slice - budget);
            if found != Found::More {
                return (found, slices);
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(3))]

        /// At 20 bits, wherever its solution lies, no slice passes its bound, and siggy's
        /// `verify` takes the credential. (That it is the one siggy's `solve` finds is the next
        /// law's, at difficulties a test can afford many times.)
        #[test]
        fn no_instant_passes_its_slice(proof in proptest::collection::vec(any::<u8>(), 40..160)) {
            let (found, slices) = search(&proof, 20, SLICE);
            let Found::Credential(c) = found else {
                return Err(TestCaseError::fail(format!("{found:?}")));
            };
            prop_assert!(slices.iter().all(|&n| n <= SLICE));
            prop_assert!(siggy_admission_pow::verify(&proof, &c, 20));
        }
    }

    proptest! {
        /// The slices change nothing of the answer.
        #[test]
        fn the_answer_is_the_same_in_any_slices(
            proof in proptest::collection::vec(any::<u8>(), 1..200),
            bits in 1u8..=12,
            slice in 1u64..5_000,
        ) {
            let (sliced, _) = search(&proof, bits, slice);
            prop_assert_eq!(sliced, Found::Credential(siggy_admission_pow::solve(&proof, bits)));
        }
    }

    #[test]
    fn a_search_past_its_bound_gives_up() {
        // At 32 bits nothing is found in 32 · 2^32 tries in a test's time: a search started
        // there at its last tries gives up at its bound.
        let mut w = Work::new(b"a proof", 32);
        w.next = w.limit - 3;
        let mut budget = 10;
        assert_eq!(w.step(&mut budget), Found::GivenUp);
        assert_eq!(budget, 7);
        assert_eq!(w.tried(), TIMES << 32);
        assert_eq!(w.step(&mut 5), Found::GivenUp);
    }

    #[test]
    fn leading_zeros_count_across_bytes() {
        assert_eq!(leading_zero_bits(&[0, 0, 0x10, 0xff]), 19);
        assert_eq!(leading_zero_bits(&[0x80]), 0);
        assert_eq!(leading_zero_bits(&[0; 4]), 32);
    }
}
