//! A stand-in for the model provider's token endpoint (`POST /v1/oauth/token`, the `jwt-bearer`
//! grant) and for the API's check of the token it gives, as pure functions of the request and
//! the time (decision 0078). For checks alone: the scenarios' stand-in for the world, `brambled`'s
//! checks and the agent kit's rehearsal ask it in the provider's place, and nothing that uses it
//! sends a byte to the provider.
//!
//! [`sign_in`] stands in for the sign-in the provider's own command-line tool makes, and its token
//! endpoint's code and refresh grants (decision 0091).
//!
//! It checks an assertion the way the provider's documentation says it does (read 2026-12-12):
//! the issuer byte for byte, a `kid` that names a key of the issuer's inline JWKS, the signature,
//! `iat` and `exp` present with 30 s of leeway, `exp - iat` within the issuer's bound, `aud`, the
//! rule's subject prefix, a `jti` good once per issuer, the rule's workspace. Every denial of an
//! assertion is the same `401 authentication_error` "Authentication failed"; the reason is kept in
//! [`Endpoint::history`], as the Console's authentication history keeps it. A token lives the
//! lesser of the rule's lifetime and twice the assertion's remaining life, and never less than
//! 60 s. What the documentation does not state (the order of the checks, the status of a wrong
//! service account) is this stand-in's choice, and said where it is made.
//!
//! Only `ES256` is verified here; the other algorithms the provider takes are refused as if their
//! signature failed. Its JSON is `serde_json`'s and its base64url its own, not the box's.

#![forbid(unsafe_code)]

pub mod sign_in;

use std::collections::{BTreeMap, BTreeSet};

use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use serde_json::{Value, json};

/// The audience the provider's guides configure, when the rule names none.
pub const AUDIENCE: &str = "https://api.anthropic.com";
/// The leeway on `exp`, `nbf` and `iat`, in seconds.
pub const LEEWAY_S: u64 = 30;
/// The largest assertion, in bytes.
pub const MAX_ASSERTION: usize = 16 * 1024;
/// The algorithms the provider takes.
pub const ALGORITHMS: [&str; 9] = [
    "ES256", "ES384", "ES512", "RS256", "RS384", "RS512", "PS256", "PS384", "PS512",
];
/// The grant.
pub const GRANT_TYPE: &str = "urn:ietf:params:oauth:grant-type:jwt-bearer";

/// A federation issuer whose keys are uploaded (`jwks.type = inline`).
#[derive(Clone, Debug)]
pub struct Issuer {
    /// `issuer_url`: what `iss` must be, byte for byte.
    pub issuer_url: String,
    /// `jwks.keys`: the JWKS's `keys` array, not its wrapper.
    pub keys: Vec<Value>,
    /// `check_jti` (the provider's default: true).
    pub check_jti: bool,
    /// `max_jwt_lifetime_seconds` (the provider's default: 3,600).
    pub max_jwt_lifetime_s: u64,
}

impl Issuer {
    /// An issuer at `issuer_url` whose `keys` is the JSON array `keys` (what `brambled ctl jwks`
    /// prints), `check_jti` on and the provider's default bound of 3,600 s.
    pub fn inline(issuer_url: &str, keys: &str) -> Result<Issuer, String> {
        match serde_json::from_str::<Value>(keys) {
            Ok(Value::Array(keys)) if !keys.is_empty() => Ok(Issuer {
                issuer_url: issuer_url.to_owned(),
                keys,
                check_jti: true,
                max_jwt_lifetime_s: 3_600,
            }),
            _ => Err("keys: a JSON array of at least one JWK".to_owned()),
        }
    }
}

/// A federation rule.
#[derive(Clone, Debug)]
pub struct Rule {
    /// `fdrl_…`.
    pub id: String,
    /// The organization it belongs to.
    pub organization: String,
    /// `match.subject_prefix`: exact, or a prefix when it ends in `*`.
    pub subject_prefix: String,
    /// `match.audience`, overriding [`AUDIENCE`].
    pub audience: Option<String>,
    /// `token_lifetime_seconds`, 60 to 86,400.
    pub token_lifetime_s: u64,
    /// `oauth_scope`.
    pub scope: String,
    /// `target.service_account_id`.
    pub service_account: String,
    /// The workspaces it is enabled for.
    pub workspaces: Vec<String>,
    /// Archived: it refuses every exchange.
    pub archived: bool,
}

/// Why an exchange was denied, as the Console's history would say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Denial {
    /// The rule is archived.
    Archived,
    /// Not three base64url parts of JSON, or larger than 16 KiB.
    Malformed,
    /// `iss` is not the issuer's URL.
    Issuer,
    /// No `kid` in the header.
    NoKid,
    /// The `kid` names no key of the issuer.
    UnknownKid,
    /// An algorithm the provider does not take (`HS*`, `none`), or not the key's.
    Algorithm,
    /// The signature does not verify.
    Signature,
    /// No `iat`, or no `exp`.
    MissingTime,
    /// `iat` in the future, beyond the leeway.
    IatInFuture,
    /// `exp` in the past, beyond the leeway.
    Expired,
    /// `nbf` in the future, beyond the leeway.
    NotYetValid,
    /// `exp - iat` beyond the issuer's bound.
    TooLong,
    /// `aud` is not the expected audience.
    Audience,
    /// `sub` does not match the rule's subject prefix (`match_subject_prefix`).
    Subject,
    /// The `jti` was exchanged before (`jti_reused`).
    JtiReused,
    /// The rule has more than one workspace and none was named (`workspace_id_required`).
    WorkspaceRequired,
    /// The workspace named is not one the rule is enabled for.
    Workspace,
    /// The service account named is not the rule's (the status is not stated: a 401 here).
    Account,
    /// The organization named is not the rule's.
    Organization,
}

/// An HTTP answer: status and JSON body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// Its status.
    pub status: u16,
    /// Its body.
    pub body: Vec<u8>,
}

/// The stand-in: one issuer, one rule, the `jti`s it has taken and the tokens it has given.
#[derive(Debug)]
pub struct Endpoint {
    issuer: Issuer,
    rule: Rule,
    seen_jti: BTreeSet<String>,
    tokens: BTreeMap<String, u64>,
    minted: u64,
    requests: u64,
    history: Vec<(u64, Denial)>,
}

fn b64(text: &str) -> Option<Vec<u8>> {
    let mut bits = 0u32;
    let mut count = 0u32;
    let mut out = Vec::new();
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(v);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    (count < 6 && bits == 0).then_some(out)
}

/// Whether the compact JWS `assertion` is signed by the P-256 key `jwk` (ES256, `r || s`).
pub fn verify_es256(jwk: &Value, assertion: &str) -> Result<(), Denial> {
    if jwk.get("kty").and_then(Value::as_str) != Some("EC")
        || jwk.get("crv").and_then(Value::as_str) != Some("P-256")
    {
        return Err(Denial::Algorithm);
    }
    let coordinate = |name: &str| {
        jwk.get(name)
            .and_then(Value::as_str)
            .and_then(b64)
            .filter(|b| b.len() == 32)
    };
    let (Some(x), Some(y)) = (coordinate("x"), coordinate("y")) else {
        return Err(Denial::UnknownKid);
    };
    let point: Vec<u8> = [&[4u8][..], &x, &y].concat();
    let key = VerifyingKey::from_sec1_bytes(&point).map_err(|_| Denial::UnknownKid)?;
    let (input, signature) = assertion.rsplit_once('.').ok_or(Denial::Malformed)?;
    let signature = b64(signature).ok_or(Denial::Malformed)?;
    let signature = Signature::from_slice(&signature).map_err(|_| Denial::Signature)?;
    key.verify(input.as_bytes(), &signature)
        .map_err(|_| Denial::Signature)
}

/// `seconds` since 1970 as an answer's `date` (RFC 9110's IMF-fixdate), as the provider's
/// endpoint sends it: `Sat, 12 Dec 2026 20:10:44 GMT`. The stand-in's own, not the box's reader.
pub fn http_date(seconds: u64) -> String {
    let days = seconds / 86_400;
    let rest = seconds % 86_400;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{}, {day:02} {} {year} {:02}:{:02}:{:02} GMT",
        WEEKDAYS[(days % 7) as usize],
        MONTHS[(month - 1) as usize],
        rest / 3_600,
        rest / 60 % 60,
        rest % 60
    )
}

fn error(status: u16, kind: &str, message: &str, n: u64) -> Answer {
    let body = json!({
        "type": "error",
        "error": {"type": kind, "message": message},
        "request_id": format!("req_standin_{n:06}"),
    });
    Answer {
        status,
        body: body.to_string().into_bytes(),
    }
}

impl Endpoint {
    /// A stand-in for `issuer` and `rule`.
    pub fn new(issuer: Issuer, rule: Rule) -> Endpoint {
        Endpoint {
            issuer,
            rule,
            seen_jti: BTreeSet::new(),
            tokens: BTreeMap::new(),
            minted: 0,
            requests: 0,
            history: Vec::new(),
        }
    }

    /// Replaces the issuer's whole `keys` array, as an update of the issuer does.
    pub fn set_keys(&mut self, keys: Vec<Value>) {
        self.issuer.keys = keys;
    }

    /// Archives the rule: exchanges stop, tokens given before stay good until they end.
    pub fn archive(&mut self) {
        self.rule.archived = true;
    }

    /// The denials so far, with the time of each: the Console's authentication history.
    pub fn history(&self) -> &[(u64, Denial)] {
        &self.history
    }

    /// How many tokens it has given.
    pub fn given(&self) -> u64 {
        self.minted
    }

    /// Every token given so far stops being good, as if the provider revoked them: the API answers
    /// `401` to each from now on.
    pub fn revoke_all(&mut self) {
        self.tokens.clear();
    }

    /// `POST /v1/oauth/token` with a JSON `body`, at `now_s`.
    pub fn exchange(&mut self, now_s: u64, body: &[u8]) -> Answer {
        self.requests += 1;
        let n = self.requests;
        let bad = |field: &str| {
            error(
                400,
                "invalid_request_error",
                &format!("{field}: invalid"),
                n,
            )
        };
        let Ok(Value::Object(req)) = serde_json::from_slice::<Value>(body) else {
            return bad("body");
        };
        let field = |name: &str| req.get(name).and_then(Value::as_str);
        if field("grant_type") != Some(GRANT_TYPE) {
            return bad("grant_type");
        }
        let Some(assertion) = field("assertion") else {
            return bad("assertion");
        };
        let Some(rule_id) = field("federation_rule_id").filter(|r| r.starts_with("fdrl_")) else {
            return bad("federation_rule_id");
        };
        let Some(organization) = field("organization_id") else {
            return bad("organization_id");
        };
        if req
            .get("workspace_id")
            .is_some_and(|w| !w.as_str().is_some_and(|w| w.starts_with("wrkspc_")))
        {
            return bad("workspace_id");
        }
        // An unknown rule: 401, and no line in the history.
        if rule_id != self.rule.id {
            return error(401, "authentication_error", "Authentication failed", n);
        }
        let denied = self.check(now_s, assertion, organization, &req);
        match denied {
            Err(denial) => {
                self.history.push((now_s, denial));
                error(401, "authentication_error", "Authentication failed", n)
            }
            Ok(exp) => {
                let remaining = exp.saturating_sub(now_s);
                let life = self
                    .rule
                    .token_lifetime_s
                    .min(remaining.saturating_mul(2))
                    .max(60);
                self.minted += 1;
                let token = format!("sk-ant-oat01-standin-{:08}", self.minted);
                self.tokens
                    .insert(token.clone(), now_s.saturating_add(life));
                let body = json!({
                    "access_token": token,
                    "token_type": "Bearer",
                    "expires_in": life,
                    "scope": self.rule.scope,
                });
                Answer {
                    status: 200,
                    body: body.to_string().into_bytes(),
                }
            }
        }
    }

    /// The order of these checks is the stand-in's; the documentation does not state one.
    fn check(
        &mut self,
        now_s: u64,
        assertion: &str,
        organization: &str,
        req: &serde_json::Map<String, Value>,
    ) -> Result<u64, Denial> {
        if self.rule.archived {
            return Err(Denial::Archived);
        }
        if organization != self.rule.organization {
            return Err(Denial::Organization);
        }
        if let Some(account) = req.get("service_account_id")
            && account.as_str() != Some(self.rule.service_account.as_str())
        {
            return Err(Denial::Account);
        }
        match (
            req.get("workspace_id").and_then(Value::as_str),
            self.rule.workspaces.len(),
        ) {
            (None, 1) => {}
            (None, _) => return Err(Denial::WorkspaceRequired),
            (Some(w), _) if self.rule.workspaces.iter().any(|x| x == w) => {}
            (Some(_), _) => return Err(Denial::Workspace),
        }
        if assertion.len() > MAX_ASSERTION {
            return Err(Denial::Malformed);
        }
        let parts: Vec<&str> = assertion.split('.').collect();
        let [h, c, s] = parts.as_slice() else {
            return Err(Denial::Malformed);
        };
        let header: Value = b64(h)
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or(Denial::Malformed)?;
        let claims: Value = b64(c)
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or(Denial::Malformed)?;
        b64(s).ok_or(Denial::Malformed)?;
        let alg = header.get("alg").and_then(Value::as_str).unwrap_or("none");
        if !ALGORITHMS.contains(&alg) {
            return Err(Denial::Algorithm);
        }
        if claims.get("iss").and_then(Value::as_str) != Some(self.issuer.issuer_url.as_str()) {
            return Err(Denial::Issuer);
        }
        let kid = header
            .get("kid")
            .and_then(Value::as_str)
            .ok_or(Denial::NoKid)?;
        let jwk = self
            .issuer
            .keys
            .iter()
            .find(|k| k.get("kid").and_then(Value::as_str) == Some(kid))
            .ok_or(Denial::UnknownKid)?;
        if alg != "ES256" {
            return Err(Denial::Algorithm);
        }
        verify_es256(jwk, assertion)?;
        let time = |name: &str| claims.get(name).and_then(Value::as_u64);
        let (Some(iat), Some(exp)) = (time("iat"), time("exp")) else {
            return Err(Denial::MissingTime);
        };
        if iat > now_s.saturating_add(LEEWAY_S) {
            return Err(Denial::IatInFuture);
        }
        if now_s > exp.saturating_add(LEEWAY_S) {
            return Err(Denial::Expired);
        }
        if time("nbf").is_some_and(|nbf| nbf > now_s.saturating_add(LEEWAY_S)) {
            return Err(Denial::NotYetValid);
        }
        if exp.saturating_sub(iat) > self.issuer.max_jwt_lifetime_s {
            return Err(Denial::TooLong);
        }
        let audience = self.rule.audience.as_deref().unwrap_or(AUDIENCE);
        let aud_ok = match claims.get("aud") {
            Some(Value::String(a)) => a == audience,
            Some(Value::Array(list)) => list.iter().any(|a| a.as_str() == Some(audience)),
            _ => false,
        };
        if !aud_ok {
            return Err(Denial::Audience);
        }
        let sub = claims.get("sub").and_then(Value::as_str).unwrap_or("");
        let sub_ok = match self.rule.subject_prefix.strip_suffix('*') {
            Some(prefix) => sub.starts_with(prefix) && !sub.is_empty(),
            None => sub == self.rule.subject_prefix,
        };
        if !sub_ok {
            return Err(Denial::Subject);
        }
        if let Some(jti) = claims.get("jti").and_then(Value::as_str)
            && self.issuer.check_jti
            && !self.seen_jti.insert(jti.to_owned())
        {
            return Err(Denial::JtiReused);
        }
        Ok(exp)
    }

    /// The API's check of a request's `authorization` at `now_s`: `200` for a token this
    /// stand-in gave that has not ended, `401` otherwise.
    pub fn api(&self, now_s: u64, authorization: Option<&str>) -> u16 {
        match authorization
            .and_then(|a| a.strip_prefix("Bearer "))
            .and_then(|t| self.tokens.get(t))
        {
            Some(until) if now_s < *until => 200,
            _ => 401,
        }
    }
}
