//! What a box's lease is told, as its text keeps it, and the exchange's two messages: the token
//! request's body and the token endpoint's answer, as the provider's documentation gives them
//! (read 2026-12-12; decision 0078, "What was read").

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use bramble_out_rules::LeaseText;

use crate::json::{self, Value};
use crate::{Key, b64};

/// The kind's name in a lease's text: `bramble-lease 1 federation`.
pub const KIND: &str = "federation";
/// The provider's token endpoint, which a lease's text names only when it is another (a
/// stand-in's, in a check).
pub const TOKEN_URL: &str = "https://api.anthropic.com/v1/oauth/token";
/// The grant: RFC 7523's `jwt-bearer`.
pub const GRANT_TYPE: &str = "urn:ietf:params:oauth:grant-type:jwt-bearer";
/// The audience the provider's own guides configure for the exchange (its SPIFFE, Kubernetes and
/// GitHub Actions pages); the reference does not state it in so many words.
pub const AUDIENCE: &str = "https://api.anthropic.com";
/// How long an assertion is good for, in seconds. A token lives at most twice the assertion's
/// remaining life, so 600 s lets a federation rule's token of up to 20 minutes through (the
/// Console's wizard sets 10), and stays far below the issuer's default bound of 3,600.
pub const JWT_LIFETIME_S: u64 = 600;

/// The settings of a lease's text, in the order they are written; `key` last.
const ORDER: [&str; 8] = [
    "issuer",
    "subject",
    "organization",
    "rule",
    "account",
    "workspace",
    "token-url",
    "key",
];

/// What a box's lease is told by its owner: the token endpoint, and who it asks as. None of it is
/// secret; the key is apart. The organization and the rule are set once the owner has made them,
/// after the key: a lease without them is kept, and refused at use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The token endpoint: [`TOKEN_URL`], or a stand-in's in a check.
    pub token_url: String,
    /// `iss`: the issuer, byte for byte as registered.
    pub issuer: String,
    /// `sub`: this box, as the federation rule's subject prefix expects.
    pub subject: String,
    /// `organization_id`, a UUID, once set.
    pub organization: Option<String>,
    /// `federation_rule_id`, `fdrl_…`, once set.
    pub rule: Option<String>,
    /// `service_account_id`, `svac_…`, when given.
    pub account: Option<String>,
    /// `workspace_id`, `wrkspc_…`, when given (needed for a rule of more than one workspace).
    pub workspace: Option<String>,
}

/// Why settings or a lease's text were refused, naming the setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SettingsError {
    /// The setting named is not what it should be.
    Field(&'static str),
    /// The setting named is needed and not set.
    Missing(&'static str),
    /// The text is of another kind.
    NotFederation,
    /// The text has a setting this kind does not know, or its settings out of order.
    NotCanonical,
}

fn shape(name: &str) -> &'static str {
    match name {
        "token-url" => "an https URL",
        "issuer" => "the issuer's https URL as registered, at most 255 bytes",
        "subject" => "printable ASCII, no space, quote or backslash, at most 255 bytes",
        "organization" => "the organization's id, a UUID in lower case",
        "rule" => "the federation rule's id, fdrl_ and letters, digits, _ or -",
        "account" => "the service account's id, svac_ and letters, digits, _ or -",
        "workspace" => "the workspace's id, wrkspc_ and letters, digits, _ or -",
        "key" => "a P-256 private key, 32 bytes in base64url",
        _ => "not this kind's",
    }
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettingsError::Field(name) => write!(f, "{name}: {}", shape(name)),
            SettingsError::Missing(name) => write!(f, "{name} is not set"),
            SettingsError::NotFederation => f.write_str("not a lease of kind federation"),
            SettingsError::NotCanonical => f.write_str(
                "not a federation lease's text: a setting it does not know, or out of order",
            ),
        }
    }
}

fn id_with(prefix: &str, s: &str) -> bool {
    s.strip_prefix(prefix).is_some_and(|rest| {
        !rest.is_empty()
            && rest.len() <= 64
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    })
}

fn uuid(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => c.is_ascii_digit() || (b'a'..=b'f').contains(c),
        })
}

fn url(s: &str) -> bool {
    s.len() > "https://".len()
        && s.len() <= 255
        && s.starts_with("https://")
        && json::plain(s)
        && !s.contains(' ')
}

impl Settings {
    /// Settings with an issuer and a subject alone, for the provider's token endpoint.
    pub fn new(issuer: &str, subject: &str) -> Settings {
        Settings {
            token_url: TOKEN_URL.into(),
            issuer: issuer.into(),
            subject: subject.into(),
            organization: None,
            rule: None,
            account: None,
            workspace: None,
        }
    }

    /// Checks every setting given: the URLs `https://`, the subject a plain string, the ids in
    /// the shapes the documentation gives (`fdrl_`, `svac_`, `wrkspc_`, a UUID in lower case).
    pub fn check(&self) -> Result<(), SettingsError> {
        let fields = [
            ("token-url", url(&self.token_url)),
            ("issuer", url(&self.issuer)),
            (
                "subject",
                !self.subject.is_empty()
                    && self.subject.len() <= 255
                    && json::plain(&self.subject)
                    && !self.subject.contains(' '),
            ),
            (
                "organization",
                self.organization.as_deref().is_none_or(uuid),
            ),
            (
                "rule",
                self.rule.as_deref().is_none_or(|r| id_with("fdrl_", r)),
            ),
            (
                "account",
                self.account.as_deref().is_none_or(|a| id_with("svac_", a)),
            ),
            (
                "workspace",
                self.workspace
                    .as_deref()
                    .is_none_or(|w| id_with("wrkspc_", w)),
            ),
        ];
        match fields.iter().find(|(_, ok)| !ok) {
            Some((name, _)) => Err(SettingsError::Field(name)),
            None => Ok(()),
        }
    }

    /// [`Settings::check`], and the organization and the rule set: all an exchange needs.
    pub fn complete(&self) -> Result<(), SettingsError> {
        self.check()?;
        if self.organization.is_none() {
            return Err(SettingsError::Missing("organization"));
        }
        if self.rule.is_none() {
            return Err(SettingsError::Missing("rule"));
        }
        Ok(())
    }

    /// The token request's JSON body for `assertion`, members in a fixed order, the optional ones
    /// only when given. Sent as `content-type: application/json`.
    pub fn token_request(&self, assertion: &str) -> String {
        let mut body = format!(
            r#"{{"grant_type":"{GRANT_TYPE}","assertion":"{assertion}","federation_rule_id":"{}","organization_id":"{}""#,
            self.rule.as_deref().unwrap_or_default(),
            self.organization.as_deref().unwrap_or_default()
        );
        if let Some(account) = &self.account {
            body.push_str(&format!(r#","service_account_id":"{account}""#));
        }
        if let Some(workspace) = &self.workspace {
            body.push_str(&format!(r#","workspace_id":"{workspace}""#));
        }
        body.push('}');
        body
    }

    /// The lease's text of these settings and `key`: `bramble-lease 1 federation`, then
    /// `issuer`, `subject`, `organization`, `rule`, `account`, `workspace` and `token-url` as
    /// set (`token-url` only when it is not [`TOKEN_URL`]), and `key`, base64url of its 32 bytes.
    pub fn lease_text(&self, key: &Key) -> Result<LeaseText, SettingsError> {
        self.check()?;
        let mut scalar = key.to_bytes();
        let encoded = b64::encode(&scalar);
        scalar.fill(0);
        let mut settings: Vec<(&str, &str)> = Vec::new();
        settings.push(("issuer", &self.issuer));
        settings.push(("subject", &self.subject));
        let optional = [
            ("organization", self.organization.as_deref()),
            ("rule", self.rule.as_deref()),
            ("account", self.account.as_deref()),
            ("workspace", self.workspace.as_deref()),
            (
                "token-url",
                Some(self.token_url.as_str()).filter(|u| *u != TOKEN_URL),
            ),
        ];
        for (name, value) in optional {
            if let Some(v) = value {
                settings.push((name, v));
            }
        }
        settings.push(("key", &encoded));
        let text = LeaseText::new(KIND, &settings).map_err(|_| SettingsError::NotCanonical);
        let mut encoded = encoded.into_bytes();
        encoded.fill(0);
        core::hint::black_box(&encoded);
        text
    }

    /// The settings and the key of a lease's text of kind `federation`: its settings known, in
    /// [`Settings::lease_text`]'s order, each once, `issuer`, `subject` and `key` present, and
    /// `token-url` only when it is another than [`TOKEN_URL`]; one text per lease.
    pub fn from_text(text: &LeaseText) -> Result<(Settings, Key), SettingsError> {
        if text.kind() != KIND {
            return Err(SettingsError::NotFederation);
        }
        let mut at = 0usize;
        for (name, _) in text.settings() {
            let place = ORDER
                .get(at..)
                .unwrap_or_default()
                .iter()
                .position(|n| n == name)
                .ok_or(SettingsError::NotCanonical)?;
            at = at.saturating_add(place).saturating_add(1);
        }
        let get = |name: &'static str| text.get(name).map(String::from);
        let required = |name: &'static str| get(name).ok_or(SettingsError::Missing(name));
        let token_url = match text.get("token-url") {
            Some(TOKEN_URL) => return Err(SettingsError::NotCanonical),
            Some(u) => u.into(),
            None => TOKEN_URL.into(),
        };
        let settings = Settings {
            token_url,
            issuer: required("issuer")?,
            subject: required("subject")?,
            organization: get("organization"),
            rule: get("rule"),
            account: get("account"),
            workspace: get("workspace"),
        };
        settings.check()?;
        let encoded = text.get("key").ok_or(SettingsError::Missing("key"))?;
        let mut scalar = b64::decode(encoded.as_bytes()).ok_or(SettingsError::Field("key"))?;
        let key = <[u8; 32]>::try_from(scalar.as_slice())
            .ok()
            .and_then(|bytes| Key::from_bytes(&bytes).ok());
        scalar.fill(0);
        core::hint::black_box(&scalar);
        Ok((settings, key.ok_or(SettingsError::Field("key"))?))
    }
}

/// A token the endpoint gave.
#[derive(Clone, PartialEq, Eq)]
pub struct Token {
    /// `access_token`, sent as `authorization: Bearer <it>`.
    pub value: String,
    /// `expires_in`: seconds.
    pub expires_in: u64,
    /// `scope`, as the rule granted it.
    pub scope: Option<String>,
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never the token.
        f.debug_struct("Token")
            .field("expires_in", &self.expires_in)
            .field("scope", &self.scope)
            .finish()
    }
}

/// Why an answer gave no token.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TokenRefusal {
    /// The endpoint refused, in the API's error shape: its status and `error.type`
    /// (`authentication_error` for every assertion it denies, `invalid_request_error`,
    /// `rate_limit_error`, …).
    Refused {
        /// The answer's status.
        status: u16,
        /// Its `error.type`, or `None` if the body was not the API's error shape.
        kind: Option<String>,
    },
    /// A `200` whose body is not a token answer.
    NotAToken,
}

/// Reads the token endpoint's answer: a `200` with `access_token` (16 to 4,096 bytes of
/// printable ASCII, no space), `token_type` `Bearer` and an `expires_in` of 1 s to two days;
/// anything else is a refusal.
pub fn read_answer(status: u16, body: &[u8]) -> Result<Token, TokenRefusal> {
    let doc = json::read(body);
    if status != 200 {
        let kind = doc
            .as_ref()
            .filter(|d| d.get("type").and_then(Value::as_str) == Some("error"))
            .and_then(|d| d.get("error"))
            .and_then(|e| e.get("type"))
            .and_then(Value::as_str)
            .filter(|k| k.len() <= 64 && json::plain(k) && !k.contains(' '))
            .map(String::from);
        return Err(TokenRefusal::Refused { status, kind });
    }
    let doc = doc.ok_or(TokenRefusal::NotAToken)?;
    let value = doc
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|t| (16..=4096).contains(&t.len()) && json::plain(t) && !t.contains(' '))
        .ok_or(TokenRefusal::NotAToken)?;
    let bearer = doc
        .get("token_type")
        .and_then(Value::as_str)
        .is_some_and(|t| t.eq_ignore_ascii_case("bearer"));
    let expires_in = doc
        .get("expires_in")
        .and_then(Value::as_int)
        .and_then(|n| u64::try_from(n).ok())
        .filter(|n| (1..=86_400 * 2).contains(n));
    match (bearer, expires_in) {
        (true, Some(expires_in)) => Ok(Token {
            value: value.into(),
            expires_in,
            scope: doc
                .get("scope")
                .and_then(Value::as_str)
                .filter(|s| s.len() <= 255 && json::plain(s))
                .map(String::from),
        }),
        _ => Err(TokenRefusal::NotAToken),
    }
}
