//! What a box remembers of the signatures it took, so that one is not taken twice.

use alloc::collections::{BTreeMap, BTreeSet};

use sha2::{Digest as _, Sha256};

use crate::{Refusal, SKEW};
use bramble_sigv4::Request;

/// The signatures a box took within the window, so that none is taken again: a request seen on
/// the LAN and sent again to the same box is refused ([`Refusal::Replayed`]).
///
/// A signature is remembered until its date is more than [`SKEW`] behind the box's clock, from
/// when the box would refuse it anyway. Memory is bounded: past `cap` signatures within the
/// window a new one is refused ([`Refusal::Busy`]) rather than taken unremembered.
///
/// Nothing survives a restart. So a box refuses every signature dated at or before the second
/// it started ([`Refusal::BeforeStart`]): one it may have taken before the restart cannot be
/// taken again after it. The cost is the first second of a box's life, and a device whose clock
/// is behind the box's: its signatures are refused until its clock passes the box's start.
///
/// Ordered collections only, and the caller's clock: the same requests at the same times give
/// the same answers.
#[derive(Clone, Debug)]
pub struct Seen {
    /// The box's start, in whole seconds since the Unix epoch.
    started: u64,
    cap: usize,
    /// Each signature's hash, and when it may be forgotten (ms).
    until: BTreeMap<[u8; 32], u64>,
    /// The same, in the order they may be forgotten.
    order: BTreeSet<(u64, [u8; 32])>,
}

impl Seen {
    /// What a box remembers from its start at `started` (its wall clock, ms since the Unix
    /// epoch), at most `cap` signatures at once.
    pub fn new(started: u64, cap: usize) -> Seen {
        Seen {
            started: started / 1_000,
            cap,
            until: BTreeMap::new(),
            order: BTreeSet::new(),
        }
    }

    /// How many signatures are remembered now.
    pub fn len(&self) -> usize {
        self.until.len()
    }

    /// Whether none is.
    pub fn is_empty(&self) -> bool {
        self.until.is_empty()
    }

    /// Takes the signature of `request`, which [`crate::signer`] found to hold at `now`:
    /// refused if it was taken before, if it is dated at or before the box's start, or if the
    /// box remembers `cap` signatures already. A request without a signature is taken as it is.
    pub fn take(&mut self, request: &Request<'_>, now: u64) -> Result<(), Refusal> {
        self.forget(now);
        let Some(authorization) = request.one("authorization")? else {
            return Ok(());
        };
        let date = request.one("x-amz-date")?.ok_or(Refusal::NoDate)?;
        let at = bramble_sigv4::date::parse(date).ok_or(Refusal::NoDate)?;
        if at <= self.started {
            return Err(Refusal::BeforeStart);
        }
        let hash: [u8; 32] = Sha256::digest(authorization).into();
        if self.until.contains_key(&hash) {
            return Err(Refusal::Replayed);
        }
        if self.until.len() >= self.cap {
            return Err(Refusal::Busy);
        }
        let until = at.saturating_mul(1_000).saturating_add(SKEW);
        self.until.insert(hash, until);
        self.order.insert((until, hash));
        Ok(())
    }

    /// Forgets the signatures a box would refuse at `now` anyway.
    fn forget(&mut self, now: u64) {
        while let Some(&(until, hash)) = self.order.first() {
            if until >= now {
                break;
            }
            self.order.pop_first();
            self.until.remove(&hash);
        }
    }
}
