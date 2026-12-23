//! The sign-in device's answer to a lease's ask: its status and body, one form each.

use alloc::format;
use alloc::string::ToString;
use alloc::vec::Vec;
use core::fmt;

/// The port the sign-in device takes its callers on.
pub const PORT: u16 = 8080;
/// The path of a lease's ask, before the profile's name: `POST /lease/<profile>`.
pub const LEASE_PATH: &str = "/lease/";
/// The longest token a device's answer holds, in bytes.
pub const MAX_TOKEN: usize = 4_096;

/// The words of the device's refusals: each the whole body of its answer, with a line break.
pub mod words {
    /// No sign-in is held for the profile (`404`).
    pub const NO_SIGN_IN: &str = "no-sign-in";
    /// The sign-in has ended: its token's end has passed and it could not be refreshed (`410`).
    pub const SIGN_IN_ENDED: &str = "sign-in-ended";
    /// A sign-in waits for its code, or another run is under way (`503`).
    pub const BUSY: &str = "busy";
    /// The tool failed in a way the device cannot name, or printed no token or no end (`502`).
    pub const FAILED: &str = "failed";
}

/// What the device answered: a token and its end, or why not. Its bytes are overwritten when it
/// is dropped (best effort); it never prints the token.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Answer {
    /// `200`: `Bearer <token>`, a line break, the token's end in the wall clock's milliseconds,
    /// a line break.
    Token {
        /// The field's whole value, `Bearer <token>`.
        bearer: Vec<u8>,
        /// When the token ends, the wall clock's milliseconds.
        end_ms: u64,
    },
    /// `404 no-sign-in`.
    NoSignIn,
    /// `410 sign-in-ended`.
    Ended,
    /// `503 busy`.
    Busy,
    /// `502 failed`.
    Failed,
}

impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Answer::Token { end_ms, .. } => write!(f, "Token {{ end_ms: {end_ms} }}"),
            Answer::NoSignIn => f.write_str("NoSignIn"),
            Answer::Ended => f.write_str("Ended"),
            Answer::Busy => f.write_str("Busy"),
            Answer::Failed => f.write_str("Failed"),
        }
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        if let Answer::Token { bearer, .. } = self {
            bearer.fill(0);
            core::hint::black_box(&bearer);
        }
    }
}

/// Why an answer is not one of the device's forms. Its words never hold a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AnswerError {
    /// A `200` whose body is not `Bearer <token>`, its end and two line breaks, exactly.
    NotAToken,
    /// Another status, or a refusal's body that is not its word.
    NotTheDevices(u16),
}

impl fmt::Display for AnswerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AnswerError::NotAToken => f.write_str("a 200 that held no token"),
            AnswerError::NotTheDevices(s) => write!(f, "an answer {s} not of the sign-in device's"),
        }
    }
}

/// A token's bytes: 1 to [`MAX_TOKEN`] of printable ASCII, no space.
fn valid_token(token: &[u8]) -> bool {
    !token.is_empty() && token.len() <= MAX_TOKEN && token.iter().all(u8::is_ascii_graphic)
}

/// A count of milliseconds written in decimal, without a leading zero.
fn read_ms(text: &[u8]) -> Option<u64> {
    let canonical = !text.is_empty()
        && text.len() <= 20
        && text.iter().all(u8::is_ascii_digit)
        && (text.len() == 1 || text.first() != Some(&b'0'));
    if !canonical {
        return None;
    }
    core::str::from_utf8(text).ok()?.parse().ok()
}

impl Answer {
    /// A token's answer: `bearer` is `Bearer <token>`. `None` for a token that is not one.
    pub fn token(token: &[u8], end_ms: u64) -> Option<Answer> {
        if !valid_token(token) {
            return None;
        }
        let mut bearer = b"Bearer ".to_vec();
        bearer.extend_from_slice(token);
        Some(Answer::Token { bearer, end_ms })
    }

    /// The answer of `status` with `body`; anything that is not exactly what
    /// [`encode`](Self::encode) writes is refused.
    pub fn read(status: u16, body: &[u8]) -> Result<Answer, AnswerError> {
        let word = |w: &str, a: Answer| {
            if body == format!("{w}\n").as_bytes() {
                Ok(a)
            } else {
                Err(AnswerError::NotTheDevices(status))
            }
        };
        match status {
            200 => {
                let rest = body
                    .strip_prefix(b"Bearer ")
                    .ok_or(AnswerError::NotAToken)?;
                let line = rest
                    .iter()
                    .position(|b| *b == b'\n')
                    .ok_or(AnswerError::NotAToken)?;
                let (token, end) = rest.split_at(line);
                let end = end
                    .strip_prefix(b"\n")
                    .and_then(|e| e.strip_suffix(b"\n"))
                    .ok_or(AnswerError::NotAToken)?;
                let end_ms = read_ms(end).ok_or(AnswerError::NotAToken)?;
                Answer::token(token, end_ms).ok_or(AnswerError::NotAToken)
            }
            404 => word(words::NO_SIGN_IN, Answer::NoSignIn),
            410 => word(words::SIGN_IN_ENDED, Answer::Ended),
            503 => word(words::BUSY, Answer::Busy),
            502 => word(words::FAILED, Answer::Failed),
            other => Err(AnswerError::NotTheDevices(other)),
        }
    }

    /// Its status and body, canonical: what the device writes.
    pub fn encode(&self) -> (u16, Vec<u8>) {
        let refusal = |status: u16, w: &str| (status, format!("{w}\n").into_bytes());
        match self {
            Answer::Token { bearer, end_ms } => {
                let mut body = bearer.clone();
                body.push(b'\n');
                body.extend_from_slice(end_ms.to_string().as_bytes());
                body.push(b'\n');
                (200, body)
            }
            Answer::NoSignIn => refusal(404, words::NO_SIGN_IN),
            Answer::Ended => refusal(410, words::SIGN_IN_ENDED),
            Answer::Busy => refusal(503, words::BUSY),
            Answer::Failed => refusal(502, words::FAILED),
        }
    }
}
