//! The meeting device's port 1: every link of the place behind one port of the place's network,
//! as a learning bridge with split horizon (decision 0067, section 12.2).
//!
//! A frame that comes in on a link goes to the port and nowhere else: never to another link, so
//! a frame cannot loop between places through this one, whatever the links are. A frame that
//! comes in on the port goes to the link its destination MAC was last seen on, or, for a group
//! address or one not seen within [`AGE_MS`], to every link. Sans-IO: the caller gives the time
//! and carries the frames.

use std::collections::{BTreeMap, BTreeSet};

use crate::Millis;

/// A link: the meeting it was met in.
pub type Link = u64;

/// How long a MAC learned on a link is kept without being seen again.
pub const AGE_MS: Millis = 300_000;

/// The most MACs kept; past it the one seen longest ago is forgotten.
pub const MAX_LEARNED: usize = 1_024;

/// The shortest frame: two MACs and an EtherType.
const HEADER: usize = 14;

/// Port 1's bridge.
#[derive(Debug, Default)]
pub struct Bridge {
    links: BTreeSet<Link>,
    learned: BTreeMap<[u8; 6], (Link, Millis)>,
}

fn mac(frame: &[u8], at: usize) -> Option<[u8; 6]> {
    frame.get(at..at + 6)?.try_into().ok()
}

fn group(mac: &[u8; 6]) -> bool {
    mac[0] & 1 == 1
}

impl Bridge {
    /// A bridge with no links.
    pub fn new() -> Bridge {
        Bridge::default()
    }

    /// The links it carries frames for, in order.
    pub fn links(&self) -> impl Iterator<Item = Link> + '_ {
        self.links.iter().copied()
    }

    /// `link` is open: frames may cross it.
    pub fn open(&mut self, link: Link) {
        self.links.insert(link);
    }

    /// `link` is closed: it is forgotten, and so is every MAC learned on it.
    pub fn close(&mut self, link: Link) {
        self.links.remove(&link);
        self.learned.retain(|_, (l, _)| *l != link);
    }

    /// A frame came in on `link` at `now`: whether it goes to the port. Its source MAC is
    /// learned on `link`. A frame too short to be one, or from a link that is not open, goes
    /// nowhere.
    pub fn from_link(&mut self, now: Millis, link: Link, frame: &[u8]) -> bool {
        if frame.len() < HEADER || !self.links.contains(&link) {
            return false;
        }
        if let Some(src) = mac(frame, 6)
            && !group(&src)
        {
            if !self.learned.contains_key(&src) && self.learned.len() >= MAX_LEARNED {
                self.forget_oldest();
            }
            self.learned.insert(src, (link, now));
        }
        true
    }

    /// A frame came in on the port at `now`: the links it goes to, in order.
    pub fn from_port(&mut self, now: Millis, frame: &[u8]) -> Vec<Link> {
        let Some(dst) = mac(frame, 0).filter(|_| frame.len() >= HEADER) else {
            return Vec::new();
        };
        if !group(&dst)
            && let Some((link, seen)) = self.learned.get(&dst)
            && now.saturating_sub(*seen) < AGE_MS
        {
            return vec![*link];
        }
        self.links.iter().copied().collect()
    }

    fn forget_oldest(&mut self) {
        if let Some(oldest) = self
            .learned
            .iter()
            .min_by_key(|(m, (_, seen))| (*seen, **m))
            .map(|(m, _)| *m)
        {
            self.learned.remove(&oldest);
        }
    }
}
