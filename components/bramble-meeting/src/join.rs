//! A join room (decision 0090): one meeting in a room drawn for one phone, kept by the place that
//! holds the key (the **keeper**: a tab, later the owner's tool) and called by a box with no key
//! (the **phone**). Siggy's short authentication string is compared by the person; the keeper
//! says nothing before the owner's yes; the phone hands the answer to its host, which takes it
//! only if the access core finds it of the owner the code names (this device links no core).
//!
//! The room's state, as the host is told it ([`crate::Action::JoinSaid`]), one line each, the
//! first word for a program and the rest for a person:
//!
//! | Line | Side | What |
//! |---|---|---|
//! | `code <text>` | keeper | the code to show, its first line |
//! | `keeping` | keeper | in the room, waiting |
//! | `calling` | phone | calling the room |
//! | `answered` | both | the other side answered; linking |
//! | `asks <code> node=<hex>` | keeper | the question: "Add this phone?", with the code; the node is the host's, to make the admission of, never shown |
//! | `check <code>` | phone | the code to compare with the other screen |
//! | `added <name>` | keeper | the answer sent, and the phone's name, untrusted text |
//! | `declined` | keeper | the no sent |
//! | `admitted <admission> <meeting line>` | phone | the owner's answer, handed on: its host takes it only as the access core says |
//! | `ended <words>` | both | the room ended, and why |

use bramble_door::{JoinLine, OWNER_CHANNEL, decode_join, encode_join};
use bramble_owner::{JOIN_LABEL, JoinCode, decode_meet_line, encode_join_code, encode_meet_line};

use crate::rng::Rng;
use crate::session::{Meeting, News, Reach};
use crate::{Action, Millis};

/// How long a keeper keeps a room.
pub const KEEP_MS: Millis = 5 * 60_000;
/// How long a phone calls before it says nobody keeps the room.
pub const NOBODY_MS: Millis = 45_000;
/// How long either side goes on with a relay it never reached, before it says so.
const UNREACHED_MS: Millis = 20_000;
/// How long a phone waits, once the keeper answered, for their link.
const LINK_MS: Millis = 60_000;
/// How long a keeper waits, after its answer, for the phone to close the link.
const CLOSE_MS: Millis = 10_000;
/// How many times a phone rings per attempt.
const RINGS: u8 = 2;

/// What the host asks of a place's join room.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Join {
    /// Keep the room of `secret`, for the owner of `owner`: the place holds the key. The room's
    /// first line is its code (`code <text>`), at the place's relay.
    Keep {
        /// The room's one-time secret, which the host drew from the system's randomness.
        secret: [u8; 32],
        /// The owner key, which the code is bound to (its tag).
        owner: [u8; 32],
    },
    /// Call the room of a code: the phone.
    Call {
        /// What the code names.
        code: JoinCode,
        /// This box's node id, said to the keeper once the code has appeared.
        node: [u8; 32],
        /// The name it gives itself.
        name: String,
    },
}

impl std::fmt::Debug for Join {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The room's secret is never in a line.
        f.write_str(match self {
            Join::Keep { .. } => "Join::Keep",
            Join::Call { .. } => "Join::Call",
        })
    }
}

enum Side {
    Keeper {
        /// The phone's line, held until the keeper's own code appeared.
        line: Option<([u8; 32], String)>,
        /// The question was asked.
        asked: bool,
        /// The answer was sent.
        answered_at: Option<Millis>,
    },
    Phone {
        node: [u8; 32],
        name: String,
        /// The join line was sent.
        said: bool,
    },
}

/// A keeper's words when a phone answered and no link came: what a person can do about it. The
/// device cannot tell a Wi-Fi apart from a VPN or from a second phone that won the race, so the
/// words say what to try (decision 0090, "Nobody there", and its Open on one Wi-Fi).
pub(crate) const KEEPER_UNREACHABLE: &str = "your phone answered, but this computer cannot reach \
     it. Put both on the same Wi-Fi and turn off any VPN, then make a new code";
/// The phone's words for the same: the two screens agree. A page closed outright cannot say
/// goodbye, and looks the same from here.
pub(crate) const PHONE_UNREACHABLE: &str = "the computer answered, but this phone cannot reach \
     it. If its page is still open, put both on the same Wi-Fi and turn off any VPN, then make a \
     new code";
/// The keeper's words when the relay was not reached.
pub(crate) const KEEPER_NO_RELAY: &str = "the relay could not be reached: look at this device's \
     connection to the Internet, then make a new code";
/// The phone's: the code may still be good.
pub(crate) const PHONE_NO_RELAY: &str = "the relay could not be reached: look at this device's \
     connection to the Internet, then try the code again";
/// Both sides' when the relay answered and let nothing of theirs in, the clock not being why.
pub(crate) const RELAY_REFUSED: &str = "the relay was reached and refused this device: wait a \
     few minutes, then make a new code";

/// The keeper's words for a phone that left, by its goodbye or by its link's end.
const PHONE_LEFT: &str = "the device left before the answer: the room ended";
/// The phone's for a keeper that left.
pub(crate) const KEEPER_LEFT: &str =
    "the owner's side closed before it answered; ask for a new code";

/// A place's one join room.
pub(crate) struct Room {
    pub(crate) meeting: Meeting,
    side: Side,
    /// When the room ends of itself: five minutes for a keeper; for a phone, the end of its call
    /// until the keeper answers.
    until: Millis,
    /// When a relay never reached is said.
    unreached_at: Option<Millis>,
    answered: bool,
    open: bool,
    sas: Option<String>,
    pub(crate) ended: bool,
    pub(crate) out: Vec<Action>,
}

impl Room {
    /// The room `join` asks for, through the relay at `relay`; its ids from `base`.
    pub(crate) fn new(
        base: u64,
        join: Join,
        relay: &str,
        now: Millis,
        rng: Rng,
    ) -> Result<Room, String> {
        let mut first = None;
        let (secret, initiator, side, until, said) = match join {
            Join::Keep { secret, owner } => (
                {
                    let code = encode_join_code(&secret, &owner, relay)
                        .map_err(|e| format!("the code: {e}"))?;
                    first = Some(code);
                    secret
                },
                false,
                Side::Keeper {
                    line: None,
                    asked: false,
                    answered_at: None,
                },
                now.saturating_add(KEEP_MS),
                "keeping",
            ),
            Join::Call { code, node, name } => (
                code.secret,
                true,
                Side::Phone {
                    node,
                    name,
                    said: false,
                },
                now.saturating_add(NOBODY_MS),
                "calling",
            ),
        };
        let root = siggy_passkey::Root::from_bytes(secret);
        let meeting = Meeting::new(base, &root, JOIN_LABEL, (initiator, RINGS), relay, now, rng)?;
        let mut room = Room {
            meeting,
            side,
            until,
            unreached_at: Some(now.saturating_add(UNREACHED_MS)),
            answered: false,
            open: false,
            sas: None,
            ended: false,
            out: Vec::new(),
        };
        if let Some(code) = first {
            room.say(format!("code {code}"));
        }
        room.say(said.to_owned());
        Ok(room)
    }

    /// When the room next wants a tick.
    pub(crate) fn deadline(&self) -> Option<Millis> {
        if self.ended {
            return None;
        }
        [Some(self.until), self.unreached_at, self.meeting.deadline()]
            .into_iter()
            .flatten()
            .min()
    }

    fn say(&mut self, line: String) {
        self.out.push(Action::JoinSaid(line));
    }

    /// Ends the room, saying why; the meeting and its link stop.
    pub(crate) fn end(&mut self, words: &str) {
        if self.ended {
            return;
        }
        self.ended = true;
        self.meeting.stop();
        self.say(format!("ended {words}"));
    }

    /// Ends the room because this side leaves it: a phone, or a keeper, that answered and is not
    /// linked yet is told at once ([`Meeting::leave`]; a link's end tells it otherwise).
    pub(crate) fn leave(&mut self, now: Millis, words: &str) {
        if !self.ended {
            self.meeting.leave(now);
            self.ended = true;
            self.say(format!("ended {words}"));
        }
    }

    /// Why nobody was met: the relay out of reach, or refusing, or `nobody` once it let this
    /// side in.
    fn nobody(&self, nobody: &'static str) -> &'static str {
        match (self.meeting.reach().0, &self.side) {
            (Reach::Out, Side::Keeper { .. }) => KEEPER_NO_RELAY,
            (Reach::Out, Side::Phone { .. }) => PHONE_NO_RELAY,
            (Reach::Answered, _) => RELAY_REFUSED,
            (Reach::In, _) => nobody,
        }
    }

    pub(crate) fn tick(&mut self, now: Millis, budget: &mut u64) {
        if self.ended {
            return;
        }
        self.meeting.tick(now, budget);
        if self.unreached_at.is_some_and(|t| now >= t) {
            self.unreached_at = None;
            if self.meeting.reach().1 == Reach::Out {
                self.end(self.nobody(""));
                return;
            }
        }
        if now >= self.until {
            let words = match &self.side {
                Side::Keeper {
                    answered_at: Some(_),
                    ..
                } => "the answer was sent",
                Side::Keeper { .. } if self.answered && !self.open => KEEPER_UNREACHABLE,
                Side::Keeper { .. } => "five minutes passed: the room ended; make a new code",
                Side::Phone { .. } if !self.answered => self
                    .nobody("nobody keeps this room: the code was used, ended, or its page closed"),
                Side::Phone { .. } if !self.open => PHONE_UNREACHABLE,
                Side::Phone { .. } => "no answer came in five minutes: ask for a new code",
            };
            self.end(words);
        }
    }

    /// The owner's answer: an admission's text for yes, `None` for no.
    pub(crate) fn answer(
        &mut self,
        now: Millis,
        admission: Option<String>,
        root: Option<&[u8; 32]>,
        relay: &str,
    ) {
        let Side::Keeper {
            line,
            asked,
            answered_at,
        } = &mut self.side
        else {
            return;
        };
        if !*asked || answered_at.is_some() || self.ended {
            return;
        }
        let name = line.as_ref().map(|(_, n)| n.clone()).unwrap_or_default();
        let (said, sent) = match (admission, root) {
            (Some(enter), Some(root)) => {
                // The admission as the keeper's host made it (the page, by the owner key): the
                // phone's host reads it by the access core's decoder.
                match encode_meet_line(root, relay) {
                    Ok(meet) => (
                        format!("added {name}"),
                        JoinLine::Admitted {
                            enter: enter.trim().to_owned(),
                            meet,
                        },
                    ),
                    Err(e) => {
                        self.end(&format!("the meeting line: {e}: nothing was sent"));
                        return;
                    }
                }
            }
            (Some(_), None) => {
                self.end("this place holds no signaller root: nothing was sent");
                return;
            }
            (None, _) => ("declined".to_owned(), JoinLine::Declined),
        };
        *answered_at = Some(now);
        self.until = now.saturating_add(CLOSE_MS);
        if !self.send(&sent) {
            self.end(
                "the answer could not be sent (no link, or not a line of text): nothing was sent",
            );
            return;
        }
        self.say(said);
    }

    /// Sends `line` on the link's owner channel: whether it could be written and there was a link.
    fn send(&mut self, line: &JoinLine) -> bool {
        if let (Some(peer), Ok(text)) = (self.meeting.peer(), encode_join(line)) {
            self.out.push(Action::Send {
                peer,
                channel: OWNER_CHANNEL.id,
                text: true,
                data: text.into_bytes(),
            });
            return true;
        }
        false
    }

    /// What the meeting told: the room's rules.
    pub(crate) fn news(&mut self, now: Millis, n: News) {
        if self.ended {
            return;
        }
        match n {
            News::Answered => {
                self.answered = true;
                if let Side::Phone { .. } = self.side {
                    // The keeper is there: its link is made within a minute, or another phone
                    // took the room.
                    self.until = now.saturating_add(LINK_MS);
                }
                self.say("answered".to_owned());
            }
            News::Restarted => {
                // A start-over before any link is what a path that fails looks like, and also what
                // a second phone looks like: the keeper cannot tell them apart, so it says what to
                // try. Once linked, the doorbell listens no more, so a start-over is another caller.
                if let Side::Keeper { .. } = self.side {
                    if self.open {
                        self.end(
                            "a second device called: the room ended, nothing was sent; make a new code",
                        );
                    } else {
                        self.end(KEEPER_UNREACHABLE);
                    }
                }
            }
            News::Opened => {
                self.open = true;
                if let Side::Phone { .. } = self.side {
                    // Linked: the owner has the keeper's five minutes to answer.
                    self.until = now.saturating_add(KEEP_MS);
                }
                self.phone_speaks();
            }
            News::Sas(Ok(code)) => {
                self.sas = Some(code);
                self.phone_speaks();
                self.keeper_asks();
            }
            News::Sas(Err(why)) => {
                let words = if why == crate::session::SAS_NOT_STARTED {
                    "the short code never started: nothing was sent; make a new code".to_owned()
                } else {
                    format!("the short code failed ({why}): nothing was sent; make a new code")
                };
                self.end(&words);
            }
            News::Line(text) => self.line(&text),
            News::Closed => {
                let words = match &self.side {
                    Side::Keeper {
                        answered_at: Some(_),
                        ..
                    } => "the answer was sent",
                    Side::Keeper { .. } if self.answered && !self.open => KEEPER_UNREACHABLE,
                    Side::Keeper { .. } if !self.answered => {
                        self.nobody("the meeting ended before a device called; make a new code")
                    }
                    Side::Keeper { .. } => PHONE_LEFT,
                    Side::Phone { .. } if self.open => KEEPER_LEFT,
                    Side::Phone { .. } if self.answered => PHONE_UNREACHABLE,
                    Side::Phone { .. } => {
                        self.nobody("the meeting gave no link; ask for a new code")
                    }
                };
                self.ended = true;
                self.say(format!("ended {words}"));
            }
            News::Left => match self.side {
                Side::Keeper { .. } => self.end(PHONE_LEFT),
                Side::Phone { .. } => self.end(KEEPER_LEFT),
            },
            // Nothing can come of the room until the clock is set: said at once, on either side.
            News::Clock {
                words,
                refused: true,
            } if !self.answered => self.end(&words),
            News::Clock { words, .. } => self.out.push(Action::Say(format!("join room: {words}"))),
            News::Say(s) => self.out.push(Action::Say(format!("join room: {s}"))),
        }
    }

    /// The phone says its node and name once its link is open and its code has appeared.
    fn phone_speaks(&mut self) {
        let Side::Phone {
            node, name, said, ..
        } = &mut self.side
        else {
            return;
        };
        let Some(code) = self.sas.clone() else {
            return;
        };
        if !self.open || *said {
            return;
        }
        *said = true;
        let line = JoinLine::Join {
            node: *node,
            name: name.clone(),
        };
        self.say(format!("check {code}"));
        let _ = self.send(&line);
    }

    /// The keeper asks once it has both its own code and the phone's line.
    fn keeper_asks(&mut self) {
        let Side::Keeper { line, asked, .. } = &mut self.side else {
            return;
        };
        let Some(code) = self.sas.clone() else {
            return;
        };
        let Some((node, _)) = line.as_ref() else {
            return;
        };
        if *asked {
            return;
        }
        *asked = true;
        let node: String = node.iter().map(|b| format!("{b:02x}")).collect();
        self.say(format!("asks {code} node={node}"));
    }

    fn line(&mut self, text: &str) {
        let line = decode_join(text);
        match (&mut self.side, line) {
            (Side::Keeper { line: held, .. }, Ok(JoinLine::Join { node, name }))
                if held.is_none() =>
            {
                *held = Some((node, name));
                self.keeper_asks();
            }
            (Side::Keeper { .. }, Err(bramble_door::JoinLineError::Name)) => {
                self.end("the device's name is not plain text: the room ended");
            }
            (Side::Keeper { .. }, _) => {
                self.end("the device said something out of turn: the room ended, nothing was sent");
            }
            (Side::Phone { .. }, Ok(JoinLine::Admitted { enter, meet })) => {
                self.admitted(&enter, &meet);
            }
            (Side::Phone { .. }, Ok(JoinLine::Declined)) => self.end("the owner said no"),
            (Side::Phone { .. }, _) => {
                self.end("the other side said something no keeper says: refused, nothing kept");
            }
        }
    }

    /// The owner's answer, as it came: its meeting line read by its decoder (a shape, no
    /// decision) and written again, and the admission's text handed on as one word. Whether it
    /// is taken is the host's to ask the access core (decision 0090, section 4): the admission's
    /// decoder, whether its owner fits the code's tag, and the relay the code names.
    fn admitted(&mut self, enter: &str, meet: &str) {
        if enter.is_empty() || enter.contains(' ') {
            self.end("the answer's admission is not one word of text: refused, nothing kept");
            return;
        }
        let (root, relay) = match decode_meet_line(meet) {
            Ok(v) => v,
            Err(e) => {
                self.end(&format!(
                    "the answer's meeting line: {e}: refused, nothing kept"
                ));
                return;
            }
        };
        let Ok(meet) = encode_meet_line(&root, relay) else {
            self.end("the answer's meeting line: refused, nothing kept");
            return;
        };
        self.say(format!("admitted {enter} {meet}"));
        self.ended = true;
        self.meeting.stop();
    }
}
