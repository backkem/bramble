//! Deliberately wrong cores, for the seeded simulator's mutation checks (rung W2b): each
//! [`Mutation`] switches one rule of the core off, on the calling thread. Built only with the
//! feature `mutation`, which only tests turn on (`bramble-sim`'s dev-dependency); no release
//! build has it.

extern crate std;

use core::cell::Cell;

/// A rule of the core switched off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mutation {
    /// Resolution's step 1 applies no taking back (`spec/records.md`, section 7).
    TakingBackIgnored,
    /// A record whose dependencies are gone stays effective: unseen does not fall.
    UnseenStays,
    /// A dependency taken by a taking back that saw the record is gone for it all the same: seen
    /// does not stay.
    SeenFalls,
    /// Admissibility looks past the takings back: a record is judged against its past resolved
    /// as if none were applied, so a node taken back may still issue (section 6).
    TakenBackIssues,
    /// A membership grant is admitted with no rule of its issuer checked: neither that its key is
    /// its issuer's (rule 3) nor that its issuer may admit (rule 4).
    IssuerUnchecked,
    /// A key a taking back ended is not ended: what binds it again is judged as if it never was
    /// (section 7, "Ended keys"): add wins over a removal it did not see.
    KeysNotEnded,
    /// Step 1 orders the takings back by record id alone, rank ignored.
    RankIgnored,
    /// Of two takings back of one rank that did not see each other, the lower record id is
    /// applied and the other stops at its footing: the rule before the owner's answer of
    /// 2026-12-14 (both fall).
    LowerIdWins,
    /// M3's rule "owner key only": only the owner takes back a membership grant.
    OwnerOnly,
    /// M3's rule D5 (PLAN): any member takes back any membership grant, and of two members'
    /// takings back the earlier admitted's is first.
    AnyMember,
    /// M3's rule "add wins": a taking back ends what it names and nothing it did not see, and no
    /// key is ended (`UnseenStays` and `KeysNotEnded` together).
    AddWins,
    /// A principal may not end its own key (section 6, rule 4): a box's taking back of its own
    /// membership is refused, as any taking back of what was issued from above it (rung W2e).
    OwnKeyKept,
    /// The rule before the owner's answer of 2026-12-15 (section 6, rule 4): an invite's issuer is
    /// not above the membership grant another member made under it, so its taking back of the box
    /// it invited is refused unless it is above that member on its chain.
    InviterNotAbove,
    /// A record's signature is not checked (section 2).
    SignatureUnchecked,
    /// A record whose parents the set lacks is admitted on the parents it has (section 5).
    ParentsUnchecked,
}

std::thread_local! {
    static ON: Cell<Option<Mutation>> = const { Cell::new(None) };
}

/// Switches `mutation` on for this thread; `None`, the core as it is.
pub fn set(mutation: Option<Mutation>) {
    ON.with(|on| on.set(mutation));
}

/// Runs `f` with [`Mutation::TakingBackIgnored`] on, and then what was on before.
pub(crate) fn ignoring_takings_back<T>(f: impl FnOnce() -> T) -> T {
    let before = ON.with(|on| on.replace(Some(Mutation::TakingBackIgnored)));
    let out = f();
    ON.with(|on| on.set(before));
    out
}

/// Whether `mutation` is on for this thread.
pub(crate) fn on(mutation: Mutation) -> bool {
    ON.with(|on| on.get() == Some(mutation))
}

/// Whether any mutation is on for this thread: then resolution is the oracle's, the rule as the
/// mutation breaks it.
pub(crate) fn any() -> bool {
    ON.with(|on| on.get().is_some())
}
