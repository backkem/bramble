//! Time as the caller passes it in, and the intervals that drive heartbeats and health.

use crate::Error;

/// A point in time: a count of milliseconds the caller passes in.
///
/// Monotonic and with no relation to wall time: the caller may start it anywhere, and the
/// machine only ever compares and subtracts values. A value earlier than one already seen is
/// treated as the latest seen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time(u64);

impl Time {
    /// The time `millis` milliseconds after the caller's origin.
    pub const fn from_millis(millis: u64) -> Self {
        Self(millis)
    }

    /// Milliseconds since the caller's origin.
    pub const fn as_millis(self) -> u64 {
        self.0
    }

    pub(crate) const fn plus(self, millis: u64) -> Self {
        Self(self.0.saturating_add(millis))
    }
}

/// A beat's age as a heartbeat carries it: milliseconds, `u32`. The top value means "too old to
/// tell": anything older is sent as it, and a receiver ignores it.
pub(crate) const TOO_OLD: u32 = u32::MAX;

/// How far before the caller's origin a [`Moment`] reaches: past any age a heartbeat carries.
const REACH: u64 = 1 << 32;

/// A moment on this node's clock that may lie before the caller's origin, as when a node that
/// booted a second ago is handed a beat that rose ten seconds ago. Milliseconds after
/// `origin − 2^32 ms`.
///
/// Arithmetic saturates, so moments are exact for every [`Time`] below `u64::MAX − 2^32` ms
/// (some 584 million years).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Moment(u64);

impl Moment {
    /// `age` ms before `now`.
    pub(crate) fn before(now: Time, age: u32) -> Self {
        Self(now.0.saturating_add(REACH).saturating_sub(u64::from(age)))
    }

    /// How many ms before `now` this moment is, as a heartbeat carries it: [`TOO_OLD`] at most.
    pub(crate) fn age_at(self, now: Time) -> u32 {
        u32::try_from(self.elapsed(now)).unwrap_or(TOO_OLD)
    }

    /// How many ms before `now` this moment is; zero if it is not before.
    pub(crate) fn elapsed(self, now: Time) -> u64 {
        now.0.saturating_add(REACH).saturating_sub(self.0)
    }

    /// The time `millis` ms after this moment (the origin, if that is before it).
    pub(crate) fn plus(self, millis: u64) -> Time {
        Time(self.0.saturating_add(millis).saturating_sub(REACH))
    }
}

/// How often a node bumps its heartbeat, and how long silence lasts before health changes.
///
/// All three are milliseconds. They must satisfy `0 < heartbeat < suspect < down`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// The heartbeat interval: a node bumps its counter and sends its vector this often.
    pub heartbeat: u64,
    /// A member whose counter has not risen for this long is `suspect`.
    pub suspect: u64,
    /// A member whose counter has not risen for this long is `down`.
    pub down: u64,
}

impl Default for Config {
    /// One second, five seconds, fifteen seconds.
    fn default() -> Self {
        Self {
            heartbeat: 1_000,
            suspect: 5_000,
            down: 15_000,
        }
    }
}

impl Config {
    pub(crate) fn check(&self) -> Result<(), Error> {
        if 0 < self.heartbeat && self.heartbeat < self.suspect && self.suspect < self.down {
            Ok(())
        } else {
            Err(Error::Config)
        }
    }
}

/// A reading of the caller's wall clock, milliseconds since the Unix epoch, handed in with each
/// call ([`Node::handle`](crate::Node::handle)). The machine keeps the reading of each beat's first
/// sending and hands it back in [`Event::InStep`](crate::Event::InStep); it never compares one or
/// computes with it. Its own clock is [`Time`], which may stop while the machine sleeps and so
/// says nothing of the wall clock (`spec/freshness.md`, "In step").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp(u64);

impl Stamp {
    /// The reading `millis` milliseconds after the Unix epoch.
    pub const fn from_unix_millis(millis: u64) -> Self {
        Self(millis)
    }

    /// Milliseconds after the Unix epoch.
    pub const fn as_unix_millis(self) -> u64 {
        self.0
    }
}
