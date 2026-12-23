//! The one error type of the crate.

use core::fmt;

/// Why the machine could not boot, or why a stored blob was refused.
///
/// Messages from peers never produce an error: a message that does not decode, or that the
/// node may not act on, is dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The configuration does not satisfy `0 < heartbeat < suspect < down`.
    Config,
    /// The stored state does not decode. A caller that cannot recover it may boot with none,
    /// which makes a new node with a new key.
    Stored,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config => f.write_str("intervals must satisfy 0 < heartbeat < suspect < down"),
            Self::Stored => f.write_str("stored state does not decode"),
        }
    }
}

impl core::error::Error for Error {}
