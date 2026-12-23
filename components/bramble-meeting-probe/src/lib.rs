//! A stand-in for the world beyond a box's HTTP edge device in scenarios (decision 0067, section
//! 13.4): the edge device's trial image carries each request to it as a forward proxy would, in
//! absolute form on TCP port 3128, and it answers by rule, as no relay would, and journals each
//! request line. Not part of any box.
//!
//! The rules, in order of arrival: a `GET` is answered `200` with a body no relay would send; any
//! other plain request `403`; the first WebSocket upgrade `403` too; every later upgrade is
//! accepted, sent the text messages `one` and `two`, and closed with 1000. **Every answer but a
//! switch carries a forged `bramble-refused`**, which the box's node must strip: a device hears
//! no refusal of its box that its box did not make.
//!
//! **As a provider** (decision 0074), given `app.bramble-meeting-probe.provider-host` and
//! `-provider-key` in its settings: a request to that host is answered `200` when its `x-api-key`
//! is that made-up key and `401` otherwise; with `?then=elsewhere` in its URL, `302` to
//! `https://elsewhere.example/landing`; with a field `x-echo`, its answer's body is the request's
//! fields. With `wait=<ms>` in its query (decision 0075), it answers that many ms later. Then
//! every request is journalled with the credential fields it came with, whether the key was
//! right, whether a signature's fields came, and its body's length ([`Rules::fields_line`]),
//! never a value. (It serves one request at a time.)
//!
//! **As the provider's token endpoint** too (decision 0078), given the settings under
//! [`FEDERATION_KEY_PREFIX`]: `bramble-provider-standin` answers a `POST` to [`TOKEN_PATH`] at the
//! provider's host (a box's assertion verified against the issuer's keys, a token given or a `401`
//! with its reason kept), with a `date` from its clock, which may be set ahead of or behind the
//! box's; a request to the provider with `authorization` is answered as one with the made-up key
//! when the stand-in gave that token and it is good, and `401` otherwise. Each exchange is
//! journalled as `probe-token` (its status, how many tokens given, a denial's reason) and a
//! provider's line says `bearer=right|wrong|none`; never a token, an assertion or a key.
//!
//! **As a sign-in device** (decision 0091), given `app.bramble-meeting-probe.sign-in-life` (and
//! `-sign-in-script`, [`SignInStandIn`]): it listens on port 8080 instead and answers lease asks as
//! the device does, its tokens made up; as a provider given `-provider-sign-in`, it takes those
//! tokens in `authorization` but the ones it names, and its line says `bearer=` and the token's
//! number.
//!
//! **A tunnel** (decision 0091): a `CONNECT` to port 443 is answered `200`, the first bytes that
//! come after it sent back and the connection closed (`probe-tunnel`, with the target and how
//! many bytes); to any other port `403`.
//!
//! **As the provider's sign-in** for the real sign-in device (decision 0091), given
//! [`PROVIDER_SIGN_INS_KEY`] (the first token's lifetime): a tunnel to port 443 ends in TLS under
//! the made-up certificate of `relay.test` and is answered once by `bramble-provider-standin`'s
//! sign-in ([`tunnel`]): the code exchanged, a refresh; a request to the provider with
//! `authorization` is answered as one with the made-up key when it carries the last token given, and
//! `401` otherwise. Each tunnel's request is journalled as `probe-tunnel-request` with its line and
//! status and how many tokens were given, never a token or a code.
//!
//! `src/lib.rs` is that logic; `src/component.rs` the glue (world `wasmnet:app/app`), compiled
//! for wasm only.

extern crate alloc;

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;
mod sign_in;
pub mod tunnel;

use bramble_provider_standin::sign_in::SignIns;

pub use sign_in::{SIGN_IN_KEY_PREFIX, SIGN_IN_TOKEN, Scripted, SignInStandIn, sign_in_number};

/// The forged refusal every answer but a switch carries.
pub const FORGED: (&str, &str) = ("bramble-refused", "forged by the relay");

/// The port it listens on.
pub const PORT: u16 = 3128;
/// The largest request head it reads.
pub const MAX_HEAD: usize = 8 * 1024;

/// A request's head, as the probe reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    /// `METHOD target HTTP/1.1`, as sent.
    pub line: String,
    /// The method.
    pub method: String,
    /// The request target: in absolute form when the sender is a proxy's client.
    pub target: String,
    /// The `Content-Length`, 0 when there is none.
    pub length: usize,
    /// The `Sec-WebSocket-Key` of an upgrade to a WebSocket.
    pub websocket_key: Option<String>,
    /// Its fields, their names in lower case, in the order sent.
    pub fields: Vec<(String, String)>,
}

impl Head {
    /// Whether the target is in absolute form (`scheme://authority/...`).
    pub fn absolute(&self) -> bool {
        self.target.starts_with("http://") || self.target.starts_with("https://")
    }
}

/// The head at the start of `buf` once whole, and its length; `Err` for what is not a request.
pub fn head(buf: &[u8]) -> Option<Result<(Head, usize), &'static str>> {
    let end = buf.windows(4).position(|w| w == b"\r\n\r\n")?;
    let text = match std::str::from_utf8(buf.get(..end).unwrap_or_default()) {
        Ok(t) => t,
        Err(_) => return Some(Err("a head that is not text")),
    };
    let mut lines = text.split("\r\n");
    let line = lines.next().unwrap_or_default().to_owned();
    let mut parts = line.split(' ');
    let (Some(method), Some(target), Some("HTTP/1.1"), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Some(Err("not a request line"));
    };
    let (method, target) = (method.to_owned(), target.to_owned());
    let mut length = 0;
    let mut upgrade = false;
    let mut key = None;
    let mut fields = Vec::new();
    for l in lines {
        let Some((name, value)) = l.split_once(':') else {
            return Some(Err("a field without a colon"));
        };
        let value = value.trim();
        fields.push((name.trim().to_ascii_lowercase(), value.to_owned()));
        match name.to_ascii_lowercase().as_str() {
            "content-length" => match value.parse() {
                Ok(n) => length = n,
                Err(_) => return Some(Err("a bad Content-Length")),
            },
            "upgrade" => upgrade = value.eq_ignore_ascii_case("websocket"),
            "sec-websocket-key" => key = Some(value.to_owned()),
            _ => {}
        }
    }
    let websocket_key = if upgrade { key } else { None };
    Some(Ok((
        Head {
            line,
            method,
            target,
            length,
            websocket_key,
            fields,
        },
        end + 4,
    )))
}

/// What the probe answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// A whole answer, then the connection closed.
    Answer(Vec<u8>),
    /// The upgrade's `101`, then these frames, then the connection closed.
    WebSocket(Vec<u8>, Vec<Vec<u8>>),
    /// A whole answer this many ms from now, then the connection closed.
    Later(u64, Vec<u8>),
    /// A tunnel's `200` (decision 0091), then the first bytes that come sent back, then the
    /// connection closed.
    Tunnel(Vec<u8>),
}

impl Reply {
    /// The status it answers with.
    pub fn status(&self) -> u16 {
        match self {
            Reply::Answer(a) | Reply::Later(_, a) => a
                .get(9..12)
                .and_then(|s| std::str::from_utf8(s).ok())
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            Reply::WebSocket(..) => 101,
            Reply::Tunnel(_) => 200,
        }
    }
}

fn answer(status: &str, fields: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status}\r\n");
    for (n, v) in fields {
        out.push_str(&format!("{n}: {v}\r\n"));
    }
    out.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ));
    let mut out = out.into_bytes();
    out.extend_from_slice(body);
    out
}

/// A server's frame: final, unmasked.
fn frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![
        0x80 | opcode,
        u8::try_from(payload.len()).unwrap_or(125).min(125),
    ];
    out.extend_from_slice(payload.get(..125.min(payload.len())).unwrap_or_default());
    out
}

/// The settings of its provider: the host it answers for, and the made-up key it takes.
pub const PROVIDER_HOST_KEY: &str = "app.bramble-meeting-probe.provider-host";
/// See [`PROVIDER_HOST_KEY`].
pub const PROVIDER_KEY_KEY: &str = "app.bramble-meeting-probe.provider-key";
/// As a provider, it takes the sign-in stand-in's tokens too (decision 0091): `on`, or the numbers of
/// the tokens it refuses, comma-separated.
pub const PROVIDER_SIGN_IN_KEY: &str = "app.bramble-meeting-probe.provider-sign-in";
/// As a provider, its sign-in stood in for the real sign-in device (decision 0091): the first access
/// token's lifetime in seconds. A tunnel to port 443 then ends in its TLS ([`tunnel`]).
pub const PROVIDER_SIGN_INS_KEY: &str = "app.bramble-meeting-probe.provider-sign-ins";
/// With [`PROVIDER_SIGN_INS_KEY`], every sign-in revoked this many seconds after it starts, as signing
/// out everywhere at the provider does.
pub const PROVIDER_SIGN_INS_REVOKE_KEY: &str =
    "app.bramble-meeting-probe.provider-sign-ins-revoke-after";
/// Where its provider sends a request with `?then=elsewhere`: another host.
pub const ELSEWHERE: &str = "https://elsewhere.example/landing";
/// The fields that carry a credential, which a provider's line names when they come.
const CREDENTIALS: [&str; 4] = ["authorization", "cookie", "x-api-key", "api-key"];

/// A provider it answers as (decision 0074): the host, and the made-up key it takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provider {
    /// The host, in lower case.
    pub host: String,
    /// The key a request's `x-api-key` must be.
    pub key: String,
}

/// The settings of its provider's token endpoint (decision 0078), each under its app prefix:
/// `-issuer` (the issuer's URL), `-keys` (the issuer's `keys`, a JSON array), `-rule` (`fdrl_…`),
/// `-organization`, `-account` (`svac_…`), `-workspace`, `-subject` (the rule's subject prefix,
/// `bramble-box:*` if not given), `-audience` (if not the provider's), `-lifetime` (the rule's
/// token lifetime in s, 600 if not given), `-ahead` (s its clock is ahead of the box's, may be
/// negative) and `-revoke-after` (s after the first token it gives at which it revokes every token
/// given, once).
pub const FEDERATION_KEY_PREFIX: &str = "app.bramble-meeting-probe.federation-";
/// The token endpoint's path at its provider's host.
pub const TOKEN_PATH: &str = "/v1/oauth/token";

/// The provider's token endpoint stood in (decision 0078): `bramble-provider-standin`, its
/// clock, and its one revocation.
#[derive(Debug)]
pub struct Federation {
    endpoint: bramble_provider_standin::Endpoint,
    ahead_s: i64,
    revoke_after_s: Option<u64>,
    first_given_s: Option<u64>,
    revoked: bool,
}

impl Federation {
    /// The stand-in of `settings` (each `(name, value)`, the name after
    /// [`FEDERATION_KEY_PREFIX`]); `None` without an issuer; `Err` naming a setting that is not
    /// one.
    pub fn from_settings(settings: &[(String, String)]) -> Option<Result<Federation, String>> {
        let get = |n: &str| {
            settings
                .iter()
                .find(|(k, _)| k == n)
                .map(|(_, v)| v.trim().to_owned())
        };
        let issuer_url = get("issuer")?;
        Some((|| {
            let need = |n: &str| get(n).ok_or(format!("federation-{n}: needed"));
            let number = |n: &str, default: i64| {
                get(n)
                    .map(|v| {
                        v.parse::<i64>()
                            .map_err(|_| format!("federation-{n}: a number"))
                    })
                    .unwrap_or(Ok(default))
            };
            let issuer = bramble_provider_standin::Issuer::inline(&issuer_url, &need("keys")?)?;
            let rule = bramble_provider_standin::Rule {
                id: need("rule")?,
                organization: need("organization")?,
                subject_prefix: get("subject").unwrap_or_else(|| "bramble-box:*".to_owned()),
                audience: get("audience"),
                token_lifetime_s: u64::try_from(number("lifetime", 600)?)
                    .map_err(|_| "federation-lifetime: a number".to_owned())?,
                scope: "workspace:inference".to_owned(),
                service_account: get("account").unwrap_or_default(),
                // One workspace, so that a request need not name it unless told to.
                workspaces: vec![get("workspace").unwrap_or_else(|| "wrkspc_standin".to_owned())],
                archived: false,
            };
            let revoke_after_s = match number("revoke-after", -1)? {
                n if n < 0 => None,
                n => Some(n.unsigned_abs()),
            };
            Ok(Federation {
                endpoint: bramble_provider_standin::Endpoint::new(issuer, rule),
                ahead_s: number("ahead", 0)?,
                revoke_after_s,
                first_given_s: None,
                revoked: false,
            })
        })())
    }

    /// Its own clock at the box's `now_s`.
    fn now(&self, now_s: u64) -> u64 {
        now_s.saturating_add_signed(self.ahead_s)
    }

    /// The token endpoint's answer to `body`, and the line's fields: its status, how many tokens
    /// it has given, why it refused (never a token).
    fn exchange(&mut self, body: &[u8], now_s: u64) -> (Vec<u8>, Vec<(&'static str, String)>) {
        let now = self.now(now_s);
        self.revoke_due(now);
        let denials = self.endpoint.history().len();
        let a = self.endpoint.exchange(now, body);
        if a.status == 200 && self.first_given_s.is_none() {
            self.first_given_s = Some(now);
        }
        let mut line = vec![
            ("status", a.status.to_string()),
            ("given", self.endpoint.given().to_string()),
        ];
        if let Some((_, why)) = self.endpoint.history().get(denials) {
            line.push(("denial", format!("{why:?}")));
        }
        let date = bramble_provider_standin::http_date(now);
        let answer = answer(
            &status_line(a.status),
            &[("Content-Type", "application/json"), ("Date", &date)],
            &a.body,
        );
        (answer, line)
    }

    /// Revokes every token given, once, when its time has come: at the first exchange or check
    /// of a token from then on.
    fn revoke_due(&mut self, now: u64) {
        if let (Some(after), Some(first)) = (self.revoke_after_s, self.first_given_s)
            && !self.revoked
            && now >= first.saturating_add(after)
        {
            self.endpoint.revoke_all();
            self.revoked = true;
        }
    }

    /// Whether the API takes the request's `authorization` at the box's `now_s`; first revoking
    /// every token once its time to has come.
    fn api(&mut self, authorization: Option<&str>, now_s: u64) -> bool {
        let now = self.now(now_s);
        self.revoke_due(now);
        self.endpoint.api(now, authorization) == 200
    }
}

fn status_line(status: u16) -> String {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        429 => "Too Many Requests",
        _ => "Answer",
    };
    format!("{status} {reason}")
}

/// The path of an absolute-form target, without its query.
fn path_of(target: &str) -> &str {
    let rest = target
        .strip_prefix("https://")
        .or_else(|| target.strip_prefix("http://"))
        .unwrap_or(target);
    let path = rest.find('/').and_then(|i| rest.get(i..)).unwrap_or("/");
    path.split('?').next().unwrap_or("/")
}

/// The probe's rules: how many upgrades it has seen decides the next one.
#[derive(Debug, Default)]
pub struct Rules {
    upgrades: u32,
    provider: Option<Provider>,
    federation: Option<Federation>,
    /// Whether the last request's bearer token was taken: `right`, `wrong` or `none`.
    bearer: Option<&'static str>,
    /// The token endpoint's line of the last request, if it was one.
    token: Option<Vec<(&'static str, String)>>,
    /// It takes the sign-in stand-in's tokens, but those numbered here (decision 0091).
    sign_in: Option<Vec<u32>>,
    /// The number of the last request's sign-in token, if it had one.
    sign_in_number: Option<u32>,
    /// The provider's sign-in stood in for the real sign-in device (decision 0091): its tokens
    /// taken at the API, its exchange inside a tunnel ([`tunnel`]).
    sign_ins: Option<SignIns>,
    /// When every sign-in is revoked at the provider, as signing out everywhere does (once), by the
    /// box's wall clock in seconds.
    revoke_at_s: Option<u64>,
}

/// The host of an absolute-form target, in lower case.
fn host_of(target: &str) -> String {
    let rest = target
        .strip_prefix("https://")
        .or_else(|| target.strip_prefix("http://"))
        .unwrap_or_default();
    let authority = rest.split(['/', '?']).next().unwrap_or_default();
    let host = match authority.find(']') {
        Some(end) if authority.starts_with('[') => authority.get(..=end).unwrap_or_default(),
        _ => authority.split(':').next().unwrap_or_default(),
    };
    host.to_ascii_lowercase()
}

/// The `wait=<ms>` of a target's query, if it has one.
fn wait_of(target: &str) -> Option<u64> {
    let (_, query) = target.split_once('?')?;
    query
        .split('&')
        .find_map(|p| p.strip_prefix("wait="))
        .and_then(|ms| ms.parse().ok())
}

/// A provider's answer: `302` to [`ELSEWHERE`] when asked, `200` for its key (its body the
/// request's fields with `x-echo`), `401` otherwise.
fn provider_reply(p: &Provider, head: &Head) -> Vec<u8> {
    if head.target.contains("?then=elsewhere") {
        return answer("302 Found", &[("Location", ELSEWHERE), FORGED], b"");
    }
    let right = head
        .fields
        .iter()
        .any(|(n, v)| n == "x-api-key" && *v == p.key);
    if !right {
        return answer(
            "401 Unauthorized",
            &[("Content-Type", "application/json")],
            b"{\"error\":\"invalid x-api-key\"}",
        );
    }
    if head.fields.iter().any(|(n, _)| n == "x-echo") {
        let mut body = String::new();
        for (n, v) in &head.fields {
            body.push_str(&format!("{n}: {v}\n"));
        }
        return answer("200 OK", &[("Content-Type", "text/plain")], body.as_bytes());
    }
    answer(
        "200 OK",
        &[("Content-Type", "application/json"), FORGED],
        b"{\"content\":\"a made-up answer\"}",
    )
}

impl Rules {
    /// Rules that answer as `provider` too.
    pub fn with_provider(provider: Option<Provider>) -> Rules {
        Rules {
            provider,
            ..Rules::default()
        }
    }

    /// Rules that answer as `provider`, taking the sign-in stand-in's tokens but those `refused`
    /// (decision 0091).
    pub fn with_sign_in(provider: Provider, refused: Vec<u32>) -> Rules {
        Rules {
            provider: Some(provider),
            sign_in: Some(refused),
            ..Rules::default()
        }
    }

    /// Rules that answer as `provider` and as its sign-in, stood in (decision 0091): the real
    /// sign-in device's tool exchanges its code and refreshes inside a tunnel ([`tunnel`]), the
    /// first access token living `first_lifetime_s` seconds, and the API takes the last token given.
    pub fn with_sign_ins(provider: Provider, first_lifetime_s: u32) -> Rules {
        Rules {
            provider: Some(provider),
            sign_ins: Some(SignIns::new(first_lifetime_s)),
            ..Rules::default()
        }
    }

    /// The same rules, every sign-in revoked at `at_s` (the box's wall clock, in seconds).
    pub fn revoking_at(mut self, at_s: u64) -> Rules {
        self.revoke_at_s = Some(at_s);
        self
    }

    /// Revokes every sign-in if its time has come and it has not been done: whether it was now.
    pub fn revoke_due(&mut self, now_s: u64) -> bool {
        match (self.revoke_at_s, self.sign_ins.as_mut()) {
            (Some(at), Some(s)) if now_s >= at => {
                s.revoke_all();
                self.revoke_at_s = None;
                true
            }
            _ => false,
        }
    }

    /// The stood-in sign-in, if these rules have one.
    pub fn sign_ins_mut(&mut self) -> Option<&mut SignIns> {
        self.sign_ins.as_mut()
    }

    /// Rules that answer as `provider` and as its token endpoint, `federation` (decision 0078).
    pub fn with_federation(provider: Provider, federation: Federation) -> Rules {
        Rules {
            provider: Some(provider),
            federation: Some(federation),
            ..Rules::default()
        }
    }

    /// The token endpoint's line of the last request, if it was one: its status, the tokens given
    /// so far, why it refused.
    pub fn token_line(&mut self) -> Option<Vec<(&'static str, String)>> {
        self.token.take()
    }

    /// With a provider: the line's fields for `head`, `host=<h> credentials=<names, or none>
    /// key=<right|wrong|none>`; never a value.
    pub fn fields_line(&self, head: &Head) -> Option<Vec<(&'static str, String)>> {
        let provider = self.provider.as_ref()?;
        let names: Vec<&str> = head
            .fields
            .iter()
            .map(|(n, _)| n.as_str())
            .filter(|n| CREDENTIALS.contains(n))
            .collect();
        let signed = if head
            .fields
            .iter()
            .any(|(n, _)| n == "x-amz-date" || n == "x-amz-content-sha256")
        {
            "yes"
        } else {
            "no"
        };
        let key = match head.fields.iter().find(|(n, _)| n == "x-api-key") {
            None => "none",
            Some((_, v)) if *v == provider.key => "right",
            Some(_) => "wrong",
        };
        let mut line = vec![
            ("host", host_of(&head.target)),
            (
                "credentials",
                if names.is_empty() {
                    "none".to_owned()
                } else {
                    names.join(",")
                },
            ),
            ("key", key.to_owned()),
            ("signed", signed.to_owned()),
            ("body", head.length.to_string()),
        ];
        if self.federation.is_some() {
            line.push(("bearer", self.bearer.unwrap_or("none").to_owned()));
        }
        if self.sign_in.is_some() {
            line.push(("bearer", self.bearer.unwrap_or("none").to_owned()));
            if let Some(n) = self.sign_in_number {
                line.push(("sign-in", n.to_string()));
            }
        }
        if let Some(s) = &self.sign_ins {
            line.push(("bearer", self.bearer.unwrap_or("none").to_owned()));
            line.push(("given", s.given().to_string()));
        }
        Some(line)
    }

    /// The reply to `head`, at the time 0 with no body: [`Rules::reply_at`].
    pub fn reply(&mut self, head: &Head) -> Reply {
        self.reply_at(head, &[], 0)
    }

    /// The reply to `head` with its `body`, at the box's wall clock `now_s`. As a provider's
    /// token endpoint, a `POST` to [`TOKEN_PATH`] is the stand-in's exchange, answered with its
    /// `date`; a request to the provider with `authorization` is answered `200` for a token the
    /// stand-in gave that is good, and `401` otherwise.
    pub fn reply_at(&mut self, head: &Head, body: &[u8], now_s: u64) -> Reply {
        self.bearer = None;
        self.token = None;
        self.sign_in_number = None;
        if head.method == "CONNECT" {
            // A tunnel to port 443 is opened and echoes; to any other port refused.
            return if head.target.ends_with(":443") {
                Reply::Tunnel(b"HTTP/1.1 200 Connection established\r\n\r\n".to_vec())
            } else {
                Reply::Answer(answer("403 Forbidden", &[FORGED], b""))
            };
        }
        if let Some(p) = &self.provider
            && head.websocket_key.is_none()
            && host_of(&head.target) == p.host
        {
            if let Some(refused) = &self.sign_in
                && let Some((_, authorization)) =
                    head.fields.iter().find(|(n, _)| n == "authorization")
            {
                // A sign-in's token: taken unless it is one refused, and answered as a request
                // with the made-up key is.
                let number = sign_in_number(authorization);
                self.sign_in_number = number;
                let taken = number.is_some_and(|n| !refused.contains(&n));
                self.bearer = Some(if taken { "right" } else { "wrong" });
                if !taken {
                    return Reply::Answer(answer(
                        "401 Unauthorized",
                        &[("Content-Type", "application/json")],
                        br#"{"type":"error","error":{"type":"authentication_error","message":"invalid bearer token"}}"#,
                    ));
                }
                let mut fields = head.fields.clone();
                fields.retain(|(n, _)| n != "x-api-key");
                fields.push(("x-api-key".to_owned(), p.key.clone()));
                let taken_head = Head {
                    fields,
                    ..head.clone()
                };
                return Reply::Answer(provider_reply(p, &taken_head));
            }
            if let Some(s) = &self.sign_ins
                && let Some((_, authorization)) =
                    head.fields.iter().find(|(n, _)| n == "authorization")
            {
                // The stood-in sign-in's last token: answered as a request with the made-up key is.
                let taken = s.api(Some(authorization)) == 200;
                self.bearer = Some(if taken { "right" } else { "wrong" });
                if !taken {
                    return Reply::Answer(answer(
                        "401 Unauthorized",
                        &[("Content-Type", "application/json")],
                        br#"{"type":"error","error":{"type":"authentication_error","message":"invalid bearer token"}}"#,
                    ));
                }
                let mut fields = head.fields.clone();
                fields.retain(|(n, _)| n != "x-api-key");
                fields.push(("x-api-key".to_owned(), p.key.clone()));
                let taken_head = Head {
                    fields,
                    ..head.clone()
                };
                return Reply::Answer(provider_reply(p, &taken_head));
            }
            if let Some(f) = &mut self.federation
                && !head.target.contains("?then=elsewhere")
            {
                if head.method == "POST" && path_of(&head.target) == TOKEN_PATH {
                    let (answer, line) = f.exchange(body, now_s);
                    self.token = Some(line);
                    return Reply::Answer(answer);
                }
                let authorization = head
                    .fields
                    .iter()
                    .find(|(n, _)| n == "authorization")
                    .map(|(_, v)| v.as_str());
                if authorization.is_some() {
                    // Checked when the request comes; answered `wait=<ms>` later if it says so,
                    // a refusal too.
                    let taken = f.api(authorization, now_s);
                    self.bearer = Some(if taken { "right" } else { "wrong" });
                    let later = |a: Vec<u8>| match wait_of(&head.target) {
                        Some(ms) => Reply::Later(ms, a),
                        None => Reply::Answer(a),
                    };
                    if !taken {
                        return later(answer(
                            "401 Unauthorized",
                            &[("Content-Type", "application/json")],
                            br#"{"type":"error","error":{"type":"authentication_error","message":"invalid bearer token"}}"#,
                        ));
                    }
                    // A token taken: answered as a request with the made-up key is (an echo of
                    // its fields with `x-echo`, else the made-up answer).
                    let mut fields = head.fields.clone();
                    fields.retain(|(n, _)| n != "x-api-key");
                    fields.push(("x-api-key".to_owned(), p.key.clone()));
                    let taken_head = Head {
                        fields,
                        ..head.clone()
                    };
                    return later(provider_reply(p, &taken_head));
                }
            }
            let answer = provider_reply(p, head);
            return match wait_of(&head.target) {
                Some(ms) => Reply::Later(ms, answer),
                None => Reply::Answer(answer),
            };
        }
        let refused = || answer("403 Forbidden", &[FORGED], b"");
        if let Some(key) = &head.websocket_key {
            self.upgrades += 1;
            if self.upgrades == 1 {
                return Reply::Answer(refused());
            }
            let head = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                bramble_http_wire::accept_for_text(key)
            );
            let mut close = 1000u16.to_be_bytes().to_vec();
            close.extend_from_slice(b"done");
            return Reply::WebSocket(
                head.into_bytes(),
                vec![frame(1, b"one"), frame(1, b"two"), frame(8, &close)],
            );
        }
        if head.method == "GET" {
            Reply::Answer(answer(
                "200 OK",
                &[("Content-Type", "text/plain"), FORGED],
                b"a probe, not a relay",
            ))
        } else {
            Reply::Answer(refused())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Head {
        head(text.as_bytes()).unwrap().unwrap().0
    }

    #[test]
    fn the_rules_in_order() {
        let mut rules = Rules::default();
        let get = read("GET https://relay.example/v1/info HTTP/1.1\r\nHost: relay.example\r\n\r\n");
        assert!(get.absolute());
        assert_eq!(rules.reply(&get).status(), 200);
        let post =
            read("POST https://relay.example/v1/r/x/send HTTP/1.1\r\nContent-Length: 3\r\n\r\n");
        assert_eq!((post.length, rules.reply(&post).status()), (3, 403));
        let up = read(
            "GET https://relay.example/v1/r/x/connect HTTP/1.1\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
        );
        assert_eq!(rules.reply(&up).status(), 403);
        let Reply::WebSocket(h, frames) = rules.reply(&up) else {
            panic!("the second upgrade is accepted");
        };
        assert!(
            String::from_utf8(h)
                .unwrap()
                .contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo=")
        );
        assert_eq!(frames.len(), 3);
        assert!(head(b"nonsense\r\n\r\n").unwrap().is_err());
        assert!(head(b"GET / HTTP/1.1\r\n").is_none());
        // Without a provider, no line of fields.
        assert_eq!(rules.fields_line(&get), None);
        // A tunnel to 443 opens, to another port not (decision 0091).
        let tunnel = read("CONNECT api.example:443 HTTP/1.1\r\nHost: api.example:443\r\n\r\n");
        assert_eq!(rules.reply(&tunnel).status(), 200);
        assert!(matches!(rules.reply(&tunnel), Reply::Tunnel(_)));
        let other = read("CONNECT api.example:444 HTTP/1.1\r\n\r\n");
        assert_eq!(rules.reply(&other).status(), 403);
    }

    #[test]
    fn as_a_provider() {
        const KEY: &str = "made-up-key-0123456789";
        let mut rules = Rules::with_provider(Some(Provider {
            host: "provider.example".into(),
            key: KEY.into(),
        }));
        let ask = |fields: &str, then: &str| {
            read(&format!(
                "POST https://provider.example/v1/messages{then} HTTP/1.1\r\n{fields}Content-Length: 2\r\n\r\n"
            ))
        };
        let right = ask(&format!("x-api-key: {KEY}\r\n"), "");
        assert_eq!(rules.reply(&right).status(), 200);
        let line = rules.fields_line(&right).unwrap();
        assert_eq!(
            line,
            vec![
                ("host", "provider.example".to_owned()),
                ("credentials", "x-api-key".to_owned()),
                ("key", "right".to_owned()),
                ("signed", "no".to_owned()),
                ("body", "2".to_owned()),
            ]
        );
        assert!(!format!("{line:?}").contains(KEY));
        let wrong = ask("X-Api-Key: device-own\r\nAuthorization: Bearer x\r\n", "");
        assert_eq!(rules.reply(&wrong).status(), 401);
        assert_eq!(
            rules.fields_line(&wrong).unwrap()[1..3],
            [
                ("credentials", "x-api-key,authorization".to_owned()),
                ("key", "wrong".to_owned())
            ]
        );
        // A signature's fields are named; a wait answers late.
        let signed = ask(
            &format!("x-api-key: {KEY}\r\nx-amz-date: 20270115T080000Z\r\n"),
            "?wait=90000",
        );
        assert_eq!(
            rules.fields_line(&signed).unwrap()[3],
            ("signed", "yes".to_owned())
        );
        assert!(
            matches!(rules.reply(&signed), Reply::Later(90_000, ref a) if a.starts_with(b"HTTP/1.1 200"))
        );
        assert_eq!(rules.reply(&ask("", "")).status(), 401);
        let Reply::Answer(echo) =
            rules.reply(&ask(&format!("x-api-key: {KEY}\r\nx-echo: 1\r\n"), ""))
        else {
            panic!("an answer");
        };
        assert!(String::from_utf8(echo).unwrap().contains(KEY));
        let Reply::Answer(moved) = rules.reply(&ask("", "?then=elsewhere")) else {
            panic!("an answer");
        };
        let moved = String::from_utf8(moved).unwrap();
        assert!(
            moved.starts_with("HTTP/1.1 302 ") && moved.contains(ELSEWHERE),
            "{moved}"
        );
        // Another host: the rules as before, and a line all the same.
        let other = read("GET https://elsewhere.example/landing HTTP/1.1\r\n\r\n");
        assert_eq!(rules.reply(&other).status(), 200);
        assert_eq!(
            rules.fields_line(&other).unwrap(),
            vec![
                ("host", "elsewhere.example".to_owned()),
                ("credentials", "none".to_owned()),
                ("key", "none".to_owned()),
                ("signed", "no".to_owned()),
                ("body", "0".to_owned()),
            ]
        );
        assert_eq!(host_of("https://[2001:db8::1]:8443/a"), "[2001:db8::1]");
    }

    /// As the provider's token endpoint: a box's assertion exchanged for a token, answered with
    /// its `date`; the token taken at the API, another refused; every token revoked once its time
    /// has come; and the line, which never holds a token.
    #[test]
    fn as_the_token_endpoint() {
        use bramble_federation::{Claims, Key, Settings};
        let key = Key::from_bytes(&[0x11; 32]).unwrap();
        let settings: Vec<(String, String)> = [
            ("issuer", "https://bramble.invalid/owner/x".to_owned()),
            ("keys", format!("[{}]", key.jwk())),
            ("rule", "fdrl_madeup".to_owned()),
            (
                "organization",
                "00000000-0000-4000-8000-000000000000".to_owned(),
            ),
            ("lifetime", "120".to_owned()),
            ("ahead", "-5".to_owned()),
            ("revoke-after", "200".to_owned()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
        let federation = Federation::from_settings(&settings).unwrap().unwrap();
        let provider = Provider {
            host: "provider.example".into(),
            key: "made-up-key-0123456789".into(),
        };
        let mut rules = Rules::with_federation(provider, federation);
        let t0 = 1_797_106_244;
        let mut s = Settings::new("https://bramble.invalid/owner/x", "bramble-box:a");
        s.organization = Some("00000000-0000-4000-8000-000000000000".into());
        s.rule = Some("fdrl_madeup".into());
        let assertion = key
            .assertion(&Claims {
                iss: &s.issuer,
                sub: &s.subject,
                aud: "https://api.anthropic.com",
                iat: t0,
                exp: t0 + 600,
                jti: [1; 16],
            })
            .unwrap();
        let body = s.token_request(&assertion);
        let post = read(&format!(
            "POST https://provider.example/v1/oauth/token HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            body.len()
        ));
        let Reply::Answer(a) = rules.reply_at(&post, body.as_bytes(), t0) else {
            panic!("an answer");
        };
        let text = String::from_utf8(a).unwrap();
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"), "{text}");
        assert!(
            text.contains("\r\nDate: Sat, 12 Dec 2026 20:10:39 GMT\r\n"),
            "{text}"
        );
        let line = rules.token_line().unwrap();
        assert_eq!(
            line,
            [("status", "200".to_owned()), ("given", "1".to_owned())]
        );
        let token = text
            .split("\"access_token\":\"")
            .nth(1)
            .and_then(|r| r.split('"').next())
            .unwrap()
            .to_owned();
        let with = |t: &str| {
            read(&format!(
                "POST https://provider.example/v1/messages HTTP/1.1\r\nauthorization: Bearer {t}\r\n\r\n"
            ))
        };
        assert_eq!(rules.reply_at(&with(&token), b"", t0 + 10).status(), 200);
        let fields = rules.fields_line(&with(&token)).unwrap();
        assert_eq!(fields.last(), Some(&("bearer", "right".to_owned())));
        assert!(fields.iter().all(|(_, v)| !v.contains(&token)));
        assert_eq!(rules.reply_at(&with("made-up"), b"", t0 + 11).status(), 401);
        // The same assertion again: refused, its reason in the line.
        let Reply::Answer(_) = rules.reply_at(&post, body.as_bytes(), t0 + 12) else {
            panic!("an answer");
        };
        assert_eq!(
            rules.token_line().unwrap(),
            [
                ("status", "401".to_owned()),
                ("given", "1".to_owned()),
                ("denial", "JtiReused".to_owned())
            ]
        );
        // Revoked 200 s after the first token: refused from then on.
        assert_eq!(rules.reply_at(&with(&token), b"", t0 + 100).status(), 200);
        assert_eq!(rules.reply_at(&with(&token), b"", t0 + 205).status(), 401);
        // A setting that is not one is refused, naming it.
        let mut wrong = settings.clone();
        wrong.retain(|(k, _)| k != "keys");
        assert_eq!(
            Federation::from_settings(&wrong).unwrap().unwrap_err(),
            "federation-keys: needed"
        );
    }
}
