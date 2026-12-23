//! The meeting's line (decision 0089): what the owner's tool prints, beside a box's admission, for
//! a box it cannot reach (a phone's app), so that the box meets its key's other places at a relay.
//!
//! ```text
//!  meet BRAMBLE-SIGNALLER-ROOT:<60 characters of base32> relay=https://<the relay>
//! ```
//!
//! One form per root and relay: the word `meet`, one space, the [root's text](crate::encode_root),
//! one space, `relay=` and the relay's URL, which starts `https://` and holds printable ASCII
//! and no space (or `http://` to a loopback host, decision 0090). [`decode_meet_line`] refuses every other string, saying why and never repeating
//! it. The root is the line's secret: whoever holds it meets the places of its key at the relay
//! (it admits no one: the access core decides at the link); the relay's URL is none.

use alloc::format;
use alloc::string::String;
use core::fmt;

use crate::root::{RootTextError, decode_root, encode_root};

/// The word a meeting's line starts with.
pub const MEET_WORD: &str = "meet";

/// What the relay's part starts with.
const RELAY: &str = "relay=";

/// What a relay's URL starts with: the box reaches its relay over TLS alone.
const HTTPS: &str = "https://";

/// The longest relay URL a line holds, in characters.
pub const MAX_RELAY: usize = 2048;

/// The meeting's line of `root` and `relay`. Fails if `relay` is no URL a line may hold.
pub fn encode_meet_line(root: &[u8; 32], relay: &str) -> Result<String, MeetLineError> {
    check_relay(relay)?;
    Ok(format!("{MEET_WORD} {} {RELAY}{relay}", encode_root(root)))
}

/// The root and the relay's URL a meeting's line names. Fails, saying why, unless `line` is
/// exactly what [`encode_meet_line`] writes. Whitespace around it is the caller's to take off.
pub fn decode_meet_line(line: &str) -> Result<([u8; 32], &str), MeetLineError> {
    let rest = line
        .strip_prefix(MEET_WORD)
        .and_then(|r| r.strip_prefix(' '))
        .ok_or(MeetLineError::NotAMeetLine)?;
    let (root, relay) = rest.split_once(' ').ok_or(MeetLineError::NoRelay)?;
    let root = decode_root(root).map_err(MeetLineError::Root)?;
    let relay = relay.strip_prefix(RELAY).ok_or(MeetLineError::NoRelay)?;
    check_relay(relay)?;
    Ok((root, relay))
}

fn check_relay(relay: &str) -> Result<(), MeetLineError> {
    // `http://` only to this machine (siggy's spec, section 4.1; decision 0090): a page whose relay
    // is on the loopback address hands its phone that relay.
    let scheme_ok = match (relay.strip_prefix(HTTPS), relay.strip_prefix("http://")) {
        (Some(rest), _) => !rest.is_empty(),
        (None, Some(rest)) => crate::join::loopback(rest),
        (None, None) => false,
    };
    let ok = relay.len() <= MAX_RELAY && scheme_ok && relay.bytes().all(|b| b.is_ascii_graphic());
    if ok {
        Ok(())
    } else {
        Err(MeetLineError::BadRelay)
    }
}

/// Why a string is not a meeting's line. The reasons never repeat it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MeetLineError {
    /// It does not start with `meet` and a space.
    NotAMeetLine,
    /// The root's text is not one.
    Root(RootTextError),
    /// No `relay=` part after the root, or something else there.
    NoRelay,
    /// The relay's URL does not start `https://`, holds a space or a character outside printable
    /// ASCII, or is longer than [`MAX_RELAY`].
    BadRelay,
}

impl fmt::Display for MeetLineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAMeetLine => f.write_str("it does not start with `meet `"),
            Self::Root(e) => write!(f, "its signaller root is not one: {e}"),
            Self::NoRelay => f.write_str("it names no relay (`relay=https://...` after the root)"),
            Self::BadRelay => {
                f.write_str("its relay is not an https URL of printable characters without a space")
            }
        }
    }
}

impl core::error::Error for MeetLineError {}
