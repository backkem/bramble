//! A stand-in for a box's sign-in device (decision 0091): it answers the edge's lease asks on port
//! [`bramble_sign_in_lease::PORT`] as the device does, from a script of answers, and gives tokens
//! the way the provider's tool does: a new one only when none is held or 120 s or less of the
//! held one are left. Its tokens are made up: [`SIGN_IN_TOKEN`] and a number.

use bramble_sign_in_lease::Answer;

/// The settings' prefix of the stand-in: `<prefix>life` (seconds, needed) and `<prefix>script`.
pub const SIGN_IN_KEY_PREFIX: &str = "app.bramble-meeting-probe.sign-in-";
/// What every token the stand-in gives starts with; its number follows.
pub const SIGN_IN_TOKEN: &str = "made-up-sign-in-";
/// How much of a token's life is left when the provider's tool refreshes it, in ms.
const REFRESH_WITHIN_MS: u64 = 120_000;

/// One of the stand-in's answers, in its script's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scripted {
    /// The held token, or a new one when none is held or it ends within 120 s.
    Token,
    /// `404 no-sign-in`.
    NoSignIn,
    /// `410 sign-in-ended`.
    Ended,
    /// `503 busy`.
    Busy,
    /// `502 failed`.
    Failed,
    /// No answer: the connection closed.
    Silent,
}

/// The stand-in's state: its script, where it is in it, and the token it holds.
#[derive(Debug)]
pub struct SignInStandIn {
    life_ms: u64,
    script: Vec<Scripted>,
    next: usize,
    token: u32,
    end_ms: u64,
}

impl SignInStandIn {
    /// From its settings: `life` (seconds) and `script`, a comma-separated list of `token`,
    /// `none`, `ended`, `busy`, `failed` and `silent`, after which every answer is `token`.
    pub fn from_settings(life: &str, script: Option<&str>) -> Result<SignInStandIn, String> {
        let life_s: u64 = life
            .trim()
            .parse()
            .map_err(|_| format!("sign-in-life: {life:?} is no count of seconds"))?;
        let script = match script.map(str::trim).filter(|s| !s.is_empty()) {
            None => Vec::new(),
            Some(s) => s
                .split(',')
                .map(|w| match w.trim() {
                    "token" => Ok(Scripted::Token),
                    "none" => Ok(Scripted::NoSignIn),
                    "ended" => Ok(Scripted::Ended),
                    "busy" => Ok(Scripted::Busy),
                    "failed" => Ok(Scripted::Failed),
                    "silent" => Ok(Scripted::Silent),
                    other => Err(format!("sign-in-script: {other:?} is no answer")),
                })
                .collect::<Result<_, _>>()?,
        };
        Ok(SignInStandIn {
            life_ms: life_s.saturating_mul(1_000),
            script,
            next: 0,
            token: 0,
            end_ms: 0,
        })
    }

    /// The answer to the next ask at `now_ms`, `None` for silence, and the line's fields: the
    /// answer's status and the number of the token held, never a token.
    pub fn answer(&mut self, now_ms: u64) -> (Option<Answer>, Vec<(&'static str, String)>) {
        let scripted = self
            .script
            .get(self.next)
            .copied()
            .unwrap_or(Scripted::Token);
        self.next = self.next.saturating_add(1);
        let answer = match scripted {
            Scripted::Token => {
                if self.token == 0 || self.end_ms.saturating_sub(now_ms) <= REFRESH_WITHIN_MS {
                    self.token = self.token.saturating_add(1);
                    self.end_ms = now_ms.saturating_add(self.life_ms);
                }
                let token = format!("{SIGN_IN_TOKEN}{}", self.token);
                Answer::token(token.as_bytes(), self.end_ms)
            }
            Scripted::NoSignIn => Some(Answer::NoSignIn),
            Scripted::Ended => Some(Answer::Ended),
            Scripted::Busy => Some(Answer::Busy),
            Scripted::Failed => Some(Answer::Failed),
            Scripted::Silent => None,
        };
        let status = answer
            .as_ref()
            .map_or("none".to_owned(), |a| a.encode().0.to_string());
        (
            answer,
            vec![("status", status), ("token", self.token.to_string())],
        )
    }
}

/// The number of a made-up sign-in token in `authorization`'s value: `Bearer made-up-sign-in-<n>`.
pub fn sign_in_number(authorization: &str) -> Option<u32> {
    let n = authorization
        .strip_prefix("Bearer ")?
        .strip_prefix(SIGN_IN_TOKEN)?;
    n.parse().ok().filter(|n| *n != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_the_tool_gives_tokens() {
        let mut s = SignInStandIn::from_settings("140", Some("none,busy,silent")).unwrap();
        assert_eq!(s.answer(0).0, Some(Answer::NoSignIn));
        assert_eq!(s.answer(1).0, Some(Answer::Busy));
        assert_eq!(s.answer(2).0, None);
        let (a, line) = s.answer(1_000);
        assert_eq!(a, Answer::token(b"made-up-sign-in-1", 141_000));
        assert_eq!(line[1], ("token", "1".to_owned()));
        // More than 120 s left: the same token; then a new one.
        assert_eq!(
            s.answer(20_000).0,
            Answer::token(b"made-up-sign-in-1", 141_000)
        );
        assert_eq!(
            s.answer(21_000).0,
            Answer::token(b"made-up-sign-in-2", 161_000)
        );
        assert_eq!(sign_in_number("Bearer made-up-sign-in-2"), Some(2));
        assert_eq!(sign_in_number("Bearer made-up-sign-in-0"), None);
        assert_eq!(sign_in_number("made-up-sign-in-2"), None);
        assert!(SignInStandIn::from_settings("x", None).is_err());
        assert!(SignInStandIn::from_settings("1", Some("maybe")).is_err());
    }
}
