//! What a finger does on a terminal: a tap, a scroll that glides on, or choosing after it was held.
//!
//! A pointer comes without its time, so time is what the frames say; there are frames for as long as [`Hand::is_busy`].

/// How long a finger stays before it chooses, in nanoseconds: a little before a system would show what can be done with
/// what is chosen.
const HELD: u64 = 350_000_000;
/// How far it may move and still be one that stays, at an ordinary sharpness.
const STAYS: f64 = 8.0;
/// A glide loses all but a third of its speed in so many milliseconds.
const GLIDES: f64 = 325.0;
/// Less than this in pixels a millisecond is no glide.
const SLOW: f64 = 0.05;

/// What came of it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Does {
    /// Nothing yet.
    #[default]
    Nothing,
    /// It touched here and went.
    Tap(f64, f64),
    /// By so many pixels down, and with it what lies under it.
    Drag(f64),
    /// It was held here: choosing begins.
    Holds(f64, f64),
    /// It chooses to here.
    Chooses(f64, f64),
    /// It chose, and went.
    Chose,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Is {
    #[default]
    Away,
    /// Since the first frame that saw it.
    Waits(Option<u64>),
    Drags,
    Chooses,
    Glides,
}

/// The one finger that is followed; what others do beside it is nothing.
#[derive(Debug, Default)]
pub struct Hand {
    is: Is,
    id: u32,
    at: (f64, f64),
    scale: f64,
    /// Down it is positive, in pixels a millisecond; and how far it went since the last frame.
    speed: f64,
    moved: f64,
    then: Option<u64>,
}

impl Hand {
    /// Whether frames are needed.
    #[must_use]
    pub fn is_busy(&self) -> bool {
        matches!(self.is, Is::Waits(_) | Is::Drags | Is::Glides)
    }

    /// Where the finger is, or was last.
    #[must_use]
    pub const fn at(&self) -> (f64, f64) {
        self.at
    }

    /// A finger came down.
    pub fn down(&mut self, id: u32, at: (f64, f64), scale: f64) {
        if matches!(self.is, Is::Away | Is::Glides) {
            // One that stops a glide is no tap.
            let stops = self.is == Is::Glides && self.speed.abs() > 4.0 * SLOW * scale;
            *self = Self {
                is: if stops { Is::Drags } else { Is::Waits(None) },
                id,
                at,
                scale,
                ..Self::default()
            };
        }
    }

    /// It moved.
    pub fn moves(&mut self, id: u32, to: (f64, f64)) -> Does {
        if id != self.id {
            return Does::Nothing;
        }
        match self.is {
            Is::Waits(_) => {
                if (to.0 - self.at.0).hypot(to.1 - self.at.1) > STAYS * self.scale {
                    // From here on: what lies under it does not jump.
                    (self.is, self.at) = (Is::Drags, to);
                }
                Does::Nothing
            }
            Is::Drags => {
                let by = to.1 - self.at.1;
                self.at = to;
                self.moved += by;
                Does::Drag(by)
            }
            Is::Chooses => Does::Chooses(to.0, to.1),
            Is::Away | Is::Glides => Does::Nothing,
        }
    }

    /// It went; `is_taken` if by the host, and then what it began is no tap.
    pub fn up(&mut self, id: u32, is_taken: bool) -> Does {
        if id != self.id {
            return Does::Nothing;
        }
        let was = std::mem::take(&mut self.is);
        match was {
            Is::Waits(_) if !is_taken => Does::Tap(self.at.0, self.at.1),
            // How fast the last of it was, the next frame says.
            Is::Drags
                if !is_taken && (self.moved != 0.0 || self.speed.abs() > SLOW * self.scale) =>
            {
                self.is = Is::Glides;
                Does::Nothing
            }
            Is::Chooses => Does::Chose,
            Is::Glides => {
                self.is = was;
                Does::Nothing
            }
            _ => Does::Nothing,
        }
    }

    /// Everything it does is over.
    pub fn stop(&mut self) {
        self.is = Is::Away;
    }

    /// Time passed.
    pub fn frame(&mut self, now: u64) -> Does {
        let past = self.then.replace(now).map_or(0, |then| now - then);
        let past = past as f64 / 1e6;
        match self.is {
            Is::Waits(None) => {
                self.is = Is::Waits(Some(now));
                Does::Nothing
            }
            Is::Waits(Some(since)) if now - since >= HELD => {
                self.is = Is::Chooses;
                Does::Holds(self.at.0, self.at.1)
            }
            Is::Drags => {
                self.hurry(past);
                Does::Nothing
            }
            Is::Glides => {
                if self.moved != 0.0 {
                    self.hurry(past);
                }
                // After a long pause it goes on where it was.
                let past = past.min(50.0);
                let before = self.speed;
                self.speed *= (-past / GLIDES).exp();
                if self.speed.abs() < SLOW * self.scale {
                    self.is = Is::Away;
                }
                Does::Drag((before - self.speed) * GLIDES)
            }
            _ => Does::Nothing,
        }
    }

    /// Takes what it went since the last frame, `past` milliseconds ago, into its speed.
    fn hurry(&mut self, past: f64) {
        if past > 0.0 {
            let speed = std::mem::take(&mut self.moved) / past;
            // Smoothed, over some thirty milliseconds.
            let weight = 1.0 - (-past / 30.0).exp();
            self.speed += (speed - self.speed) * weight;
        }
    }
}
