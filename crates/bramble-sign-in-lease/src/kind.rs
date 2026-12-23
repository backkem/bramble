//! The lease of kind `sign-in`: the device's token, held in memory, asked for again shortly
//! before its end, and asked for no sooner than a floor after any answer and a back-off after a
//! refusal; behind the seam of decision 0078 ([`LeaseKind`]).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::net::Ipv4Addr;

use bramble_out_rules::{
    Answered, Ask, AskTo, EdgeRefusal, LeaseKind, LeaseRefusal, LeaseText, Leased, Step,
};

use crate::answer::{Answer, LEASE_PATH, PORT};
use crate::settings::{DEVICE, Settings, SettingsError};

/// How long before a token's end it is no longer put on a request: one in flight must arrive
/// while it is still good.
pub const USE_MARGIN_MS: u64 = 10_000;
/// How long before a token's end the device is asked again (decision 0091, section 4). The
/// provider's tool refreshes a token with 120 s or less left: the ask at 150 s gets the same token
/// back, and the next, a floor later, the refreshed one.
pub const RENEW_BEFORE_MS: u64 = 150_000;
/// How long an ask may be outstanding before it is taken as unanswered; the edge's wait for its
/// answer. A refresh is a run of the tool and one request through the tunnel: seconds.
pub const ASK_TIMEOUT_MS: u64 = 30_000;
/// After any answer, the device is asked no sooner than this: a token near its end that the
/// device could not refresh comes back the same, and would be asked for at every request.
pub const FLOOR_MS: u64 = 30_000;
/// The first wait after a refusal; each refusal in a row doubles it, up to [`MAX_BACKOFF_MS`].
pub const FIRST_BACKOFF_MS: u64 = 30_000;
/// The longest wait between two asks after refusals.
pub const MAX_BACKOFF_MS: u64 = 900_000;
/// A token the provider refuses this soon after the device gave it counts as a refusal, so that a
/// device that hands out a token the provider no longer takes is not asked in a loop.
pub const FRESH_MS: u64 = 60_000;
/// The field the token goes in.
const FIELD: &str = "authorization";

/// Why the lease has no token to give: the words of [`Step::Refused`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refused {
    /// The device holds no sign-in for the profile (`404`).
    NoSignIn,
    /// The sign-in has ended (`410`).
    Ended,
    /// The device is busy: a sign-in waits for its code, or another run is under way (`503`).
    Busy,
    /// The device's tool failed (`502`).
    Failed,
    /// No answer: no connection, a timeout, or an ask outstanding too long.
    Unanswered,
    /// An answer not in the device's forms.
    NotAnAnswer,
    /// A token whose end had passed, or was too near to put it on.
    TokenEnded,
    /// The provider refused a token the device had just given.
    TokenRefused,
}

impl Refused {
    /// The edge's word for it.
    fn word(self) -> EdgeRefusal {
        match self {
            Refused::NoSignIn => EdgeRefusal::NoLease,
            Refused::Ended | Refused::TokenRefused | Refused::TokenEnded => {
                EdgeRefusal::LeaseRefused
            }
            Refused::Busy | Refused::Failed | Refused::Unanswered | Refused::NotAnAnswer => {
                EdgeRefusal::LeaseUnanswered
            }
        }
    }

    /// Whether only the owner can end it: no `retry-after` is told.
    fn owners(self) -> bool {
        matches!(
            self,
            Refused::NoSignIn | Refused::Ended | Refused::TokenRefused
        )
    }

    /// Its words, for the device and the owner, of the sign-in `profile`.
    pub fn words(self, profile: &str) -> String {
        let again = format!("sign in with brambled ctl <dir> sign-in {profile}");
        match self {
            Refused::NoSignIn => format!("this box holds no sign-in {profile}: {again}"),
            Refused::Ended => format!("the sign-in {profile} has ended: {again} again"),
            Refused::Busy => {
                format!(
                    "the sign-in device is busy: a sign-in waits for its code, or a run of {profile} is under way"
                )
            }
            Refused::Failed => format!("the sign-in device could not give the token of {profile}"),
            Refused::Unanswered => "the sign-in device did not answer".into(),
            Refused::NotAnAnswer => "the sign-in device's answer held no token".into(),
            Refused::TokenEnded => {
                format!("the sign-in {profile} gave a token at its end; asked again shortly")
            }
            Refused::TokenRefused => {
                format!("the provider refused the token of the sign-in {profile}: {again} again")
            }
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.words("<profile>"))
    }
}

struct Held {
    bearer: Vec<u8>,
    got_ms: u64,
    until_ms: u64,
}

impl Drop for Held {
    fn drop(&mut self) {
        // Best effort: the token's bytes overwritten where this copy of them lay.
        self.bearer.fill(0);
        core::hint::black_box(&self.bearer);
    }
}

/// A box's lease of kind `sign-in`: which sign-in, the device that holds it, and the token it
/// gave, in memory and nowhere else.
pub struct SignIn {
    settings: Settings,
    device: Ipv4Addr,
    held: Option<Held>,
    asking: Option<u64>,
    next_ask_ms: u64,
    refused: Option<Refused>,
    refusals: u32,
}

impl fmt::Debug for SignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never the token.
        f.debug_struct("SignIn")
            .field("settings", &self.settings)
            .field("device", &self.device)
            .field("held", &self.held.is_some())
            .field("asking", &self.asking)
            .field("next_ask_ms", &self.next_ask_ms)
            .field("refused", &self.refused)
            .finish()
    }
}

impl SignIn {
    /// A lease with no token yet, of the sign-in `settings` names in the device at `device`.
    pub fn new(settings: Settings, device: Ipv4Addr) -> SignIn {
        SignIn {
            settings,
            device,
            held: None,
            asking: None,
            next_ask_ms: 0,
            refused: None,
            refusals: 0,
        }
    }

    /// The lease of a text of kind `sign-in` ([`Settings::from_text`]), its device at
    /// [`DEVICE`], the box's layout.
    pub fn from_text(text: &LeaseText) -> Result<SignIn, SettingsError> {
        Ok(SignIn::new(Settings::from_text(text)?, DEVICE))
    }

    /// Its settings.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The ask of the device: `POST http://<device>:8080/lease/<profile>`, no field, no body.
    pub fn ask(&self) -> Ask {
        Ask {
            to: AskTo::Device(self.device),
            method: "POST".into(),
            url: format!(
                "http://{}:{PORT}{LEASE_PATH}{}",
                self.device, self.settings.profile
            ),
            fields: Vec::new(),
            body: Vec::new(),
            wait_ms: ASK_TIMEOUT_MS,
        }
    }

    fn use_held(h: &Held) -> Leased {
        Leased {
            header: FIELD.into(),
            value: h.bearer.clone(),
            until_ms: h.until_ms.saturating_sub(USE_MARGIN_MS),
        }
    }

    /// No ask before the floor's end.
    fn floor(&mut self, now_ms: u64, why: Option<Refused>) {
        self.refused = why;
        self.next_ask_ms = now_ms.saturating_add(FLOOR_MS);
    }

    /// No ask before a back-off that doubles with each refusal in a row, and the floor.
    fn back_off(&mut self, now_ms: u64, why: Refused) {
        self.refusals = self.refusals.saturating_add(1);
        let doubled =
            FIRST_BACKOFF_MS.saturating_mul(1u64 << self.refusals.saturating_sub(1).min(10));
        let wait = doubled.clamp(FLOOR_MS, MAX_BACKOFF_MS);
        self.refused = Some(why);
        self.next_ask_ms = now_ms.saturating_add(wait);
    }

    fn unanswered(&mut self, now_ms: u64) {
        self.asking = None;
        self.back_off(now_ms, Refused::Unanswered);
    }

    fn refusal(&self, why: Refused) -> Step {
        Step::Refused(LeaseRefusal {
            why: why.word(),
            words: why.words(&self.settings.profile),
            until_ms: (!why.owners()).then_some(self.next_ask_ms),
        })
    }
}

impl LeaseKind for SignIn {
    fn for_host(&self) -> (&str, u16) {
        (&self.settings.host, self.settings.port)
    }

    fn step(&mut self, now_ms: u64, _random: [u8; 16]) -> Step {
        if let Some(since) = self.asking
            && now_ms >= since.saturating_add(ASK_TIMEOUT_MS)
        {
            self.unanswered(now_ms);
        }
        let usable = self
            .held
            .as_ref()
            .filter(|h| now_ms.saturating_add(USE_MARGIN_MS) < h.until_ms);
        if let Some(since) = self.asking {
            return match usable {
                Some(h) => Step::Use {
                    leased: SignIn::use_held(h),
                    renew: None,
                },
                None => Step::Pending {
                    until_ms: since.saturating_add(ASK_TIMEOUT_MS),
                },
            };
        }
        if now_ms < self.next_ask_ms {
            return match (usable, self.refused) {
                (Some(h), _) => Step::Use {
                    leased: SignIn::use_held(h),
                    renew: None,
                },
                (None, Some(why)) => self.refusal(why),
                (None, None) => self.refusal(Refused::TokenEnded),
            };
        }
        match usable {
            Some(h) if now_ms < h.until_ms.saturating_sub(RENEW_BEFORE_MS) => Step::Use {
                leased: SignIn::use_held(h),
                renew: None,
            },
            Some(h) => {
                let leased = SignIn::use_held(h);
                self.asking = Some(now_ms);
                Step::Use {
                    leased,
                    renew: Some(self.ask()),
                }
            }
            None => {
                self.asking = Some(now_ms);
                Step::Ask(self.ask())
            }
        }
    }

    fn answered(&mut self, now_ms: u64, answer: Option<&Answered<'_>>) {
        let Some(a) = answer else {
            self.unanswered(now_ms);
            return;
        };
        self.asking = None;
        let read = Answer::read(a.status, a.body);
        match &read {
            Ok(Answer::Token { bearer, end_ms }) => {
                let end_ms = *end_ms;
                if end_ms <= now_ms.saturating_add(USE_MARGIN_MS) {
                    self.back_off(now_ms, Refused::TokenEnded);
                    return;
                }
                let got_ms = match &self.held {
                    // The same token again: it was not just given.
                    Some(h) if h.bearer == *bearer => h.got_ms,
                    _ => now_ms,
                };
                self.held = Some(Held {
                    bearer: bearer.clone(),
                    got_ms,
                    until_ms: end_ms,
                });
                self.refusals = 0;
                self.floor(now_ms, None);
            }
            Ok(Answer::NoSignIn) => {
                self.held = None;
                self.refusals = 0;
                self.floor(now_ms, Some(Refused::NoSignIn));
            }
            Ok(Answer::Ended) => {
                self.held = None;
                self.refusals = 0;
                self.floor(now_ms, Some(Refused::Ended));
            }
            Ok(Answer::Busy) => self.back_off(now_ms, Refused::Busy),
            Ok(Answer::Failed) => self.back_off(now_ms, Refused::Failed),
            Err(_) => self.back_off(now_ms, Refused::NotAnAnswer),
        }
    }

    fn refused_at_use(&mut self, now_ms: u64, value: &[u8]) {
        // A token given while the refused request was out is not the one refused: kept.
        if !self.held.as_ref().is_some_and(|h| h.bearer == value) {
            return;
        }
        if let Some(h) = self.held.take()
            && now_ms < h.got_ms.saturating_add(FRESH_MS)
        {
            self.back_off(now_ms, Refused::TokenRefused);
        }
    }
}
