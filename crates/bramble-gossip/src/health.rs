//! What a node holds about another member's heartbeat: the rules of the crate docs' "Health", in
//! one place.

use bramble_keys::NodeId;

use crate::time::Moment;
use crate::{Config, Time};

/// What a node believes about a member's reachability. It never changes membership.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Health {
    /// Its heartbeat counter rose within the suspect interval.
    Up,
    /// Its counter has not risen for the suspect interval.
    Suspect,
    /// Its counter has not risen for the down interval, or has not been seen since this node
    /// booted or learned of it.
    Down,
}

/// What a node holds about another member's heartbeat.
#[derive(Clone, Copy)]
pub(crate) struct Seen {
    /// The member.
    pub(crate) node: NodeId,
    /// The highest beat (incarnation, counter) handed to this node, and the earliest moment
    /// it rose that any heartbeat claimed. `None` until one arrives.
    pub(crate) beat: Option<((u64, u64), Moment)>,
    /// The highest incarnation the member said it left, and its signature on that word
    /// (decision 0063): `down` while its beat is of that incarnation or older.
    pub(crate) left: Option<(u64, [u8; 64])>,
    /// The highest incarnation the member signed, and its signature (decision 0065): no beat
    /// of a later one is taken.
    pub(crate) signed: Option<(u64, [u8; 64])>,
    /// When, on this node's own clock, its beat last rose here: a later beat taken. `down`
    /// is judged from it alone (decision 0065): what others say of a beat's age can make the
    /// member `suspect`, never `down`.
    pub(crate) rise: Option<Moment>,
    pub(crate) health: Health,
}

impl Seen {
    pub(crate) const fn new(node: NodeId) -> Self {
        Self {
            node,
            beat: None,
            left: None,
            signed: None,
            rise: None,
            health: Health::Down,
        }
    }

    /// Whether a beat of `incarnation` may be taken: the member signed it, or a later one.
    pub(crate) fn signed_for(&self, incarnation: u64) -> bool {
        self.signed.is_some_and(|(s, _)| incarnation <= s)
    }

    /// Whether anything was heard of the member: a beat, or its word that it left.
    pub(crate) fn heard(&self) -> bool {
        self.beat.is_some() || self.left.is_some()
    }

    /// Whether a word that the member leaves `incarnation` is news: later than any it said
    /// before, and not older than the beat held (a member that booted again since).
    pub(crate) fn leaves(&self, incarnation: u64) -> bool {
        self.left.is_none_or(|(l, _)| incarnation > l)
            && self.beat.is_none_or(|((held, _), _)| incarnation >= held)
    }

    pub(crate) fn rose(&self) -> Option<Moment> {
        self.beat.map(|(_, rose)| rose)
    }

    /// Takes in `beat`, which rose at `rose`, at `now`: the greater beat wins, and for the same
    /// beat the earlier moment. A maximum under one order, so the outcome does not depend on the
    /// order heartbeats arrive in. A greater beat is a **rise**, kept at `now` on this node's own
    /// clock. Returns whether anything changed.
    pub(crate) fn take(&mut self, beat: (u64, u64), rose: Moment, now: Time) -> bool {
        let (newer, risen) = match self.beat {
            None => (true, true),
            Some((held, at)) => (beat > held || (beat == held && rose < at), beat > held),
        };
        if newer {
            self.beat = Some((beat, rose));
        }
        if risen {
            self.rise = Some(Moment::before(now, 0));
        }
        newer
    }

    pub(crate) fn judge(&self, now: Time, config: &Config) -> Health {
        if let Some((left, _)) = self.left
            && self
                .beat
                .is_none_or(|((incarnation, _), _)| incarnation <= left)
        {
            return Health::Down;
        }
        match (self.rose(), self.rise) {
            (Some(rose), Some(rise)) => {
                if rose.elapsed(now) < config.suspect {
                    Health::Up
                } else if rise.elapsed(now) < config.down {
                    // Old by what others say, but not by this node's own observation.
                    Health::Suspect
                } else {
                    Health::Down
                }
            }
            _ => Health::Down,
        }
    }
}
