//! The lease of kind `federation`: a token made for the occasion from the box's key, held in
//! memory, renewed before it ends, and asked for again no sooner than a back-off allows after a
//! refusal; behind the seam of decision 0078 ([`LeaseKind`]).

use alloc::string::{String, ToString};
use alloc::vec;
use core::fmt;

use bramble_out_rules::{
    Answered, Ask, AskTo, EdgeRefusal, LeaseKind, LeaseRefusal, LeaseText, Leased, Step,
};

use crate::key::{Claims, Key};
use crate::token::{AUDIENCE, JWT_LIFETIME_S, Settings, SettingsError, TokenRefusal, read_answer};

/// How long before a token's end it is no longer put on a request: one in flight must arrive
/// while it is still good.
const USE_MARGIN_MS: u64 = 10_000;
/// How long before a token's end it is renewed: two minutes (the provider's SDKs renew at the
/// same mark), or half its life if that is shorter.
const RENEW_BEFORE_MS: u64 = 120_000;
/// How long an exchange may be outstanding before it is taken as unanswered; the edge's wait for
/// its answer.
const ASK_TIMEOUT_MS: u64 = 30_000;
/// The first wait after a refusal; each refusal in a row doubles it, up to [`MAX_BACKOFF_MS`].
const FIRST_BACKOFF_MS: u64 = 30_000;
/// The longest wait between two exchanges after refusals: a box misconfigured for a day asks
/// about a hundred times.
const MAX_BACKOFF_MS: u64 = 900_000;
/// The longest `retry-after` of the token endpoint's that is honoured, in seconds: a box told to
/// wait longer asks again after an hour.
pub const MAX_RETRY_AFTER_S: u64 = 3_600;
/// A token refused by the API this soon after it was given counts as a refusal, so that a
/// provider that gives tokens it then refuses is not asked in a loop.
const FRESH_MS: u64 = 60_000;
/// The field the token goes in.
const FIELD: &str = "authorization";

/// Why the lease has no token to give: the words of [`Step::Refused`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refused {
    /// The token endpoint refused: its status, `error.type`, and how far this box's clock was
    /// from the endpoint's `date` when that is more than the provider's 30 s of leeway (seconds,
    /// positive when this box is ahead).
    Provider {
        /// The answer's status.
        status: u16,
        /// Its `error.type`.
        kind: Option<String>,
        /// This box's clock less the provider's, when off by more than 30 s.
        skew_s: Option<i64>,
    },
    /// A `200` that held no token.
    NotAToken,
    /// No answer: no connection, a timeout, or an exchange outstanding too long.
    Unanswered,
    /// The API refused a token the endpoint had just given.
    TokenRefused,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::Provider {
                skew_s: Some(s), ..
            } if *s > 0 => write!(
                f,
                "the provider refused this box's assertion: this box's clock is {s} s ahead of the provider's; set it right"
            ),
            Refused::Provider {
                skew_s: Some(s), ..
            } => write!(
                f,
                "the provider refused this box's assertion: this box's clock is {} s behind the provider's; set it right",
                s.unsigned_abs()
            ),
            Refused::Provider { status: 401, .. } => f.write_str(
                "the provider refused this box's assertion: its key, the issuer, the rule or the clock; the Console's authentication history says which",
            ),
            Refused::Provider { status: 400, .. } => {
                f.write_str("the provider refused the token request: the lease's settings")
            }
            Refused::Provider { status: 429, .. } => {
                f.write_str("the provider's token endpoint is limiting this box")
            }
            Refused::Provider { status, .. } => {
                write!(f, "the provider's token endpoint answered {status}")
            }
            Refused::NotAToken => f.write_str("the provider's answer held no token"),
            Refused::Unanswered => f.write_str("the provider's token endpoint did not answer"),
            Refused::TokenRefused => {
                f.write_str("the provider refused a token it had just given")
            }
        }
    }
}

struct Held {
    bearer: String,
    got_ms: u64,
    until_ms: u64,
    renew_ms: u64,
}

impl Drop for Held {
    fn drop(&mut self) {
        // Best effort: the token's bytes overwritten where this copy of them lay.
        let mut bytes = core::mem::take(&mut self.bearer).into_bytes();
        bytes.fill(0);
        core::hint::black_box(&bytes);
    }
}

/// A box's lease of kind `federation`: its key, its settings, and the token it holds, in memory
/// and nowhere else.
pub struct Federation {
    key: Key,
    settings: Settings,
    host: String,
    port: u16,
    held: Option<Held>,
    asking: Option<u64>,
    waiting: Option<(u64, Refused)>,
    refusals: u32,
}

impl fmt::Debug for Federation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never the key or the token.
        f.debug_struct("Federation")
            .field("kid", &self.key.kid())
            .field("settings", &self.settings)
            .field("held", &self.held.is_some())
            .field("asking", &self.asking)
            .finish()
    }
}

/// The host, in lower case, and the port of an `https://` URL; `None` for one with user
/// information, a literal in brackets, no host or a port that is not one.
fn host_port(url: &str) -> Option<(String, u16)> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains(['@', '[', ']']) {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().ok().filter(|p| *p != 0)?),
        None => (authority, 443),
    };
    (!host.is_empty()).then(|| (host.to_ascii_lowercase(), port))
}

impl Federation {
    /// A lease with no token yet; refused if a setting is not what it should be, or the
    /// organization or the rule is not set.
    pub fn new(key: Key, settings: Settings) -> Result<Federation, SettingsError> {
        settings.complete()?;
        let (host, port) =
            host_port(&settings.token_url).ok_or(SettingsError::Field("token-url"))?;
        Ok(Federation {
            key,
            settings,
            host,
            port,
            held: None,
            asking: None,
            waiting: None,
            refusals: 0,
        })
    }

    /// The lease of a text of kind `federation` ([`Settings::from_text`]).
    pub fn from_text(text: &LeaseText) -> Result<Federation, SettingsError> {
        let (settings, key) = Settings::from_text(text)?;
        Federation::new(key, settings)
    }

    /// Its settings.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    fn ask(&self, now_ms: u64, jti: [u8; 16]) -> Ask {
        let iat = now_ms / 1000;
        let claims = Claims {
            iss: &self.settings.issuer,
            sub: &self.settings.subject,
            aud: AUDIENCE,
            iat,
            exp: iat.saturating_add(JWT_LIFETIME_S),
            jti,
        };
        // The settings were checked when the lease was made, so the claims can be written.
        let assertion = self.key.assertion(&claims).unwrap_or_default();
        Ask {
            to: AskTo::World,
            method: "POST".into(),
            url: self.settings.token_url.clone(),
            fields: vec![("content-type".into(), b"application/json".to_vec())],
            body: self.settings.token_request(&assertion).into_bytes(),
            wait_ms: ASK_TIMEOUT_MS,
        }
    }

    fn use_held(h: &Held) -> Leased {
        Leased {
            header: FIELD.into(),
            value: h.bearer.as_bytes().to_vec(),
            until_ms: h.until_ms.saturating_sub(USE_MARGIN_MS),
        }
    }

    fn unanswered(&mut self, now_ms: u64) {
        self.asking = None;
        self.refuse(now_ms, Refused::Unanswered, None);
    }

    fn refuse(&mut self, now_ms: u64, why: Refused, retry_after_s: Option<u64>) {
        self.refusals = self.refusals.saturating_add(1);
        let doubled =
            FIRST_BACKOFF_MS.saturating_mul(1u64 << self.refusals.saturating_sub(1).min(10));
        let wait = doubled
            .min(MAX_BACKOFF_MS)
            .max(retry_after_s.unwrap_or(0).saturating_mul(1000));
        self.waiting = Some((now_ms.saturating_add(wait), why));
    }

    /// The token endpoint answered at `now_ms`: its status, its `date` (seconds since 1970) and
    /// `retry-after` (seconds) when it had them, and its body.
    fn take_answer(
        &mut self,
        now_ms: u64,
        status: u16,
        date_s: Option<u64>,
        retry_after_s: Option<u64>,
        body: &[u8],
    ) {
        self.asking = None;
        match read_answer(status, body) {
            Ok(token) => {
                let life = token.expires_in.saturating_mul(1000);
                let until_ms = now_ms.saturating_add(life);
                let mut bearer = String::from("Bearer ");
                bearer.push_str(&token.value);
                self.held = Some(Held {
                    bearer,
                    got_ms: now_ms,
                    until_ms,
                    renew_ms: until_ms.saturating_sub(RENEW_BEFORE_MS.min(life / 2)),
                });
                self.refusals = 0;
                self.waiting = None;
            }
            Err(r) => {
                let refused = match r {
                    TokenRefusal::Refused { status, kind } => Refused::Provider {
                        status,
                        kind,
                        skew_s: date_s.and_then(|d| skew(now_ms / 1000, d)),
                    },
                    _ => Refused::NotAToken,
                };
                self.refuse(now_ms, refused, retry_after_s);
            }
        }
    }
}

impl LeaseKind for Federation {
    fn for_host(&self) -> (&str, u16) {
        (&self.host, self.port)
    }

    fn step(&mut self, now_ms: u64, random: [u8; 16]) -> Step {
        if let Some(since) = self.asking
            && now_ms >= since.saturating_add(ASK_TIMEOUT_MS)
        {
            self.unanswered(now_ms);
        }
        let usable = self
            .held
            .as_ref()
            .filter(|h| now_ms.saturating_add(USE_MARGIN_MS) < h.until_ms);
        let blocked = match (&self.waiting, self.asking) {
            (Some((until, why)), _) if now_ms < *until => Some((*until, Some(why.clone()))),
            (_, Some(since)) => Some((since.saturating_add(ASK_TIMEOUT_MS), None)),
            _ => None,
        };
        match (usable, blocked) {
            (Some(h), Some(_)) => Step::Use {
                leased: Federation::use_held(h),
                renew: None,
            },
            (None, Some((until_ms, None))) => Step::Pending { until_ms },
            (None, Some((until_ms, Some(why)))) => Step::Refused(LeaseRefusal {
                why: match why {
                    Refused::Unanswered => EdgeRefusal::LeaseUnanswered,
                    _ => EdgeRefusal::LeaseRefused,
                },
                words: why.to_string(),
                until_ms: Some(until_ms),
            }),
            (Some(h), None) if now_ms < h.renew_ms => Step::Use {
                leased: Federation::use_held(h),
                renew: None,
            },
            (Some(h), None) => {
                let leased = Federation::use_held(h);
                self.asking = Some(now_ms);
                Step::Use {
                    leased,
                    renew: Some(self.ask(now_ms, random)),
                }
            }
            (None, None) => {
                self.asking = Some(now_ms);
                Step::Ask(self.ask(now_ms, random))
            }
        }
    }

    fn answered(&mut self, now_ms: u64, answer: Option<&Answered<'_>>) {
        let Some(a) = answer else {
            self.unanswered(now_ms);
            return;
        };
        let date_s = a.field("date").and_then(crate::date::http_date);
        let retry_after_s = a
            .field("retry-after")
            .filter(|v| (1..=9).contains(&v.len()) && v.iter().all(u8::is_ascii_digit))
            .and_then(|v| core::str::from_utf8(v).ok())
            .and_then(|v| v.parse::<u64>().ok())
            .map(|s| s.min(MAX_RETRY_AFTER_S));
        self.take_answer(now_ms, a.status, date_s, retry_after_s, a.body);
    }

    fn refused_at_use(&mut self, now_ms: u64, value: &[u8]) {
        // A token renewed while the refused request was out is not the one refused: kept.
        if !self
            .held
            .as_ref()
            .is_some_and(|h| h.bearer.as_bytes() == value)
        {
            return;
        }
        if let Some(h) = self.held.take()
            && now_ms < h.got_ms.saturating_add(FRESH_MS)
        {
            self.refuse(now_ms, Refused::TokenRefused, None);
        }
    }
}

/// This clock less the provider's, in seconds, when it is off by more than the provider's 30 s.
fn skew(now_s: u64, date_s: u64) -> Option<i64> {
    let d = i64::try_from(now_s)
        .ok()?
        .checked_sub(i64::try_from(date_s).ok()?)?;
    (d.unsigned_abs() > 30).then_some(d)
}
