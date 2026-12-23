//! Deliberately wrong machines, for the seeded simulator's mutation checks: each [`Mutation`]
//! switches one rule of the machine off, on the calling thread. Built only with the feature
//! `mutation`, which only tests turn on (`bramble-sim`'s); no release build has it.

extern crate std;

use core::cell::Cell;

/// A rule of the machine switched off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mutation {
    /// An in-step's stamp is the wall clock now less the beat's age by the machine's own clock,
    /// not the wall clock's reading when the beat was sent: right while the machine's clock runs
    /// with the wall's, an hour wrong after an hour's sleep that stopped it.
    StampByAge,
}

std::thread_local! {
    static ON: Cell<Option<Mutation>> = const { Cell::new(None) };
}

/// Switches `mutation` on for this thread; `None`, the machine as it is.
pub fn set(mutation: Option<Mutation>) {
    ON.with(|on| on.set(mutation));
}

/// Whether `mutation` is on for this thread.
pub(crate) fn on(mutation: Mutation) -> bool {
    ON.with(|on| on.get() == Some(mutation))
}
