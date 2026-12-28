//! HTTP/1.1 and WebSocket as a forward proxy and its clients speak them, as bytes in and bytes
//! out: the one codec of the box's layer 7 way out (decision 0067, section 13), used by the
//! requesting device's adapter (`bramble-http-out`), the node's out side and the HTTP edge
//! device (`bramble-http-edge`).
//!
//! **A client** writes each request on a connection of its own as a standard forward-proxy
//! request (RFC 9112, section 3.2.2: the absolute form, `GET http://relay.example/info HTTP/1.1`,
//! also for an `https:` URL, whose scheme tells the proxy what to speak beyond it) with
//! [`request_head`], and reads its answer whole within [`bounds`] with [`answer`]. A WebSocket is
//! an absolute-form `GET` with `Upgrade: websocket` ([`upgrade_head`]; RFC 6455, section 4; the
//! target in its `http:` or `https:` form), after which the connection carries RFC 6455's frames:
//! the client's masked ([`message_frame`]), the server's read into whole messages by a
//! [`Receiver`].
//!
//! **A server** (the node's out side, the edge device) reads a request head with [`request`],
//! answers with [`answer_head`] or, for a WebSocket, [`switch_head`], writes its frames unmasked
//! ([`server`]) and reads the client's, masked, with [`Receiver::from_client`].
//!
//! **A router** (the node's layer 7 router, `bramble-localhost`) asks a request's [`Host`] which of
//! the names it takes it is for ([`Host::pick`]). One that passes a request on and reads nothing of
//! its body reads its head with [`request_to_relay`] and writes it on with [`Request::relayed`].
//!
//! Nothing here does I/O, reads a clock or draws randomness: the caller gives bytes, WebSocket
//! keys and masks. Untrusted bytes never panic; they give a [`Failure`], a [`Refusal`] or a
//! [`Fault`].

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

mod host;
mod server_side;
mod sha1;

pub use host::{Ending, Host, HostFault, Picked};
pub use server_side::{
    Refusal, Request, RequestTarget, answer_head, request, request_or_tunnel, request_to_relay,
    request_upto, request_within, server, switch_head,
};

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::net::SocketAddr;

/// The bounds this client holds to, the same as its proxy's (decision 0067, section 13.4).
pub mod bounds {
    /// The largest head of a request or an answer, in bytes.
    pub const HEAD: usize = 8 * 1024;
    /// The most fields in a head.
    pub const FIELDS: usize = 64;
    /// The largest body of a request.
    pub const REQUEST_BODY: usize = 64 * 1024;
    /// The largest body of a request an out rule may let through (decision 0075, `body=1024`):
    /// read only where the node's traffic alone arrives (its out side, under a rule that says so;
    /// the HTTP edge device; the edge's client), never by default.
    pub const LARGE_BODY: usize = 1024 * 1024;
    /// The largest body of an answer, read whole.
    pub const ANSWER_BODY: usize = 1024 * 1024;
    /// The largest WebSocket message, either way.
    pub const MESSAGE: usize = 64 * 1024;
    /// The longest chunk-size line of a chunked answer.
    pub const CHUNK_LINE: usize = 64;
}

/// Why a request or a WebSocket failed, in this client's words.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Failure {
    /// The URL is not `scheme://authority/path` with a scheme this client carries.
    BadUrl,
    /// The method is not a token, or is one this client does not carry (`CONNECT`).
    BadMethod,
    /// A field's name is not a token, or its value holds CR, LF or NUL.
    BadField(String),
    /// A field this client writes itself or that belongs to one connection (`Host`,
    /// `Content-Length`, `Connection`, ...).
    ForbiddenField(String),
    /// A WebSocket subprotocol that is not a token.
    BadProtocol,
    /// The request's head is past [`bounds::HEAD`] or [`bounds::FIELDS`].
    HeadTooLarge,
    /// The request's body is past [`bounds::REQUEST_BODY`].
    BodyTooLarge,
    /// The proxy's address is not `address:port`.
    BadProxy,
    /// The answer is not HTTP/1.1 as RFC 9112 writes it.
    Malformed(&'static str),
    /// The answer's head is past [`bounds::HEAD`] or [`bounds::FIELDS`].
    AnswerHeadTooLarge,
    /// The answer's body is past [`bounds::ANSWER_BODY`].
    AnswerBodyTooLarge,
    /// The answer uses a transfer coding other than `chunked`.
    TransferCoding,
    /// The connection ended before the answer was whole.
    CutShort,
    /// The upgrade was answered with this status, not `101`.
    Refused(u16),
    /// A `101` answer that does not complete the WebSocket handshake.
    BadUpgrade(&'static str),
    /// A WebSocket message past [`bounds::MESSAGE`].
    MessageTooLarge,
}

/// A request's scheme, as the proxy is to speak it beyond itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Scheme {
    /// `http:` (or `ws:` for a WebSocket).
    Http,
    /// `https:` (or `wss:`).
    Https,
}

impl Scheme {
    /// Its name: `http` or `https`.
    pub fn as_str(self) -> &'static str {
        match self {
            Scheme::Http => "http",
            Scheme::Https => "https",
        }
    }
}

/// Where a request goes: what the absolute form is made of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// The scheme.
    pub scheme: Scheme,
    /// `host` or `host:port`, an IPv6 address in brackets; no user information.
    pub authority: String,
    /// The path from its `/`, with the query if any; never a fragment.
    pub path_and_query: String,
}

impl Target {
    /// A target from its parts, checked: an authority of host characters, a path of URL
    /// characters (an empty path is `/`).
    pub fn new(scheme: Scheme, authority: &str, path_and_query: &str) -> Result<Target, Failure> {
        let path = if path_and_query.is_empty() {
            "/"
        } else {
            path_and_query
        };
        if !valid_authority(authority)
            || !path.starts_with('/')
            || !path.bytes().all(|b| b.is_ascii_graphic() && b != b'#')
        {
            return Err(Failure::BadUrl);
        }
        Ok(Target {
            scheme,
            authority: authority.to_owned(),
            path_and_query: path.to_owned(),
        })
    }

    /// An `http:` or `https:` URL.
    pub fn parse(url: &str) -> Result<Target, Failure> {
        Target::parse_with(url, "http://", "https://")
    }

    /// A `ws:` or `wss:` URL, as the `http:` or `https:` target its handshake is sent to.
    pub fn parse_websocket(url: &str) -> Result<Target, Failure> {
        Target::parse_with(url, "ws://", "wss://")
    }

    fn parse_with(url: &str, plain: &str, secure: &str) -> Result<Target, Failure> {
        let (scheme, rest) = if let Some(r) = strip_prefix_ignore_case(url, plain) {
            (Scheme::Http, r)
        } else if let Some(r) = strip_prefix_ignore_case(url, secure) {
            (Scheme::Https, r)
        } else {
            return Err(Failure::BadUrl);
        };
        let rest = rest.split('#').next().unwrap_or_default();
        let at = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, path) = rest.split_at(at);
        let path = if path.starts_with('?') {
            format!("/{path}")
        } else {
            path.to_owned()
        };
        Target::new(scheme, authority, &path)
    }

    /// The host, as the authority writes it (an IPv6 address in its brackets), in lower case.
    pub fn host(&self) -> String {
        let host = if self.authority.starts_with('[') {
            match self.authority.find(']') {
                Some(end) => self.authority.get(..=end).unwrap_or_default(),
                None => &self.authority,
            }
        } else {
            match self.authority.rsplit_once(':') {
                Some((h, _)) => h,
                None => &self.authority,
            }
        };
        host.to_ascii_lowercase()
    }

    /// The port: the authority's, or the scheme's own (80, 443).
    pub fn port(&self) -> u16 {
        let after = if self.authority.starts_with('[') {
            self.authority
                .split_once(']')
                .and_then(|(_, rest)| rest.strip_prefix(':'))
        } else {
            self.authority.rsplit_once(':').map(|(_, p)| p)
        };
        match after.and_then(|p| p.parse().ok()) {
            Some(p) => p,
            None => match self.scheme {
                Scheme::Http => 80,
                Scheme::Https => 443,
            },
        }
    }

    /// The absolute form: `scheme://authority/path?query`.
    pub fn absolute(&self) -> String {
        format!(
            "{}://{}{}",
            self.scheme.as_str(),
            self.authority,
            self.path_and_query
        )
    }

    /// The request target in `form`: [`Target::absolute`], or the path and query.
    pub fn in_form(&self, form: Form) -> String {
        match form {
            Form::Absolute => self.absolute(),
            Form::Origin => self.path_and_query.clone(),
        }
    }
}

fn strip_prefix_ignore_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        s.get(prefix.len()..)
    } else {
        None
    }
}

fn valid_authority(a: &str) -> bool {
    if a.is_empty() || a.contains('@') {
        return false;
    }
    let (host, port) = if let Some(rest) = a.strip_prefix('[') {
        let Some((v6, after)) = rest.split_once(']') else {
            return false;
        };
        if v6.parse::<core::net::Ipv6Addr>().is_err() {
            return false;
        }
        match after {
            "" => ("x", None),
            p => match p.strip_prefix(':') {
                Some(p) => ("x", Some(p)),
                None => return false,
            },
        }
    } else {
        match a.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (a, None),
        }
    };
    let host_ok = !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'));
    let port_ok = port.is_none_or(|p| !p.is_empty() && p.len() <= 5 && p.parse::<u16>().is_ok());
    host_ok && port_ok
}

/// The proxy's address, from its setting: `192.0.2.1:3128` or `[2001:db8::1]:3128`.
pub fn proxy_address(setting: &str) -> Result<SocketAddr, Failure> {
    setting.trim().parse().map_err(|_| Failure::BadProxy)
}

/// Whether `s` is an HTTP token (RFC 9110, section 5.6.2).
fn is_token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

/// Whether `name` may be given as a field name (RFC 9110's token).
pub fn valid_field_name(name: &str) -> bool {
    is_token(name)
}

/// Whether `value` may be given as a field value: no CR, LF or NUL.
pub fn valid_field_value(value: &[u8]) -> bool {
    !value.iter().any(|b| matches!(b, b'\r' | b'\n' | 0))
}

/// Fields that this client writes itself, or that belong to one connection, and so are not
/// taken from a caller.
const OWN_FIELDS: [&str; 10] = [
    "host",
    "content-length",
    "transfer-encoding",
    "connection",
    "keep-alive",
    "proxy-connection",
    "te",
    "trailer",
    "upgrade",
    "expect",
];

fn check_fields(fields: &[(String, Vec<u8>)], websocket: bool) -> Result<(), Failure> {
    for (name, value) in fields {
        if !valid_field_name(name) || !valid_field_value(value) {
            return Err(Failure::BadField(name.clone()));
        }
        let lower = name.to_ascii_lowercase();
        if OWN_FIELDS.contains(&lower.as_str())
            || (websocket && lower.starts_with("sec-websocket-"))
        {
            return Err(Failure::ForbiddenField(name.clone()));
        }
    }
    Ok(())
}

/// Ends a head built in `out`, held to the bounds.
fn end_head(mut out: Vec<u8>, fields: usize) -> Result<Vec<u8>, Failure> {
    out.extend_from_slice(b"\r\n");
    if out.len() > bounds::HEAD || fields > bounds::FIELDS {
        return Err(Failure::HeadTooLarge);
    }
    Ok(out)
}

fn push_field(out: &mut Vec<u8>, name: &str, value: &[u8]) {
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(b": ");
    out.extend_from_slice(value);
    out.extend_from_slice(b"\r\n");
}

/// How a request names its target on its first line (RFC 9112, section 3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Form {
    /// `GET http://relay.example/info`: to a forward proxy.
    Absolute,
    /// `GET /info`: to the server itself, its authority in `Host`.
    Origin,
}

/// The head of a request to the proxy, in absolute form, closing its connection after the
/// answer. `body` is the length of the body that follows it; a body is framed by
/// `Content-Length`, which is also written (as 0) for `POST`, `PUT` and `PATCH`.
pub fn request_head(
    method: &str,
    target: &Target,
    fields: &[(String, Vec<u8>)],
    body: usize,
) -> Result<Vec<u8>, Failure> {
    request_head_as(Form::Absolute, method, target, fields, body)
}

/// The head of a WebSocket's opening handshake to the proxy (RFC 6455, section 4.1), in
/// absolute form, with the caller's 16 random bytes as its key.
pub fn upgrade_head(
    target: &Target,
    fields: &[(String, Vec<u8>)],
    protocols: &[String],
    key: &[u8; 16],
) -> Result<Vec<u8>, Failure> {
    upgrade_head_as(Form::Absolute, target, fields, protocols, key)
}

/// [`request_head`] in either form: the origin form for a request made to the server itself.
pub fn request_head_as(
    form: Form,
    method: &str,
    target: &Target,
    fields: &[(String, Vec<u8>)],
    body: usize,
) -> Result<Vec<u8>, Failure> {
    request_head_within(form, method, target, fields, body, bounds::REQUEST_BODY)
}

/// [`request_head_as`] held to a body bound of the caller's, `max` (at most
/// [`bounds::LARGE_BODY`]): for a request whose rule lets a larger body through (decision 0075).
pub fn request_head_within(
    form: Form,
    method: &str,
    target: &Target,
    fields: &[(String, Vec<u8>)],
    body: usize,
    max: usize,
) -> Result<Vec<u8>, Failure> {
    if !is_token(method) || method.eq_ignore_ascii_case("CONNECT") {
        return Err(Failure::BadMethod);
    }
    check_fields(fields, false)?;
    if body > max.min(bounds::LARGE_BODY) {
        return Err(Failure::BodyTooLarge);
    }
    let mut out = format!("{method} {} HTTP/1.1\r\n", target.in_form(form)).into_bytes();
    push_field(&mut out, "Host", target.authority.as_bytes());
    for (name, value) in fields {
        push_field(&mut out, name, value);
    }
    let mut count = fields.len() + 2;
    if body > 0 || matches!(method, "POST" | "PUT" | "PATCH") {
        push_field(&mut out, "Content-Length", body.to_string().as_bytes());
        count += 1;
    }
    push_field(&mut out, "Connection", b"close");
    end_head(out, count)
}

/// [`upgrade_head`] in either form: the origin form for a handshake with the server itself.
pub fn upgrade_head_as(
    form: Form,
    target: &Target,
    fields: &[(String, Vec<u8>)],
    protocols: &[String],
    key: &[u8; 16],
) -> Result<Vec<u8>, Failure> {
    check_fields(fields, true)?;
    if protocols.iter().any(|p| !is_token(p)) {
        return Err(Failure::BadProtocol);
    }
    let mut out = format!("GET {} HTTP/1.1\r\n", target.in_form(form)).into_bytes();
    push_field(&mut out, "Host", target.authority.as_bytes());
    push_field(&mut out, "Upgrade", b"websocket");
    push_field(&mut out, "Connection", b"Upgrade");
    push_field(&mut out, "Sec-WebSocket-Version", b"13");
    push_field(&mut out, "Sec-WebSocket-Key", base64(key).as_bytes());
    let mut count = fields.len() + 5;
    if !protocols.is_empty() {
        push_field(
            &mut out,
            "Sec-WebSocket-Protocol",
            protocols.join(", ").as_bytes(),
        );
        count += 1;
    }
    for (name, value) in fields {
        push_field(&mut out, name, value);
    }
    end_head(out, count)
}

/// An answer, read whole.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// Its status.
    pub status: u16,
    /// Its fields, in order, names as sent.
    pub fields: Vec<(String, Vec<u8>)>,
    /// Its body, unframed.
    pub body: Vec<u8>,
}

impl Answer {
    /// The values of a field, by name in any case.
    pub fn values<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a [u8]> + 'a {
        self.fields
            .iter()
            .filter(move |(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_slice())
    }

    /// The first value of a field, as text.
    pub fn text(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .and_then(|(_, v)| core::str::from_utf8(v).ok())
    }
}

/// What a request was, for reading its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Asked {
    /// A request whose answer has a body by its framing.
    Request,
    /// A `HEAD` request: no answer has a body.
    Head,
    /// A WebSocket's upgrade: a `101` answer ends at its head; what follows is frames.
    Upgrade,
    /// A `CONNECT` (decision 0091): a `2xx` answer ends at its head; what follows is the tunnel's
    /// bytes. Any other answer is read as a request's.
    Tunnel,
}

/// Reads the answer at the start of `buf`. `ended`: the connection is closed, so nothing more
/// comes. `Ok(None)` while more is needed; once whole, the answer and how many bytes of `buf` it
/// took (after an upgrade, the rest is the server's first frames).
pub fn answer(buf: &[u8], ended: bool, asked: Asked) -> Result<Option<(Answer, usize)>, Failure> {
    let mut at = 0;
    loop {
        let rest = buf.get(at..).unwrap_or_default();
        let Some(end) = find(rest, b"\r\n\r\n") else {
            if rest.len() > bounds::HEAD {
                return Err(Failure::AnswerHeadTooLarge);
            }
            return if ended {
                Err(Failure::CutShort)
            } else {
                Ok(None)
            };
        };
        if end + 4 > bounds::HEAD {
            return Err(Failure::AnswerHeadTooLarge);
        }
        // The head with every line's CRLF but the last's LF: each line then ends with CR.
        let head = rest.get(..end + 1).unwrap_or_default();
        let (status, fields) = parse_head(head)?;
        at += end + 4;
        let answer = Answer {
            status,
            fields,
            body: Vec::new(),
        };
        if status == 101 {
            return if asked == Asked::Upgrade {
                Ok(Some((answer, at)))
            } else {
                Err(Failure::Malformed("a switch of protocols not asked for"))
            };
        }
        if (100..200).contains(&status) {
            // An interim answer (RFC 9110, section 15.2): the final one follows.
            continue;
        }
        let body = buf.get(at..).unwrap_or_default();
        return read_body(answer, body, at, ended, asked);
    }
}

fn read_body(
    mut answer: Answer,
    body: &[u8],
    at: usize,
    ended: bool,
    asked: Asked,
) -> Result<Option<(Answer, usize)>, Failure> {
    let tunnel = asked == Asked::Tunnel && (200..300).contains(&answer.status);
    if asked == Asked::Head
        || matches!(answer.status, 204 | 304)
        || asked == Asked::Upgrade
        || tunnel
    {
        // A refused upgrade's body is not read: the connection is closed after it.
        return Ok(Some((answer, at)));
    }
    let coding = answer.text("transfer-encoding").map(str::trim);
    let length = content_length(&answer)?;
    match (coding, length) {
        (Some(_), Some(_)) => Err(Failure::Malformed(
            "both Transfer-Encoding and Content-Length",
        )),
        (Some(c), None) if c.eq_ignore_ascii_case("chunked") => match chunked(body, ended)? {
            Some((data, used)) => {
                answer.body = data;
                Ok(Some((answer, at + used)))
            }
            None => Ok(None),
        },
        (Some(_), None) => Err(Failure::TransferCoding),
        (None, Some(n)) => {
            if n > bounds::ANSWER_BODY as u64 {
                return Err(Failure::AnswerBodyTooLarge);
            }
            // At most a mebibyte: it fits a usize on every target.
            let n = usize::try_from(n).map_err(|_| Failure::AnswerBodyTooLarge)?;
            match body.get(..n) {
                Some(b) => {
                    answer.body = b.to_vec();
                    Ok(Some((answer, at + n)))
                }
                None if ended => Err(Failure::CutShort),
                None => Ok(None),
            }
        }
        (None, None) => {
            if body.len() > bounds::ANSWER_BODY {
                return Err(Failure::AnswerBodyTooLarge);
            }
            if ended {
                answer.body = body.to_vec();
                Ok(Some((answer, at + body.len())))
            } else {
                Ok(None)
            }
        }
    }
}

/// The `Content-Length` of an answer: digits only, every value the same.
fn content_length(answer: &Answer) -> Result<Option<u64>, Failure> {
    let mut found: Option<u64> = None;
    for v in answer.values("content-length") {
        for part in v.split(|b| *b == b',') {
            let part = trim(part);
            if part.is_empty() || part.len() > 19 || !part.iter().all(u8::is_ascii_digit) {
                return Err(Failure::Malformed("a bad Content-Length"));
            }
            let n = part.iter().fold(0u64, |n, d| n * 10 + u64::from(d - b'0'));
            if found.is_some_and(|f| f != n) {
                return Err(Failure::Malformed("two Content-Lengths"));
            }
            found = Some(n);
        }
    }
    Ok(found)
}

/// A chunked body at the start of `buf`: its data and how many bytes it took, trailers
/// included (and dropped).
fn chunked(buf: &[u8], ended: bool) -> Result<Option<(Vec<u8>, usize)>, Failure> {
    let more = |ended: bool| {
        if ended {
            Err(Failure::CutShort)
        } else {
            Ok(None)
        }
    };
    let mut data = Vec::new();
    let mut at = 0usize;
    loop {
        let rest = buf.get(at..).unwrap_or_default();
        let Some(nl) = find(rest, b"\r\n") else {
            if rest.len() > bounds::CHUNK_LINE {
                return Err(Failure::Malformed("a chunk-size line too long"));
            }
            return more(ended);
        };
        if nl > bounds::CHUNK_LINE {
            return Err(Failure::Malformed("a chunk-size line too long"));
        }
        let line = rest.get(..nl).unwrap_or_default();
        let digits = line.split(|b| *b == b';').next().unwrap_or_default();
        let digits = trim(digits);
        if digits.is_empty() || digits.len() > 8 || !digits.iter().all(u8::is_ascii_hexdigit) {
            return Err(Failure::Malformed("a bad chunk size"));
        }
        let size = digits.iter().fold(0usize, |n, d| {
            let v = match d {
                b'0'..=b'9' => d - b'0',
                b'a'..=b'f' => d - b'a' + 10,
                _ => d - b'A' + 10,
            };
            n * 16 + usize::from(v)
        });
        at += nl + 2;
        if size == 0 {
            // The trailer section, ended by an empty line; its fields are dropped.
            let rest = buf.get(at..).unwrap_or_default();
            if rest.starts_with(b"\r\n") {
                return Ok(Some((data, at + 2)));
            }
            return match find(rest, b"\r\n\r\n") {
                Some(e) if e + 4 <= bounds::HEAD => Ok(Some((data, at + e + 4))),
                Some(_) => Err(Failure::AnswerHeadTooLarge),
                None if rest.len() > bounds::HEAD => Err(Failure::AnswerHeadTooLarge),
                None => more(ended),
            };
        }
        if size > bounds::ANSWER_BODY.saturating_sub(data.len()) {
            return Err(Failure::AnswerBodyTooLarge);
        }
        let Some(chunk) = buf.get(at..at + size) else {
            return more(ended);
        };
        match buf.get(at + size..at + size + 2) {
            Some(b"\r\n") => {}
            Some(_) => return Err(Failure::Malformed("a chunk not ended by CRLF")),
            None => return more(ended),
        }
        data.extend_from_slice(chunk);
        at += size + 2;
    }
}

/// Fields in order: names as sent, values as bytes.
type FieldList = Vec<(String, Vec<u8>)>;

/// The status line and fields of a head (without its empty line).
fn parse_head(head: &[u8]) -> Result<(u16, FieldList), Failure> {
    let mut lines = head.split(|b| *b == b'\n');
    let first = lines.next().unwrap_or_default();
    let first = first.strip_suffix(b"\r").unwrap_or(first);
    let rest = first
        .strip_prefix(b"HTTP/1.1 ")
        .or_else(|| first.strip_prefix(b"HTTP/1.0 "))
        .ok_or(Failure::Malformed("not an HTTP/1.1 status line"))?;
    let code = rest.get(..3).unwrap_or_default();
    if code.len() != 3
        || !code.iter().all(u8::is_ascii_digit)
        || !matches!(rest.get(3), None | Some(b' '))
    {
        return Err(Failure::Malformed("a bad status code"));
    }
    let status = code.iter().fold(0u16, |n, d| n * 10 + u16::from(d - b'0'));
    if !(100..=599).contains(&status) {
        return Err(Failure::Malformed("a status out of range"));
    }
    let fields = parse_fields(lines).map_err(|e| match e {
        None => Failure::AnswerHeadTooLarge,
        Some(why) => Failure::Malformed(why),
    })?;
    Ok((status, fields))
}

/// The field lines of a head, each ending with CR (the head split at LF): names as sent, values
/// trimmed. `Err(None)`: more than [`bounds::FIELDS`]; `Err(Some(why))`: malformed.
fn parse_fields<'a>(
    lines: impl Iterator<Item = &'a [u8]>,
) -> Result<FieldList, Option<&'static str>> {
    let mut fields = Vec::new();
    for line in lines {
        let line = line
            .strip_suffix(b"\r")
            .ok_or(Some("a field line not ended by CRLF"))?;
        if line.first().is_some_and(|b| *b == b' ' || *b == b'\t') {
            return Err(Some("a folded field line"));
        }
        let colon = line
            .iter()
            .position(|b| *b == b':')
            .ok_or(Some("a field line without a colon"))?;
        let name = core::str::from_utf8(line.get(..colon).unwrap_or_default())
            .map_err(|_| Some("a field name that is not a token"))?;
        if !is_token(name) {
            return Err(Some("a field name that is not a token"));
        }
        let value = trim(line.get(colon + 1..).unwrap_or_default());
        if value.iter().any(|b| matches!(b, 0 | b'\r' | b'\n')) {
            return Err(Some("a NUL or CR in a field value"));
        }
        if fields.len() == bounds::FIELDS {
            return Err(None);
        }
        fields.push((name.to_owned(), value.to_vec()));
    }
    Ok(fields)
}

fn trim(mut s: &[u8]) -> &[u8] {
    while let [b' ' | b'\t', rest @ ..] = s {
        s = rest;
    }
    while let [rest @ .., b' ' | b'\t'] = s {
        s = rest;
    }
    s
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Standard base64 with padding (RFC 4648, section 4).
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk.first().copied().unwrap_or(0),
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for k in 0..4u32 {
            if k as usize <= chunk.len() {
                let i = (n >> (18 - 6 * k)) & 63;
                out.push(char::from(ALPHABET[i as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// What a server's `Sec-WebSocket-Accept` must be for `key` (RFC 6455, section 4.2.2).
pub fn accept_for(key: &[u8; 16]) -> String {
    accept_for_text(&base64(key))
}

/// What a server's `Sec-WebSocket-Accept` must be for a key as its request sent it, in base64.
pub fn accept_for_text(key: &str) -> String {
    let mut input = key.as_bytes().to_vec();
    input.extend_from_slice(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    base64(&sha1::digest(&input))
}

/// Checks a WebSocket's opening answer against what was asked (RFC 6455, section 4.2.2): the
/// subprotocol the server chose, if any. A status other than `101` is [`Failure::Refused`].
pub fn check_upgrade(
    answer: &Answer,
    key: &[u8; 16],
    protocols: &[String],
) -> Result<Option<String>, Failure> {
    check_switch(answer, &base64(key), protocols)
}

/// [`check_upgrade`] for a key as the request sent it, in base64: what a proxy checks that passed
/// its client's key on.
pub fn check_switch(
    answer: &Answer,
    key: &str,
    protocols: &[String],
) -> Result<Option<String>, Failure> {
    if answer.status != 101 {
        return Err(Failure::Refused(answer.status));
    }
    let has_token = |name: &str, token: &str| {
        answer.values(name).any(|v| {
            v.split(|b| *b == b',')
                .any(|t| trim(t).eq_ignore_ascii_case(token.as_bytes()))
        })
    };
    if !has_token("upgrade", "websocket") {
        return Err(Failure::BadUpgrade("no Upgrade: websocket"));
    }
    if !has_token("connection", "upgrade") {
        return Err(Failure::BadUpgrade("no Connection: Upgrade"));
    }
    if answer.text("sec-websocket-accept").map(str::trim) != Some(accept_for_text(key).as_str()) {
        return Err(Failure::BadUpgrade("a wrong Sec-WebSocket-Accept"));
    }
    if answer.values("sec-websocket-extensions").next().is_some() {
        return Err(Failure::BadUpgrade("an extension not asked for"));
    }
    match answer.text("sec-websocket-protocol").map(str::trim) {
        None => Ok(None),
        Some(p) if protocols.iter().any(|o| o == p) => Ok(Some(p.to_owned())),
        Some(_) => Err(Failure::BadUpgrade("a subprotocol not asked for")),
    }
}

/// One WebSocket message, whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// A text message.
    Text(String),
    /// A binary message.
    Binary(Vec<u8>),
}

const CONTINUATION: u8 = 0;
const TEXT: u8 = 1;
const BINARY: u8 = 2;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

/// A client's frame (RFC 6455, section 5.2): final, masked with `mask`.
fn frame(opcode: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    any_frame(opcode, payload, Some(mask))
}

/// A final frame, masked (a client's) or not (a server's).
pub(crate) fn any_frame(opcode: u8, payload: &[u8], mask: Option<[u8; 4]>) -> Vec<u8> {
    let bit = if mask.is_some() { 0x80 } else { 0 };
    let mut out = Vec::with_capacity(payload.len() + 14);
    out.push(0x80 | opcode);
    let n = payload.len();
    if n < 126 {
        // Below 126: one byte.
        out.push(bit | n as u8);
    } else if let Ok(n) = u16::try_from(n) {
        out.push(bit | 126);
        out.extend_from_slice(&n.to_be_bytes());
    } else {
        out.push(bit | 127);
        out.extend_from_slice(&(n as u64).to_be_bytes());
    }
    match mask {
        Some(mask) => {
            out.extend_from_slice(&mask);
            out.extend(payload.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m));
        }
        None => out.extend_from_slice(payload),
    }
    out
}

/// A message's opcode and payload, held to [`bounds::MESSAGE`].
pub(crate) fn message_parts(message: &Message) -> Result<(u8, &[u8]), Failure> {
    let (opcode, payload) = match message {
        Message::Text(t) => (TEXT, t.as_bytes()),
        Message::Binary(b) => (BINARY, b.as_slice()),
    };
    if payload.len() > bounds::MESSAGE {
        return Err(Failure::MessageTooLarge);
    }
    Ok((opcode, payload))
}

/// A close frame's payload: `code` and `reason`, cut to the 123 bytes a control frame holds, at a
/// character's edge.
pub(crate) fn close_payload(code: u16, reason: &str) -> Vec<u8> {
    let mut end = reason.len().min(123);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    let mut payload = code.to_be_bytes().to_vec();
    payload.extend_from_slice(reason.get(..end).unwrap_or_default().as_bytes());
    payload
}

/// The frame of a message from the client, masked with the caller's 4 random bytes.
pub fn message_frame(message: &Message, mask: [u8; 4]) -> Result<Vec<u8>, Failure> {
    let (opcode, payload) = message_parts(message)?;
    Ok(frame(opcode, payload, mask))
}

/// A close frame from the client with `code` and `reason` (cut to the 123 bytes a control frame
/// holds, at a character's edge).
pub fn close_frame(code: u16, reason: &str, mask: [u8; 4]) -> Vec<u8> {
    frame(CLOSE, &close_payload(code, reason), mask)
}

/// The answer to a server's ping, masked with `mask`.
pub fn pong_frame(payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    frame(PONG, payload, mask)
}

/// What came from the server, read whole.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Received {
    /// A message.
    Message(Message),
    /// A ping, to be answered by [`pong_frame`] with its payload.
    Ping(Vec<u8>),
    /// A pong.
    Pong,
    /// The server closed: its code (`None`: it gave none, 1005) and reason.
    Close(Option<u16>, String),
}

/// A breach of RFC 6455 by the server: the code to close with and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault {
    /// The close code: 1002 (protocol), 1007 (not UTF-8) or 1009 (too large).
    pub code: u16,
    /// Why, in words.
    pub why: &'static str,
}

const fn fault(code: u16, why: &'static str) -> Fault {
    Fault { code, why }
}

/// Reads one end's frames into whole messages: a server's (unmasked, [`Receiver::new`]) or a
/// client's (masked, [`Receiver::from_client`]).
#[derive(Debug, Default)]
pub struct Receiver {
    buf: Vec<u8>,
    partial: Option<(u8, Vec<u8>)>,
    /// It reads a client's frames, which must be masked; a server's must not be.
    client: bool,
}

impl Receiver {
    /// A receiver of a server's frames that already holds `bytes` (what followed the upgrade's
    /// answer).
    pub fn new(bytes: &[u8]) -> Receiver {
        Receiver {
            buf: bytes.to_vec(),
            partial: None,
            client: false,
        }
    }

    /// A receiver of a client's frames, as a server reads them (RFC 6455, section 5.1: each
    /// masked), that already holds `bytes` (what followed the upgrade's request).
    pub fn from_client(bytes: &[u8]) -> Receiver {
        Receiver {
            buf: bytes.to_vec(),
            partial: None,
            client: true,
        }
    }

    /// How many bytes it holds that are not yet read whole.
    pub fn buffered(&self) -> usize {
        self.buf.len()
    }

    /// Adds bytes read from the connection.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// The next thing whole, taken out of what was pushed; `Ok(None)` while more is needed.
    pub fn read(&mut self) -> Result<Option<Received>, Fault> {
        loop {
            let Some((fin, opcode, payload)) = self.frame()? else {
                return Ok(None);
            };
            match opcode {
                CLOSE => return close(&payload).map(Some),
                PING => return Ok(Some(Received::Ping(payload))),
                PONG => return Ok(Some(Received::Pong)),
                _ => {}
            }
            let (op, mut data) = match (opcode, self.partial.take()) {
                (CONTINUATION, Some(p)) => p,
                (CONTINUATION, None) => {
                    return Err(fault(1002, "a continuation with nothing to continue"));
                }
                (TEXT | BINARY, None) => (opcode, Vec::new()),
                (TEXT | BINARY, Some(_)) => {
                    return Err(fault(1002, "a message begun inside another"));
                }
                _ => return Err(fault(1002, "an unknown opcode")),
            };
            if data.len() + payload.len() > bounds::MESSAGE {
                return Err(fault(1009, "a message too large"));
            }
            data.extend_from_slice(&payload);
            if !fin {
                self.partial = Some((op, data));
                continue;
            }
            let message = if op == TEXT {
                Message::Text(
                    String::from_utf8(data).map_err(|_| fault(1007, "a text that is not UTF-8"))?,
                )
            } else {
                Message::Binary(data)
            };
            return Ok(Some(Received::Message(message)));
        }
    }

    /// One frame at the start of the buffer, taken out once whole.
    fn frame(&mut self) -> Result<Option<(bool, u8, Vec<u8>)>, Fault> {
        let (Some(&b0), Some(&b1)) = (self.buf.first(), self.buf.get(1)) else {
            return Ok(None);
        };
        if b0 & 0x70 != 0 {
            return Err(fault(1002, "a reserved bit set"));
        }
        let masked = b1 & 0x80 != 0;
        if masked && !self.client {
            return Err(fault(1002, "a masked frame from the server"));
        }
        if !masked && self.client {
            return Err(fault(1002, "an unmasked frame from the client"));
        }
        let fin = b0 & 0x80 != 0;
        let opcode = b0 & 0x0f;
        let (len, at) = match b1 & 0x7f {
            126 => match self.buf.get(2..4) {
                Some(&[a, b]) => (u64::from(u16::from_be_bytes([a, b])), 4),
                _ => return Ok(None),
            },
            127 => match self
                .buf
                .get(2..10)
                .and_then(|b| <[u8; 8]>::try_from(b).ok())
            {
                Some(b) => (u64::from_be_bytes(b), 10),
                None => return Ok(None),
            },
            n => (u64::from(n), 2),
        };
        if opcode >= 8 && (!fin || len > 125) {
            return Err(fault(1002, "a control frame fragmented or too long"));
        }
        if len > bounds::MESSAGE as u64 {
            return Err(fault(1009, "a frame too large"));
        }
        // At most bounds::MESSAGE: it fits.
        let len = len as usize;
        let (mask, at) = if masked {
            match self
                .buf
                .get(at..at + 4)
                .and_then(|b| <[u8; 4]>::try_from(b).ok())
            {
                Some(m) => (Some(m), at + 4),
                None => return Ok(None),
            }
        } else {
            (None, at)
        };
        let Some(payload) = self.buf.get(at..at + len) else {
            return Ok(None);
        };
        let payload = match mask {
            Some(m) => payload
                .iter()
                .zip(m.iter().cycle())
                .map(|(b, k)| b ^ k)
                .collect(),
            None => payload.to_vec(),
        };
        self.buf.drain(..at + len);
        Ok(Some((fin, opcode, payload)))
    }
}

fn close(payload: &[u8]) -> Result<Received, Fault> {
    match payload {
        [] => Ok(Received::Close(None, String::new())),
        [_] => Err(fault(1002, "a close frame of one byte")),
        [a, b, reason @ ..] => {
            let code = u16::from_be_bytes([*a, *b]);
            let valid = matches!(code, 1000..=1003 | 1007..=1011 | 3000..=4999);
            if !valid {
                return Err(fault(1002, "a close code that may not be sent"));
            }
            let reason = core::str::from_utf8(reason)
                .map_err(|_| fault(1007, "a close reason that is not UTF-8"))?;
            Ok(Received::Close(Some(code), reason.to_owned()))
        }
    }
}

#[cfg(test)]
mod tests;
