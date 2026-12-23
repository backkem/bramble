//! A provider's sign-in stood in (decision 0091): its OAuth token endpoint as a provider's own
//! command-line tool uses it, and the API's check of the token it gives. For checks alone,
//! as the rest of this crate: made-up codes and tokens, nothing sent to the provider.
//!
//! Each code exchanged starts a **sign-in** of its own (one a box, as each box signs in itself),
//! holding one pair of tokens at a time:
//!
//! - `POST /v1/oauth/token`, `grant_type=authorization_code`, form-encoded (as such a tool exchanges
//!   a code): the code must be [`CODE`], the verifier present; a new sign-in, answered with a pair of
//!   tokens whose access token lives [`SignIns::first_lifetime_s`] seconds. A lifetime under the
//!   tool's threshold (120 s for the one checked) makes its next run refresh at once.
//! - `POST /v1/oauth/token`, `grant_type=refresh_token`, JSON (as the tool refreshes): the refresh
//!   token must be a sign-in's present one; answered with that sign-in's next pair, an hour long.
//!   A refresh token is good once, as a rotating one is: used again, `400 invalid_grant`.
//! - `POST /v1/oauth/token/revoke` (as the tool signs out): [`SignIns::revoke`], the
//!   sign-in whose token the body names ends; answered `200` whatever it names.
//!   [`SignIns::revoke_all`] ends every one, as signing out everywhere at the provider does.
//! - The API: a request whose `authorization` is `Bearer` and a sign-in's present access token is
//!   taken (`200`); anything else is `401`: a token refreshed since, of a sign-in ended, or made up.
//!
//! Every token is [`ACCESS`] or [`REFRESH`] and a counter, so that a check can look for the
//! prefixes in what it must not hold.

/// The made-up authorization code a check pastes, before its `#` and the sign-in's state.
pub const CODE: &str = "made-up-code";
/// What every access token given starts with.
pub const ACCESS: &str = "made-up-access-";
/// What every refresh token given starts with.
pub const REFRESH: &str = "made-up-refresh-";

/// One answer of the token endpoint: a status and a JSON body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The status.
    pub status: u16,
    /// The body, JSON.
    pub body: Vec<u8>,
}

/// The provider's sign-in, stood in: the pairs given so far, and each sign-in's present pair.
#[derive(Clone, Debug)]
pub struct SignIns {
    /// How many pairs were given; the last is `<ACCESS><n>`, `<REFRESH><n>`.
    given: u32,
    /// The first access token's lifetime, in seconds.
    first_lifetime_s: u32,
    /// What each request to the token endpoint was, a line each, with no token or code.
    seen: Vec<String>,
    /// Each sign-in not ended: the number of its present pair.
    live: Vec<u32>,
}

impl SignIns {
    /// A sign-in endpoint whose first access token lives `first_lifetime_s` seconds.
    pub fn new(first_lifetime_s: u32) -> SignIns {
        SignIns {
            given: 0,
            first_lifetime_s,
            seen: Vec::new(),
            live: Vec::new(),
        }
    }

    /// The first access token's lifetime, in seconds.
    pub fn first_lifetime_s(&self) -> u32 {
        self.first_lifetime_s
    }

    /// How many pairs were given.
    pub fn given(&self) -> u32 {
        self.given
    }

    /// The last access token given, if any.
    pub fn last_access(&self) -> Option<String> {
        (self.given > 0).then(|| format!("{ACCESS}{}", self.given))
    }

    /// What each request to the token endpoint was: its grant and its answer, a line each.
    pub fn seen(&self) -> &[String] {
        &self.seen
    }

    /// Answers a request to the token endpoint, given its `content-type` and its body.
    pub fn exchange(&mut self, content_type: Option<&str>, body: &[u8]) -> Answer {
        let body = String::from_utf8_lossy(body);
        let json = content_type.is_some_and(|c| c.starts_with("application/json"));
        let field = |name: &str| {
            if json {
                json_string(&body, name)
            } else {
                form_value(&body, name)
            }
        };
        let grant = field("grant_type").unwrap_or_default();
        let answer = match grant.as_str() {
            "authorization_code"
                if field("code").as_deref() == Some(CODE)
                    && field("code_verifier").is_some_and(|v| !v.is_empty()) =>
            {
                self.given = self.given.saturating_add(1);
                self.live.push(self.given);
                self.pair(self.first_lifetime_s)
            }
            "refresh_token"
                if let Some(i) = field("refresh_token")
                    .and_then(|t| number(&t, REFRESH))
                    .and_then(|n| self.live.iter().position(|&l| l == n)) =>
            {
                self.given = self.given.saturating_add(1);
                if let Some(l) = self.live.get_mut(i) {
                    *l = self.given;
                }
                self.pair(3600)
            }
            _ => Answer {
                status: 400,
                body: br#"{"error":"invalid_grant"}"#.to_vec(),
            },
        };
        self.seen.push(format!(
            "token grant_type={grant} -> {} pairs={}",
            answer.status, self.given
        ));
        answer
    }

    /// Answers a revocation, given its `content-type` and its body: the sign-in whose present access
    /// or refresh token the body's `token` is ends, as a sign-out does. Whether one ended.
    pub fn revoke(&mut self, content_type: Option<&str>, body: &[u8]) -> bool {
        let body = String::from_utf8_lossy(body);
        let json = content_type.is_some_and(|c| c.starts_with("application/json"));
        let token = if json {
            json_string(&body, "token")
        } else {
            form_value(&body, "token")
        };
        let n = token
            .as_deref()
            .and_then(|t| number(t, ACCESS).or_else(|| number(t, REFRESH)));
        let before = self.live.len();
        self.live.retain(|&l| Some(l) != n);
        let ended = self.live.len() < before;
        self.seen
            .push(format!("revoke ended={ended} pairs={}", self.given));
        ended
    }

    /// Ends every sign-in, as signing out everywhere at the provider does: the API takes no token
    /// and no refresh is good until a code is exchanged again.
    pub fn revoke_all(&mut self) {
        self.live.clear();
        self.seen.push(format!("revoke-all pairs={}", self.given));
    }

    /// The API's check of a request's `authorization`: `200` for a sign-in's present access token.
    pub fn api(&self, authorization: Option<&str>) -> u16 {
        let n = authorization
            .and_then(|a| a.strip_prefix("Bearer "))
            .and_then(|t| number(t, ACCESS));
        match n {
            Some(n) if self.live.contains(&n) => 200,
            _ => 401,
        }
    }

    fn pair(&self, lifetime_s: u32) -> Answer {
        let n = self.given;
        let body = format!(
            "{{\"access_token\":\"{ACCESS}{n}\",\"refresh_token\":\"{REFRESH}{n}\",\
             \"expires_in\":{lifetime_s},\"token_type\":\"Bearer\",\
             \"scope\":\"user:profile user:inference\",\
             \"organization\":{{\"uuid\":\"00000000-0000-4000-8000-000000000001\",\"name\":\"Stand-in organization\"}},\
             \"account\":{{\"uuid\":\"00000000-0000-4000-8000-000000000002\",\"email_address\":\"owner@example.invalid\"}}}}"
        );
        Answer {
            status: 200,
            body: body.into_bytes(),
        }
    }
}

/// The number of a token that is `prefix` and a number as the stand-in writes it (no leading zero).
fn number(token: &str, prefix: &str) -> Option<u32> {
    let digits = token.strip_prefix(prefix)?;
    if digits.is_empty()
        || !digits.bytes().all(|b| b.is_ascii_digit())
        || (digits.len() > 1 && digits.starts_with('0'))
    {
        return None;
    }
    digits.parse().ok()
}

/// A value of an `application/x-www-form-urlencoded` body.
fn form_value(body: &str, name: &str) -> Option<String> {
    body.split('&').find_map(|pair| {
        let (n, v) = pair.split_once('=')?;
        (percent_decode(n) == name).then(|| percent_decode(v))
    })
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'+' => out.push(b' '),
            b'%' => {
                let hex = bytes
                    .get(i.saturating_add(1)..i.saturating_add(3))
                    .and_then(|h| std::str::from_utf8(h).ok())
                    .and_then(|h| u8::from_str_radix(h, 16).ok());
                if let Some(v) = hex {
                    out.push(v);
                    i = i.saturating_add(2);
                } else {
                    out.push(b'%');
                }
            }
            _ => out.push(b),
        }
        i = i.saturating_add(1);
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A string field of a JSON object, by `serde_json`.
fn json_string(body: &str, name: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    value.get(name)?.as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORM: Option<&str> = Some("application/x-www-form-urlencoded");
    const JSON: Option<&str> = Some("application/json");

    #[test]
    fn a_code_then_refreshes_each_good_once() {
        let mut s = SignIns::new(30);
        assert_eq!(s.api(Some("Bearer made-up-access-0")), 401);
        let other = s.exchange(
            FORM,
            b"grant_type=authorization_code&code=other&code_verifier=v",
        );
        assert_eq!(other.status, 400);
        let no_verifier = s.exchange(FORM, b"grant_type=authorization_code&code=made-up-code");
        assert_eq!(no_verifier.status, 400);
        let first = s.exchange(
            FORM,
            b"grant_type=authorization_code&code=made-up-code&code_verifier=v&redirect_uri=https%3A%2F%2Fa",
        );
        assert_eq!(first.status, 200);
        let text = String::from_utf8(first.body).unwrap();
        assert!(text.contains("\"made-up-refresh-1\"") && text.contains("\"expires_in\":30"));
        assert_eq!(s.api(Some("Bearer made-up-access-1")), 200);
        let refresh = br#"{"grant_type":"refresh_token","refresh_token":"made-up-refresh-1"}"#;
        assert_eq!(s.exchange(JSON, refresh).status, 200);
        assert_eq!(s.api(Some("Bearer made-up-access-1")), 401, "replaced");
        assert_eq!(s.api(Some("Bearer made-up-access-2")), 200);
        assert_eq!(s.exchange(JSON, refresh).status, 400, "good once");
        assert_eq!(s.given(), 2);
        assert_eq!(s.seen().len(), 5);
        assert!(s.seen().iter().all(|l| !l.contains("made-up")));
    }

    #[test]
    fn sign_ins_live_side_by_side_and_end_alone() {
        let mut s = SignIns::new(300);
        let code = b"grant_type=authorization_code&code=made-up-code&code_verifier=v";
        // Two sign-ins, as two boxes make: each one's token taken.
        assert_eq!(s.exchange(FORM, code).status, 200);
        assert_eq!(s.exchange(FORM, code).status, 200);
        assert_eq!(s.api(Some("Bearer made-up-access-1")), 200);
        assert_eq!(s.api(Some("Bearer made-up-access-2")), 200);
        // The first refreshed: its old token no longer taken, the second's still.
        let refresh = br#"{"grant_type":"refresh_token","refresh_token":"made-up-refresh-1"}"#;
        assert_eq!(s.exchange(JSON, refresh).status, 200);
        assert_eq!(s.api(Some("Bearer made-up-access-1")), 401);
        assert_eq!(s.api(Some("Bearer made-up-access-3")), 200);
        assert_eq!(s.api(Some("Bearer made-up-access-2")), 200);
        // The second signed out by its refresh token: it ends, the first lives on.
        assert!(s.revoke(
            FORM,
            b"token=made-up-refresh-2&token_type_hint=refresh_token"
        ));
        assert_eq!(s.api(Some("Bearer made-up-access-2")), 401);
        assert_eq!(s.api(Some("Bearer made-up-access-3")), 200);
        let again = br#"{"grant_type":"refresh_token","refresh_token":"made-up-refresh-2"}"#;
        assert_eq!(s.exchange(JSON, again).status, 400, "ended");
        // A token no sign-in holds ends nothing; a revocation by access token ends its own.
        assert!(!s.revoke(JSON, br#"{"token":"made-up-access-1"}"#));
        assert!(s.revoke(JSON, br#"{"token":"made-up-access-3"}"#));
        assert_eq!(s.api(Some("Bearer made-up-access-3")), 401);
        // Signed out everywhere, then a new sign-in.
        assert_eq!(s.exchange(FORM, code).status, 200);
        s.revoke_all();
        assert_eq!(s.api(Some("Bearer made-up-access-4")), 401);
        assert_eq!(s.exchange(FORM, code).status, 200);
        assert_eq!(s.api(Some("Bearer made-up-access-5")), 200);
        assert!(s.seen().iter().all(|l| !l.contains("made-up")));
    }

    #[test]
    fn tokens_of_another_form_are_refused() {
        let mut s = SignIns::new(300);
        let code = b"grant_type=authorization_code&code=made-up-code&code_verifier=v";
        assert_eq!(s.exchange(FORM, code).status, 200);
        for bad in [
            "Bearer made-up-access-",
            "Bearer made-up-access-1x",
            "made-up-access-1",
            "Bearer made-up-refresh-1",
            "Bearer made-up-access-01",
        ] {
            assert_eq!(s.api(Some(bad)), 401, "{bad}");
        }
        assert_eq!(s.api(None), 401);
    }
}
