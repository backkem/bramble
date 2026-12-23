//! An out rule: its text, what it lets through, and its cap.

use alloc::borrow::ToOwned as _;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::fmt;
use core::net::{Ipv4Addr, Ipv6Addr};

use crate::HOUR_MS;
use crate::secret::{valid_header, valid_name};

/// The first words of a rule's text that version 1 can say: its kind and version.
pub const RULE_VERSION: &str = "out-rule 1";
/// The first words of a rule's text that only version 2 can say (decision 0075): an app as its
/// requester, its own wait or its own body bound.
pub const RULE_VERSION_2: &str = "out-rule 2";
/// The first words of a rule's text that names a lease (decision 0078): only version 3 can say
/// one.
pub const RULE_VERSION_3: &str = "out-rule 3";
/// The first words of a tunnel rule's text (decision 0091): only version 4 can say one.
pub const RULE_VERSION_4: &str = "out-rule 4";
/// The longest rule's text, in bytes.
pub const MAX_RULE: usize = 1_024;
/// The most rules a box holds, beside the meeting's.
pub const MAX_RULES: usize = 16;
/// The highest cap: requests an hour.
pub const MAX_CAP: u32 = 10_000;
/// The most methods a rule names.
pub const MAX_METHODS: usize = 8;
/// How long the node waits for an answer under a rule that names no `wait`, in seconds.
pub const DEFAULT_WAIT: u32 = 30;
/// The longest `wait` a rule may name, in seconds.
pub const MAX_WAIT: u32 = 600;
/// The largest request body under a rule that names no `body`, in KiB.
pub const DEFAULT_BODY: u32 = 64;
/// The largest `body` a rule may name, in KiB: 1 MiB.
pub const MAX_BODY: u32 = 1_024;
/// The longest app name a rule names: a Deployment's name, a DNS label.
pub const MAX_APP_NAME: usize = 63;

/// The fields of a rule, in the order its text gives them, each with the first version that has
/// it.
const FIELDS: [(&str, u8); 9] = [
    ("from", 1),
    ("to", 1),
    ("methods", 1),
    ("secret", 1),
    ("lease", 3),
    ("header", 1),
    ("cap", 1),
    ("wait", 2),
    ("body", 2),
];
/// The highest version this box reads.
const LATEST: u8 = 4;

/// A scheme a rule names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Scheme {
    /// `http:`.
    Http,
    /// `https:`.
    Https,
    /// `tunnel:` (decision 0091): the bytes of a `CONNECT` to one host and port, which the box
    /// cannot read. Written `tunnel://<host>:<port>`, its port always and no path.
    Tunnel,
}

impl Scheme {
    /// `http`, `https` or `tunnel`.
    pub fn as_str(self) -> &'static str {
        match self {
            Scheme::Http => "http",
            Scheme::Https => "https",
            Scheme::Tunnel => "tunnel",
        }
    }

    /// The port its text leaves out; none for a tunnel (0 is no port).
    fn default_port(self) -> u16 {
        match self {
            Scheme::Http => 80,
            Scheme::Https => 443,
            Scheme::Tunnel => 0,
        }
    }
}

/// Who asks for a request out: a device on the box's system segment, known by its address there
/// (decision 0074), or an app, every replica of it on this box, known by its replica's key
/// (decision 0075).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Requester {
    /// A device on the system segment, by its IPv4 address in `169.254.0.0/16`.
    Device(Ipv4Addr),
    /// An app, by its Deployment's name.
    App(AppName),
}

impl Requester {
    /// How a line names it: `("device", "169.254.1.2")`, `("app", "agent")`.
    pub fn field(&self) -> (&'static str, String) {
        match self {
            Requester::Device(a) => ("device", a.to_string()),
            Requester::App(name) => ("app", name.as_str().to_owned()),
        }
    }

    /// How a rule's `from` writes it: the address, or `app:<name>`.
    fn text(&self) -> String {
        match self {
            Requester::Device(a) => a.to_string(),
            Requester::App(name) => format!("app:{}", name.as_str()),
        }
    }
}

/// An app's name as a rule names it: a Deployment's name, 1 to [`MAX_APP_NAME`] of `a`-`z`,
/// `0`-`9` and `-`, a letter or digit at each end (`bramble-apps`' rule). Held inline, so a
/// [`Requester`] is plain data.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AppName {
    len: u8,
    bytes: [u8; MAX_APP_NAME],
}

impl AppName {
    /// `name`, if it is an app's name.
    pub fn new(name: &str) -> Option<AppName> {
        let b = name.as_bytes();
        let label = !b.is_empty()
            && b.len() <= MAX_APP_NAME
            && b.iter()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
            && b.first().is_some_and(|c| *c != b'-')
            && b.last().is_some_and(|c| *c != b'-');
        if !label {
            return None;
        }
        let mut bytes = [0; MAX_APP_NAME];
        bytes.get_mut(..b.len())?.copy_from_slice(b);
        Some(AppName {
            len: u8::try_from(b.len()).ok()?,
            bytes,
        })
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        let b = self.bytes.get(..usize::from(self.len)).unwrap_or_default();
        core::str::from_utf8(b).unwrap_or_default()
    }
}

impl fmt::Debug for AppName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AppName({:?})", self.as_str())
    }
}

impl fmt::Display for AppName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The paths a rule names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathRule {
    /// This path alone (with any query).
    Exact(String),
    /// Every path under this one, which ends in `/`.
    Under(String),
}

impl PathRule {
    fn text(&self) -> &str {
        match self {
            PathRule::Exact(p) | PathRule::Under(p) => p,
        }
    }
}

/// A secret a rule puts on, and the field it fills.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretUse {
    name: String,
    header: String,
}

impl SecretUse {
    /// A secret's name and its field, if both are valid ([`valid_name`], [`valid_header`]).
    pub fn new(name: &str, header: &str) -> Option<SecretUse> {
        (valid_name(name) && valid_header(header)).then(|| SecretUse {
            name: name.to_owned(),
            header: header.to_owned(),
        })
    }

    /// The secret's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The field it fills, in lower case.
    pub fn header(&self) -> &str {
        &self.header
    }
}

/// A lease a rule puts on, and the field it fills (decision 0078): a value made for the occasion,
/// which the edge device asks the lease's kind for. Its name and field follow a secret's rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaseUse {
    name: String,
    header: String,
}

impl LeaseUse {
    /// A lease's name and its field, if both are valid ([`valid_name`], [`valid_header`]).
    pub fn new(name: &str, header: &str) -> Option<LeaseUse> {
        (valid_name(name) && valid_header(header)).then(|| LeaseUse {
            name: name.to_owned(),
            header: header.to_owned(),
        })
    }

    /// The lease's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The field it fills, in lower case.
    pub fn header(&self) -> &str {
        &self.header
    }
}

/// Why a rule's text was refused: the field, and what it should be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuleError {
    /// The field (`from`, `to`, ...), or `rule` for the whole line.
    pub field: &'static str,
    /// What it should be.
    pub why: &'static str,
}

impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.field, self.why)
    }
}

fn refuse<T>(field: &'static str, why: &'static str) -> Result<T, RuleError> {
    Err(RuleError { field, why })
}

/// One out rule (decision 0074, section 1; its second version, decision 0075; its third, decision
/// 0078; its fourth, a tunnel, decision 0091).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    from: Requester,
    scheme: Scheme,
    /// In lower case; an IPv6 address in brackets.
    host: String,
    port: u16,
    /// For a tunnel, `Exact("")`: it names no path.
    path: PathRule,
    methods: Vec<String>,
    /// Never both a secret and a lease.
    secret: Option<SecretUse>,
    lease: Option<LeaseUse>,
    cap: Option<u32>,
    /// Seconds; `None`: [`DEFAULT_WAIT`].
    wait: Option<u32>,
    /// KiB; `None`: [`DEFAULT_BODY`].
    body: Option<u32>,
}

/// A request a rule is asked about.
#[derive(Clone, Copy, Debug)]
pub struct Asked<'a> {
    /// Who asks.
    pub requester: Requester,
    /// Its method, as sent.
    pub method: &'a str,
    /// Its scheme.
    pub scheme: Scheme,
    /// Its host, in lower case; an IPv6 address in brackets.
    pub host: &'a str,
    /// Its port.
    pub port: u16,
    /// Its path from its `/`, with its query if any.
    pub path_and_query: &'a str,
}

impl Rule {
    /// A rule from its whole text, `out-rule 1 from=... to=...`, `out-rule 2 ...`, `out-rule 3
    /// ...` or `out-rule 4 ...`; anything that is not exactly what [`encode`](Self::encode) writes
    /// is refused, saying which field. A rule is written in the lowest version that can say it,
    /// and in no other.
    pub fn decode(text: &str) -> Result<Rule, RuleError> {
        if text.len() > MAX_RULE {
            return refuse("rule", "at most 1,024 bytes");
        }
        let mut words = text.splitn(3, ' ');
        if words.next() != Some("out-rule") {
            return refuse(
                "rule",
                "a rule's text begins `out-rule 1`, `out-rule 2`, `out-rule 3` or `out-rule 4`",
            );
        }
        let version = match words.next() {
            Some("1") => 1,
            Some("2") => 2,
            Some("3") => 3,
            Some("4") => 4,
            _ => {
                return refuse(
                    "version",
                    "this box reads `out-rule 1`, `out-rule 2`, `out-rule 3` and `out-rule 4`",
                );
            }
        };
        let rule = parse(version, words.next().unwrap_or_default())?;
        match rule.version() {
            v if v == version => {}
            1 => return refuse("version", "this rule is written `out-rule 1`"),
            2 => return refuse("version", "this rule is written `out-rule 2`"),
            3 => return refuse("version", "this rule is written `out-rule 3`"),
            _ => return refuse("version", "this rule is written `out-rule 4`"),
        }
        if rule.encode() != text {
            return refuse("rule", "not as it is written canonically");
        }
        Ok(rule)
    }

    /// A rule from its fields alone, as a person gives them (`brambled --allow`): [`decode`](
    /// Self::decode) of the lowest version that can say them, a space and `fields`.
    pub fn from_fields(fields: &str) -> Result<Rule, RuleError> {
        let version = parse(LATEST, fields)?.version();
        Rule::decode(&format!("out-rule {version} {fields}"))
    }

    /// The version its text is written in: 4 if it is a tunnel; else 3 if it names a lease; else
    /// 2 if it names an app, a wait or a body bound; else 1.
    pub fn version(&self) -> u8 {
        let needs_2 =
            matches!(self.from, Requester::App(_)) || self.wait.is_some() || self.body.is_some();
        if self.scheme == Scheme::Tunnel {
            4
        } else if self.lease.is_some() {
            3
        } else if needs_2 {
            2
        } else {
            1
        }
    }

    /// The rule's text, canonical.
    pub fn encode(&self) -> String {
        let mut text = format!(
            "out-rule {} from={} to={}://{}",
            self.version(),
            self.from.text(),
            self.scheme.as_str(),
            self.host
        );
        if self.port != self.scheme.default_port() {
            text.push_str(&format!(":{}", self.port));
        }
        text.push_str(self.path.text());
        if !self.methods.is_empty() {
            text.push_str(" methods=");
            text.push_str(&self.methods.join(","));
        }
        if let Some(s) = &self.secret {
            text.push_str(&format!(" secret={} header={}", s.name, s.header));
        }
        if let Some(l) = &self.lease {
            text.push_str(&format!(" lease={} header={}", l.name, l.header));
        }
        if let Some(cap) = self.cap {
            text.push_str(&format!(" cap={cap}"));
        }
        if let Some(wait) = self.wait {
            text.push_str(&format!(" wait={wait}"));
        }
        if let Some(body) = self.body {
            text.push_str(&format!(" body={body}"));
        }
        text
    }

    /// Whether this rule lets `asked` through: its requester, scheme, host, port and (if the rule
    /// names any) method, and a [`safe_path`] that is the rule's or under it. A tunnel rule lets no
    /// request through: see [`tunnels`](Self::tunnels).
    pub fn matches(&self, asked: &Asked<'_>) -> bool {
        let path = asked
            .path_and_query
            .split_once('?')
            .map_or(asked.path_and_query, |(p, _)| p);
        self.scheme != Scheme::Tunnel
            && self.from == asked.requester
            && self.scheme == asked.scheme
            && self.host == asked.host
            && self.port == asked.port
            && (self.methods.is_empty() || self.methods.iter().any(|m| m == asked.method))
            && safe_path(path)
            && match &self.path {
                PathRule::Exact(p) => path == p,
                PathRule::Under(p) => path.starts_with(p.as_str()),
            }
    }

    /// Whether this is a tunnel rule that lets `requester` open a tunnel to `host` and `port`
    /// (decision 0091): its requester, and its host (in lower case; an IPv6 address in brackets)
    /// and port exactly, as a `CONNECT`'s authority names them.
    pub fn tunnels(&self, requester: Requester, host: &str, port: u16) -> bool {
        self.scheme == Scheme::Tunnel
            && self.from == requester
            && self.host == host
            && self.port == port
    }

    /// Who may ask.
    pub fn requester(&self) -> Requester {
        self.from
    }

    /// The secret it puts on, if any.
    pub fn secret(&self) -> Option<&SecretUse> {
        self.secret.as_ref()
    }

    /// The lease it puts on, if any (never with a secret).
    pub fn lease(&self) -> Option<&LeaseUse> {
        self.lease.as_ref()
    }

    /// The field its secret or its lease fills, if it names either: the field a device's own value
    /// of is dropped ([`keep_field`](crate::keep_field)).
    pub fn filled(&self) -> Option<&str> {
        self.secret
            .as_ref()
            .map(SecretUse::header)
            .or_else(|| self.lease.as_ref().map(LeaseUse::header))
    }

    /// Its cap, requests an hour, if it has one.
    pub fn cap(&self) -> Option<u32> {
        self.cap
    }

    /// Its scheme.
    pub fn scheme(&self) -> Scheme {
        self.scheme
    }

    /// Its host, in lower case.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Its port.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The paths it names; a tunnel names none (`Exact("")`).
    pub fn path(&self) -> &PathRule {
        &self.path
    }

    /// The methods it names; none: any.
    pub fn methods(&self) -> &[String] {
        &self.methods
    }

    /// How long the node waits for an answer under it, from the end of the request, in ms: its
    /// `wait`, or [`DEFAULT_WAIT`].
    pub fn wait_ms(&self) -> u64 {
        u64::from(self.wait.unwrap_or(DEFAULT_WAIT)).saturating_mul(1_000)
    }

    /// The largest request body it lets through, in bytes: its `body`, or [`DEFAULT_BODY`].
    pub fn body_bytes(&self) -> u32 {
        self.body.unwrap_or(DEFAULT_BODY).saturating_mul(1_024)
    }
}

/// The field by which the node tells its edge device how long it waits for an answer, in ms,
/// when a rule's wait is not the default (decision 0075, section 3).
pub const WAIT_FIELD: &str = "bramble-wait";

/// The value of [`WAIT_FIELD`]: whole milliseconds, decimal.
pub fn ask_wait(ms: u64) -> String {
    ms.to_string()
}

/// The milliseconds a [`WAIT_FIELD`]'s value says, if it is from 1 ms to the longest wait a rule
/// may name, decimal with no leading zero.
pub fn asked_wait(value: &[u8]) -> Option<u64> {
    let text = core::str::from_utf8(value).ok()?;
    let ms = text.parse::<u64>().ok()?;
    let most = u64::from(MAX_WAIT).saturating_mul(1_000);
    ((1..=most).contains(&ms) && ms.to_string() == text).then_some(ms)
}

/// The field by which the node tells its edge device which tunnel a rule let a `CONNECT` open
/// (decision 0091): `<host>:<port>`, as the rule names them. The edge opens none without it, and
/// none to another host or port than the `CONNECT`'s.
pub const TUNNEL_FIELD: &str = "bramble-tunnel";

/// The value of [`TUNNEL_FIELD`] for a tunnel rule: its host and port, `host:port`.
pub fn ask_tunnel(rule: &Rule) -> Option<String> {
    (rule.scheme == Scheme::Tunnel).then(|| format!("{}:{}", rule.host, rule.port))
}

/// The host and port a [`TUNNEL_FIELD`]'s value names, if it is one: written as a tunnel rule
/// writes them (a host in lower case or an address, an IPv6 address in brackets; the port with
/// no leading zero).
pub fn asked_tunnel(value: &[u8]) -> Option<(String, u16)> {
    let text = core::str::from_utf8(value).ok()?;
    let (_, host, port, _) = tunnel_destination(text).ok()?;
    (format!("{host}:{port}") == text).then_some((host, port))
}

/// A rule's fields after `out-rule <version> `, as version `version` reads them.
fn parse(version: u8, fields: &str) -> Result<Rule, RuleError> {
    let mut seen = 0;
    let (mut from, mut to, mut methods, mut name, mut header, mut cap) =
        (None, None, Vec::new(), None, None, None);
    let (mut lease, mut wait, mut body) = (None, None, None);
    let words = (!fields.is_empty()).then(|| fields.split(' '));
    for word in words.into_iter().flatten() {
        let Some((key, value)) = word.split_once('=') else {
            return refuse("rule", "fields `key=value`, one space between");
        };
        let Some(at) = FIELDS.iter().position(|(f, _)| *f == key) else {
            return refuse(
                "rule",
                "a field of from, to, methods, secret, lease, header, cap, wait, body",
            );
        };
        let (field, since) = FIELDS.get(at).copied().unwrap_or(("rule", 1));
        if since > version {
            return refuse(
                "version",
                if since == 2 {
                    "wait and body are fields of `out-rule 2`"
                } else {
                    "lease is a field of `out-rule 3`"
                },
            );
        }
        if at < seen {
            return refuse(
                field,
                "once, in the order from, to, methods, secret, lease, header, cap, wait, body",
            );
        }
        seen = at + 1;
        match key {
            "from" => from = Some(requester(value, version)?),
            "to" => to = Some(destination(value)?),
            "methods" => methods = method_list(value)?,
            "secret" if valid_name(value) => name = Some(value),
            "secret" => {
                return refuse(
                    "secret",
                    "a name of a-z, 0-9 and -, a letter first, at most 32, no - last",
                );
            }
            "lease" if name.is_some() => {
                return refuse("lease", "a rule names a secret or a lease, not both");
            }
            "lease" if valid_name(value) => lease = Some(value),
            "lease" => {
                return refuse(
                    "lease",
                    "a name of a-z, 0-9 and -, a letter first, at most 32, no - last",
                );
            }
            "header" if valid_header(value) => header = Some(value),
            "header" => {
                return refuse(
                    "header",
                    "a field name in lower case, not one of a connection's, not cookie, not bramble-*",
                );
            }
            "cap" => cap = Some(cap_value(value)?),
            "wait" => {
                wait = Some(bounded(
                    value,
                    (MAX_WAIT, DEFAULT_WAIT),
                    "wait",
                    "seconds from 1 to 600, no leading zero, not 30 (the default, never written)",
                )?);
            }
            _ => {
                body = Some(bounded(
                    value,
                    (MAX_BODY, DEFAULT_BODY),
                    "body",
                    "KiB from 1 to 1024, no leading zero, not 64 (the default, never written)",
                )?);
            }
        }
    }
    let Some(from) = from else {
        return refuse(
            "from",
            "needed: the requesting device's address, or app:<name>",
        );
    };
    let Some((scheme, host, port, path)) = to else {
        return refuse("to", "needed: the URL it may ask for");
    };
    if scheme == Scheme::Tunnel {
        // A tunnel carries bytes the box cannot read (decision 0091): its host, port and cap alone.
        let carried = "a tunnel carries bytes the box cannot read: only from, to and cap";
        if version < 4 {
            return refuse("version", "`tunnel://` is written in `out-rule 4`");
        }
        if matches!(from, Requester::App(_)) {
            return refuse("from", "a tunnel is a device's alone: its address");
        }
        if !methods.is_empty() {
            return refuse("methods", carried);
        }
        if name.is_some() {
            return refuse("secret", carried);
        }
        if lease.is_some() {
            return refuse("lease", carried);
        }
        if header.is_some() {
            return refuse("header", carried);
        }
        if wait.is_some() {
            return refuse("wait", carried);
        }
        if body.is_some() {
            return refuse("body", carried);
        }
        if cap.is_none() {
            return refuse("cap", "needed with a tunnel");
        }
    }
    let (secret, lease) = match (name, lease, header) {
        (Some(n), None, Some(h)) => (SecretUse::new(n, h), None),
        (None, Some(l), Some(h)) => (None, LeaseUse::new(l, h)),
        (None, None, None) => (None, None),
        (Some(_), None, None) => return refuse("header", "needed with a secret"),
        (None, Some(_), None) => return refuse("header", "needed with a lease"),
        (None, None, Some(_)) => return refuse("secret", "needed with a header"),
        (Some(_), Some(_), _) => {
            return refuse("lease", "a rule names a secret or a lease, not both");
        }
    };
    // A lease is held to a secret's conditions.
    let held = if lease.is_some() {
        Some(("https, with a lease", "needed with a lease"))
    } else if secret.is_some() {
        Some(("https, with a secret", "needed with a secret"))
    } else {
        None
    };
    if let Some((https, needed)) = held {
        if scheme != Scheme::Https {
            return refuse("to", https);
        }
        if methods.is_empty() {
            return refuse("methods", needed);
        }
        if cap.is_none() {
            return refuse("cap", needed);
        }
    }
    Ok(Rule {
        from,
        scheme,
        host,
        port,
        path,
        methods,
        secret,
        lease,
        cap,
        wait,
        body,
    })
}

/// A whole number from 1 to `max`, no leading zero, that is not `default` (never written).
fn bounded(
    value: &str,
    (max, default): (u32, u32),
    field: &'static str,
    why: &'static str,
) -> Result<u32, RuleError> {
    match value.parse::<u32>() {
        Ok(n) if (1..=max).contains(&n) && n != default && n.to_string() == value => Ok(n),
        _ => refuse(field, why),
    }
}

fn requester(value: &str, version: u8) -> Result<Requester, RuleError> {
    if let Some(name) = value.strip_prefix("app:") {
        if version == 1 {
            return refuse("version", "`from=app:` is written in `out-rule 2`");
        }
        return match AppName::new(name) {
            Some(n) => Ok(Requester::App(n)),
            None => refuse(
                "from",
                "app:<name>, a Deployment's name: 1 to 63 of a-z, 0-9 and -, a letter or digit at each end",
            ),
        };
    }
    match value.parse::<Ipv4Addr>() {
        Ok(a) if a.is_link_local() && a.to_string() == value => Ok(Requester::Device(a)),
        _ => refuse(
            "from",
            "a device's address on the system segment, in 169.254.0.0/16, like 169.254.1.2, or app:<name>",
        ),
    }
}

type Destination = (Scheme, String, u16, PathRule);

fn destination(value: &str) -> Result<Destination, RuleError> {
    let (scheme, rest) = if let Some(rest) = value.strip_prefix("https://") {
        (Scheme::Https, rest)
    } else if let Some(rest) = value.strip_prefix("http://") {
        (Scheme::Http, rest)
    } else if let Some(rest) = value.strip_prefix("tunnel://") {
        return tunnel_destination(rest);
    } else {
        return refuse(
            "to",
            "https:// or http://, then a host and a path; or tunnel://, a host and a port",
        );
    };
    let Some(slash) = rest.find('/') else {
        return refuse("to", "a path after the host, at least /");
    };
    let (authority, path) = rest.split_at(slash);
    let (host, port) = authority_parts(authority)?;
    let port = match port {
        None => scheme.default_port(),
        Some(p) => {
            let n = match p.parse::<u16>() {
                Ok(n) if n != 0 && n.to_string() == p => n,
                _ => return refuse("to", "a port from 1 to 65535, no leading zero"),
            };
            if n == scheme.default_port() {
                return refuse("to", "the scheme's default port is not written");
            }
            n
        }
    };
    if !rule_path(path) {
        return refuse(
            "to",
            "a path of /-separated segments of letters, digits and -._~!$&'()*+,;=:@, no %, no . or .. and no empty segment but a last one",
        );
    }
    let path = if path.ends_with('/') {
        PathRule::Under(path.to_owned())
    } else {
        PathRule::Exact(path.to_owned())
    };
    Ok((scheme, host, port, path))
}

/// `tunnel://`'s rest: a host and a port, always written, and nothing after.
fn tunnel_destination(authority: &str) -> Result<Destination, RuleError> {
    let why =
        "tunnel://<host>:<port>: a host, a port from 1 to 65535 with no leading zero, no path";
    let (host, port) = authority_parts(authority)?;
    let port = match port.map(|p| (p, p.parse::<u16>())) {
        Some((p, Ok(n))) if n != 0 && n.to_string() == p => n,
        _ => return refuse("to", why),
    };
    Ok((Scheme::Tunnel, host, port, PathRule::Exact(String::new())))
}

fn authority_parts(authority: &str) -> Result<(String, Option<&str>), RuleError> {
    if let Some(inner) = authority.strip_prefix('[') {
        let Some((v6, after)) = inner.split_once(']') else {
            return refuse("to", "an IPv6 address in brackets");
        };
        let port = match after {
            "" => None,
            p => match p.strip_prefix(':') {
                Some(p) => Some(p),
                None => return refuse("to", "a port after `:`"),
            },
        };
        return match v6.parse::<Ipv6Addr>() {
            Ok(a) if a.to_string() == v6 => Ok((format!("[{v6}]"), port)),
            _ => refuse("to", "an IPv6 address as RFC 5952 writes it, in brackets"),
        };
    }
    let (host, port) = match authority.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    if let Ok(a) = host.parse::<Ipv4Addr>() {
        if a.to_string() == host {
            return Ok((host.to_owned(), port));
        }
        return refuse("to", "an IPv4 address as written plainly");
    }
    if host_name(host) {
        Ok((host.to_owned(), port))
    } else {
        refuse(
            "to",
            "a host name in lower case: labels of a-z, 0-9 and -, a letter in it",
        )
    }
}

/// A DNS name in lower case: labels of 1 to 63 of `a`-`z`, `0`-`9` and `-`, no `-` at a label's
/// ends, at most 253 bytes, a letter somewhere (so that it is no address).
fn host_name(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.bytes().any(|b| b.is_ascii_lowercase())
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

/// A path a rule may name: `/`, then segments of unreserved and sub-delimiting characters, `:` and
/// `@`; no `%`; no `.` or `..` segment; no empty segment but a last one.
fn rule_path(path: &str) -> bool {
    path.starts_with('/')
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/".contains(&b))
        && safe_path(path)
}

/// Whether a request's path (its query taken off) is one a rule can be sure of: it begins with
/// `/`, holds no `%` and no `\`, and has no `.` or `..` segment and no empty segment but a last
/// one. A path that fails this matches no out rule: a server could read it as another path.
pub fn safe_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix('/') else {
        return false;
    };
    if path.contains('%') || path.contains('\\') {
        return false;
    }
    let segments: Vec<&str> = rest.split('/').collect();
    let last = segments.len().saturating_sub(1);
    segments
        .iter()
        .enumerate()
        .all(|(i, s)| *s != "." && *s != ".." && (!s.is_empty() || i == last))
}

fn method_list(value: &str) -> Result<Vec<String>, RuleError> {
    let mut methods: Vec<String> = Vec::new();
    for m in value.split(',') {
        let token = !m.is_empty() && m.len() <= 16 && m.bytes().all(|b| b.is_ascii_uppercase());
        if !token {
            return refuse(
                "methods",
                "upper-case methods, comma-separated, like GET,POST",
            );
        }
        if methods.last().is_some_and(|last| last.as_str() >= m) {
            return refuse("methods", "in ascending order, each once");
        }
        methods.push(m.to_owned());
    }
    if methods.len() > MAX_METHODS {
        return refuse("methods", "at most 8");
    }
    Ok(methods)
}

fn cap_value(value: &str) -> Result<u32, RuleError> {
    match value.parse::<u32>() {
        Ok(n) if (1..=MAX_CAP).contains(&n) && n.to_string() == value => Ok(n),
        _ => refuse("cap", "requests an hour, from 1 to 10000, no leading zero"),
    }
}

/// The requests a rule with a cap let through in the last hour: the times of at most `cap` of
/// them, oldest first. In memory only (decision 0074, section 6).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Count {
    times: VecDeque<u64>,
}

impl Count {
    /// One more request at `now_ms`, if fewer than `cap` were let through in the hour before it;
    /// otherwise `Err` with how many milliseconds until one more may go.
    pub fn take(&mut self, cap: u32, now_ms: u64) -> Result<(), u64> {
        while let Some(&t) = self.times.front() {
            if now_ms.saturating_sub(t) >= HOUR_MS {
                self.times.pop_front();
            } else {
                break;
            }
        }
        let cap = usize::try_from(cap).unwrap_or(usize::MAX);
        if self.times.len() >= cap {
            let oldest = self.times.front().copied().unwrap_or(now_ms);
            return Err(oldest.saturating_add(HOUR_MS).saturating_sub(now_ms).max(1));
        }
        self.times.push_back(now_ms);
        Ok(())
    }

    /// How many requests it holds now (those of the last hour as of the last take).
    pub fn held(&self) -> usize {
        self.times.len()
    }
}
