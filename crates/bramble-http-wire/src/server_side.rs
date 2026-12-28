//! The server's half: a request head read, an answer and a switch of protocols written, and the
//! server's frames. What the node's out side and the HTTP edge device speak to the device that
//! asks them.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{
    CLOSE, Failure, Message, PONG, Target, accept_for_text, any_frame, bounds, close_payload, find,
    is_token, message_parts, parse_fields, trim,
};

/// Why a request is not taken, as the status a server answers with and words for its journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// `400` (malformed, or a head past [`bounds::HEAD`] or [`bounds::FIELDS`]), `413` (a body
    /// past [`bounds::REQUEST_BODY`]) or `501` (`CONNECT`, a transfer coding).
    pub status: u16,
    /// Why, in words.
    pub why: &'static str,
}

const fn refuse(status: u16, why: &'static str) -> Refusal {
    Refusal { status, why }
}

/// Where a request is for.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RequestTarget {
    /// The absolute form, as a proxy's client sends it: `http://relay.example/info`.
    Absolute(Target),
    /// The origin form, a path from its `/` with its query: a request for the server itself.
    Origin(String),
    /// The authority form of a `CONNECT` (RFC 9110, section 9.3.6), read only by
    /// [`request_or_tunnel`]: a tunnel to this host (in lower case; an IPv6 address in brackets)
    /// and port.
    Tunnel {
        /// The host, in lower case.
        host: String,
        /// The port.
        port: u16,
    },
}

/// A request's head, as a server reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// The method, a token.
    pub method: String,
    /// Where it is for.
    pub target: RequestTarget,
    /// Its fields, in order, names as sent.
    pub fields: Vec<(String, Vec<u8>)>,
    /// The length of its body, by `Content-Length`; 0 without one.
    pub length: usize,
}

/// Fields that belong to one connection, or that the one who writes a request on writes itself:
/// never passed on.
const HOP_BY_HOP: [&str; 11] = [
    "host",
    "content-length",
    "transfer-encoding",
    "connection",
    "keep-alive",
    "proxy-connection",
    "proxy-authorization",
    "te",
    "trailer",
    "upgrade",
    "expect",
];

impl Request {
    /// The values of a field, by name in any case.
    pub fn values<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a [u8]> + 'a {
        self.fields
            .iter()
            .filter(move |(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_slice())
    }

    fn has_token(&self, name: &str, token: &str) -> bool {
        self.values(name).any(|v| {
            v.split(|b| *b == b',')
                .any(|t| trim(t).eq_ignore_ascii_case(token.as_bytes()))
        })
    }

    /// The key of a WebSocket's opening handshake (RFC 6455, section 4.2.1), as sent, if this is
    /// one: a `GET` with `Upgrade: websocket`, `Connection: Upgrade`, version 13 and a key of 16
    /// bytes in base64.
    pub fn websocket_key(&self) -> Option<&str> {
        if self.method != "GET"
            || !self.has_token("upgrade", "websocket")
            || !self.has_token("connection", "upgrade")
            || !self
                .values("sec-websocket-version")
                .any(|v| trim(v) == b"13")
        {
            return None;
        }
        let key = self.values("sec-websocket-key").next()?;
        let key = core::str::from_utf8(trim(key)).ok()?;
        let base64 = |b: u8| b.is_ascii_alphanumeric() || b == b'+' || b == b'/';
        let ok = key.len() == 24 && key.ends_with("==") && key.bytes().take(22).all(base64);
        ok.then_some(key)
    }

    /// Whether it asks for a switch of protocols at all (`Upgrade` given).
    pub fn upgrade(&self) -> bool {
        self.values("upgrade").next().is_some()
    }

    /// The subprotocols a WebSocket's handshake offers, in order.
    pub fn protocols(&self) -> Vec<String> {
        self.values("sec-websocket-protocol")
            .flat_map(|v| v.split(|b| *b == b','))
            .filter_map(|t| core::str::from_utf8(trim(t)).ok())
            .filter(|t| is_token(t))
            .map(ToOwned::to_owned)
            .collect()
    }

    /// The fields to pass on: those end to end, without the ones that belong to one connection
    /// (those `Connection` names among them) and, for a WebSocket's handshake, without its own
    /// `Sec-WebSocket-*`, which a client of the next hop writes itself.
    pub fn end_to_end(&self) -> Vec<(String, Vec<u8>)> {
        let named: Vec<String> = self
            .values("connection")
            .flat_map(|v| v.split(|b| *b == b','))
            .filter_map(|t| core::str::from_utf8(trim(t)).ok())
            .map(str::to_ascii_lowercase)
            .collect();
        let websocket = self.websocket_key().is_some();
        self.fields
            .iter()
            .filter(|(n, _)| {
                let lower = n.to_ascii_lowercase();
                !HOP_BY_HOP.contains(&lower.as_str())
                    && !named.contains(&lower)
                    && !(websocket && lower.starts_with("sec-websocket-"))
            })
            .cloned()
            .collect()
    }

    /// The head to pass on in this one's place, for the next hop to answer once and close its
    /// connection: every field end to end as it came, `Host` and what frames the body among them
    /// (whatever `Connection` says of those); the ones that belong to one connection left out;
    /// `Connection: close`. A WebSocket's handshake asks for its upgrade instead; any other
    /// upgrade is left out, which its client must allow for (RFC 9110, section 7.8). `None` for a
    /// target not in origin form.
    pub fn relayed(&self) -> Option<Vec<u8>> {
        const HOP: [&str; 5] = [
            "connection",
            "keep-alive",
            "proxy-connection",
            "te",
            "upgrade",
        ];
        const KEPT: [&str; 3] = ["host", "content-length", "transfer-encoding"];
        let RequestTarget::Origin(target) = &self.target else {
            return None;
        };
        let mut out = format!("{} {target} HTTP/1.1\r\n", self.method).into_bytes();
        for (name, value) in &self.fields {
            let is = |list: &[&str]| list.iter().any(|n| name.eq_ignore_ascii_case(n));
            if is(&HOP) || (!is(&KEPT) && self.has_token("connection", name)) {
                continue;
            }
            crate::push_field(&mut out, name, value);
        }
        if self.websocket_key().is_some() {
            crate::push_field(&mut out, "Connection", b"Upgrade");
            crate::push_field(&mut out, "Upgrade", b"websocket");
        } else {
            crate::push_field(&mut out, "Connection", b"close");
        }
        out.extend_from_slice(b"\r\n");
        Some(out)
    }
}

/// Reads the request head at the start of `buf`: `Ok(None)` while more is needed; once whole,
/// the request and how many bytes of `buf` its head took (its body follows). Held to
/// [`bounds::HEAD`] and [`bounds::FIELDS`] (`400`) and [`bounds::REQUEST_BODY`] (`413`); a request
/// that is `CONNECT` or has a transfer coding is `501`.
pub fn request(buf: &[u8]) -> Result<Option<(Request, usize)>, Refusal> {
    request_within(buf, bounds::REQUEST_BODY)
}

/// [`request`] held to a body bound of the caller's, `max` (at most [`bounds::LARGE_BODY`]): for a
/// server only the node's traffic reaches (decision 0075), or one that reads the body bound from
/// a rule once it knows the requester.
pub fn request_within(buf: &[u8], max: usize) -> Result<Option<(Request, usize)>, Refusal> {
    read_request(buf, max, false)
}

/// [`request`] held to a body bound of the caller's alone: for a server that only what stands beside it
/// reaches, and that is handed whole projects (decision 0117).
pub fn request_upto(buf: &[u8], max: usize) -> Result<Option<(Request, usize)>, Refusal> {
    read_bounded(buf, max, false)
}

/// [`request_within`] that also reads a `CONNECT` (decision 0091): its target in authority form,
/// `host:port`, as [`RequestTarget::Tunnel`], the name in lower case; with no body (`400` for a
/// `Content-Length` other than 0). For a server that relays tunnels, the node's out side and the
/// HTTP edge device. Any other target of a `CONNECT` is `400`.
pub fn request_or_tunnel(buf: &[u8], max: usize) -> Result<Option<(Request, usize)>, Refusal> {
    read_request(buf, max, true)
}

/// A `CONNECT`'s authority: a host name (any case: read in lower case), an IPv4 address or an
/// IPv6 address in brackets, then `:` and a port from 1 to 65535 with no leading zero.
fn tunnel_target(target: &str) -> Option<RequestTarget> {
    let (host, port) = target.rsplit_once(':')?;
    let port = match port.parse::<u16>() {
        Ok(n) if n != 0 && format!("{n}") == port => n,
        _ => return None,
    };
    let host = host.to_ascii_lowercase();
    let ok = if let Some(inner) = host.strip_prefix('[') {
        let inner = inner.strip_suffix(']')?;
        inner
            .parse::<core::net::Ipv6Addr>()
            .is_ok_and(|a| format!("{a}") == inner)
    } else {
        !host.is_empty()
            && host.len() <= 253
            && host.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
    };
    ok.then_some(RequestTarget::Tunnel { host, port })
}

fn read_request(
    buf: &[u8],
    max: usize,
    tunnels: bool,
) -> Result<Option<(Request, usize)>, Refusal> {
    read_bounded(buf, max.min(bounds::LARGE_BODY), tunnels)
}

fn read_bounded(
    buf: &[u8],
    max: usize,
    tunnels: bool,
) -> Result<Option<(Request, usize)>, Refusal> {
    let Some((mut request, taken)) = read_head(buf, tunnels)? else {
        return Ok(None);
    };
    if request.values("transfer-encoding").next().is_some() {
        return Err(refuse(501, "a transfer coding"));
    }
    let length = content_length(&request)?.unwrap_or(0);
    if matches!(request.target, RequestTarget::Tunnel { .. }) && length != 0 {
        return Err(refuse(400, "a CONNECT with a body"));
    }
    if length > max as u64 {
        return Err(refuse(413, "a body too large"));
    }
    // At most `max`: it fits.
    request.length = length as usize;
    Ok(Some((request, taken)))
}

/// A head read, its body's framing not looked at (`length` is 0).
fn read_head(buf: &[u8], tunnels: bool) -> Result<Option<(Request, usize)>, Refusal> {
    let Some(end) = find(buf, b"\r\n\r\n") else {
        if buf.len() > bounds::HEAD {
            return Err(refuse(400, "a head too large"));
        }
        return Ok(None);
    };
    if end + 4 > bounds::HEAD {
        return Err(refuse(400, "a head too large"));
    }
    let head = buf.get(..end + 1).unwrap_or_default();
    let mut lines = head.split(|b| *b == b'\n');
    let first = lines.next().unwrap_or_default();
    let first = first
        .strip_suffix(b"\r")
        .ok_or(refuse(400, "a request line not ended by CRLF"))?;
    let first = core::str::from_utf8(first).map_err(|_| refuse(400, "a request line not text"))?;
    let mut parts = first.split(' ');
    let (Some(method), Some(target), Some("HTTP/1.1"), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(refuse(400, "not an HTTP/1.1 request line"));
    };
    if !is_token(method) {
        return Err(refuse(400, "a method that is not a token"));
    }
    let connect = method.eq_ignore_ascii_case("CONNECT");
    if connect && !tunnels {
        return Err(refuse(501, "CONNECT"));
    }
    let target = if connect {
        if method != "CONNECT" {
            return Err(refuse(400, "a CONNECT not in upper case"));
        }
        tunnel_target(target).ok_or(refuse(400, "a CONNECT to no host and port"))?
    } else if target.starts_with('/') {
        if !target.bytes().all(|b| b.is_ascii_graphic() && b != b'#') {
            return Err(refuse(400, "a bad target"));
        }
        RequestTarget::Origin(target.to_owned())
    } else {
        RequestTarget::Absolute(Target::parse(target).map_err(|_| refuse(400, "a bad target"))?)
    };
    let fields = parse_fields(lines).map_err(|e| match e {
        None => refuse(400, "too many fields"),
        Some(why) => refuse(400, why),
    })?;
    let request = Request {
        method: method.to_owned(),
        target,
        fields,
        length: 0,
    };
    Ok(Some((request, end + 4)))
}

/// What a request's `Content-Length` fields say, if it has any: one number.
fn content_length(request: &Request) -> Result<Option<u64>, Refusal> {
    let mut length: Option<u64> = None;
    for v in request.values("content-length") {
        for part in v.split(|b| *b == b',') {
            let part = trim(part);
            if part.is_empty() || part.len() > 19 || !part.iter().all(u8::is_ascii_digit) {
                return Err(refuse(400, "a bad Content-Length"));
            }
            let n = part.iter().fold(0u64, |n, d| n * 10 + u64::from(d - b'0'));
            if length.is_some_and(|l| l != n) {
                return Err(refuse(400, "two Content-Lengths"));
            }
            length = Some(n);
        }
    }
    Ok(length)
}

/// Reads the head of a request that is passed on, its body unread: [`request`]'s bounds on the
/// head, none on the body, which may be of any length and in chunks. Its `length` stays 0. A body
/// framed twice over (a transfer coding and a `Content-Length`, or two lengths) is `400`: whoever
/// reads it next could take the other one (RFC 9112, section 11.2).
pub fn request_to_relay(buf: &[u8]) -> Result<Option<(Request, usize)>, Refusal> {
    let Some((request, taken)) = read_head(buf, false)? else {
        return Ok(None);
    };
    let length = content_length(&request)?;
    if length.is_some() && request.values("transfer-encoding").next().is_some() {
        return Err(refuse(400, "a length and a transfer coding"));
    }
    Ok(Some((request, taken)))
}

/// The reason phrase of a status this tree answers with; empty for others (RFC 9112 allows it).
fn reason(status: u16) -> &'static str {
    match status {
        101 => "Switching Protocols",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Content Too Large",
        421 => "Misdirected Request",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "",
    }
}

/// An answer's head, closing its connection after it: the status, `fields` as given (the caller
/// leaves out the ones that belong to a connection), and `Content-Length: body` unless the status
/// has no body (1xx, 204, 304).
pub fn answer_head(status: u16, fields: &[(String, Vec<u8>)], body: usize) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status} {}\r\n", reason(status)).into_bytes();
    for (name, value) in fields {
        crate::push_field(&mut out, name, value);
    }
    if !matches!(status, 100..=199 | 204 | 304) {
        crate::push_field(&mut out, "Content-Length", format!("{body}").as_bytes());
    }
    crate::push_field(&mut out, "Connection", b"close");
    out.extend_from_slice(b"\r\n");
    out
}

/// The `101` that accepts a WebSocket's handshake of key `key` (as sent), with the subprotocol
/// chosen, if any (RFC 6455, section 4.2.2).
pub fn switch_head(key: &str, protocol: Option<&str>) -> Vec<u8> {
    let mut out = b"HTTP/1.1 101 Switching Protocols\r\n".to_vec();
    crate::push_field(&mut out, "Upgrade", b"websocket");
    crate::push_field(&mut out, "Connection", b"Upgrade");
    crate::push_field(
        &mut out,
        "Sec-WebSocket-Accept",
        accept_for_text(key).as_bytes(),
    );
    if let Some(p) = protocol {
        crate::push_field(&mut out, "Sec-WebSocket-Protocol", p.as_bytes());
    }
    out.extend_from_slice(b"\r\n");
    out
}

/// A server's frames: final and unmasked (RFC 6455, section 5.1).
pub mod server {
    use super::*;

    /// The frame of a message from the server.
    pub fn message_frame(message: &Message) -> Result<Vec<u8>, Failure> {
        let (opcode, payload) = message_parts(message)?;
        Ok(any_frame(opcode, payload, None))
    }

    /// A close frame from the server with `code` and `reason` (cut to the 123 bytes a control
    /// frame holds, at a character's edge).
    pub fn close_frame(code: u16, reason: &str) -> Vec<u8> {
        any_frame(CLOSE, &close_payload(code, reason), None)
    }

    /// The answer to a client's ping.
    pub fn pong_frame(payload: &[u8]) -> Vec<u8> {
        any_frame(PONG, payload.get(..125).unwrap_or(payload), None)
    }
}
