//! The place's random bytes, drawn from the 32 its host gave it at its start: SHA-256 of the seed
//! and a counter. So a place that is given the same seed and the same events gives the same
//! actions; a host that runs for real gives it 32 bytes from the system's randomness.

use sha2::{Digest as _, Sha256};

/// Random bytes from a seed, one block of 32 at a time.
pub(crate) struct Rng {
    seed: [u8; 32],
    counter: u64,
}

impl Rng {
    /// The generator of `seed`.
    pub(crate) fn new(seed: [u8; 32]) -> Rng {
        Rng { seed, counter: 0 }
    }

    /// The next 32 bytes.
    fn block(&mut self) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(self.seed);
        h.update(self.counter.to_be_bytes());
        self.counter = self.counter.wrapping_add(1);
        h.finalize().into()
    }

    /// The next 16 bytes.
    pub(crate) fn bytes16(&mut self) -> [u8; 16] {
        let b = self.block();
        let mut out = [0; 16];
        out.copy_from_slice(&b[..16]);
        out
    }

    /// The next 32 bytes, as the seed of another generator.
    pub(crate) fn fork(&mut self) -> Rng {
        Rng::new(self.block())
    }

    /// The next number.
    pub(crate) fn u64(&mut self) -> u64 {
        let b = self.block();
        let mut out = [0; 8];
        out.copy_from_slice(&b[..8]);
        u64::from_be_bytes(out)
    }
}
