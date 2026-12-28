//! HTTP/1.1 as the noticeboard reads and writes it: a visitor's request head and body framing,
//! the noticeboard's answers, its requests to the store interface, and the store's answers
//! (with a listing's keys). No I/O and no state. The head reader and the answer writer are
//! Pages' (`apps/pages`), copied: a little copying is better than a dependency between apps.

use std::net::SocketAddr;

use crate::limits::{MAX_FIELDS, MAX_HEAD, MAX_STORE_ANSWER};

/// A visitor's request head, as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// The method, as sent.
    pub method: String,
    /// The request target, as sent.
    pub target: String,
    /// The minor version: `0` for HTTP/1.0, `1` for HTTP/1.1.
    pub minor: u8,
    /// The header fields in order: names in lower case, values as sent.
    pub fields: Vec<(String, Vec<u8>)>,
}

/// How a request's body is framed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Framing {
    /// No body.
    None,
    /// `Content-Length` bytes.
    Length(u64),
    /// Something the noticeboard does not read (`Transfer-Encoding`, or a `Content-Length` that
    /// is not one number): `501` or `400`, and the connection closed.
    Refused(u16, &'static str),
}

impl Request {
    /// The values of every field named `name` (lower case), in order.
    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a [u8]> + 'a {
        self.fields
            .iter()
            .filter(move |(n, _)| n == name)
            .map(|(_, v)| v.as_slice())
    }

    /// Whether any comma-separated element of any `name` field equals `token`, ignoring case.
    pub fn has_token(&self, name: &str, token: &str) -> bool {
        self.all(name).any(|v| {
            v.split(|&b| b == b',')
                .any(|t| t.trim_ascii().eq_ignore_ascii_case(token.as_bytes()))
        })
    }

    /// Whether the connection ends after this request: HTTP/1.0, or `Connection: close`.
    pub fn closes(&self) -> bool {
        self.minor == 0 || self.has_token("connection", "close")
    }

    /// How the body is framed.
    pub fn framing(&self) -> Framing {
        if self.all("transfer-encoding").next().is_some() {
            return Framing::Refused(501, "a body framed by Transfer-Encoding");
        }
        let mut lengths = self.all("content-length");
        let Some(first) = lengths.next() else {
            return Framing::None;
        };
        let parse = |v: &[u8]| {
            std::str::from_utf8(v)
                .ok()
                .map(str::trim)
                .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|t| t.parse::<u64>().ok())
        };
        let Some(n) = parse(first) else {
            return Framing::Refused(400, "a Content-Length that is not a number");
        };
        if lengths.any(|v| parse(v) != Some(n)) {
            return Framing::Refused(400, "two different Content-Lengths");
        }
        if n == 0 {
            Framing::None
        } else {
            Framing::Length(n)
        }
    }

    /// The path of the target: up to the query, which the noticeboard ignores.
    pub fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or_default()
    }
}

/// What the bytes read so far from a visitor hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Head {
    /// Not a whole head yet.
    Partial,
    /// A whole head, and how many bytes it took.
    Complete(Request, usize),
    /// More than [`MAX_HEAD`] bytes or [`MAX_FIELDS`] fields: `431`.
    TooLarge,
    /// Not an HTTP/1.x request head: `400`, and why.
    Invalid(&'static str),
}

/// Reads a request head from the start of `buf`.
pub fn read_head(buf: &[u8]) -> Head {
    let mut fields = [httparse::EMPTY_HEADER; MAX_FIELDS];
    let mut r = httparse::Request::new(&mut fields);
    let len = match r.parse(buf) {
        Ok(httparse::Status::Complete(len)) if len <= MAX_HEAD => len,
        Ok(httparse::Status::Complete(_)) => return Head::TooLarge,
        Ok(httparse::Status::Partial) if buf.len() >= MAX_HEAD => return Head::TooLarge,
        Ok(httparse::Status::Partial) => return Head::Partial,
        Err(httparse::Error::TooManyHeaders) => return Head::TooLarge,
        Err(httparse::Error::Version) => return Head::Invalid("not HTTP/1.0 or HTTP/1.1"),
        Err(_) => return Head::Invalid("a malformed request head"),
    };
    let (Some(method), Some(target), Some(minor)) = (r.method, r.path, r.version) else {
        return Head::Invalid("a malformed request line");
    };
    let fields = r
        .headers
        .iter()
        .map(|h| (h.name.to_ascii_lowercase(), h.value.to_vec()))
        .collect();
    Head::Complete(
        Request {
            method: method.to_owned(),
            target: target.to_owned(),
            minor,
            fields,
        },
        len,
    )
}

/// An answer to a visitor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The status code.
    pub status: u16,
    /// Header fields besides `Content-Length` and `Connection`, in order.
    pub fields: Vec<(&'static str, String)>,
    /// The body; empty for an answer to `HEAD`, which states `length` all the same.
    pub body: Vec<u8>,
    /// The `Content-Length` to state.
    pub length: u64,
    /// Close the connection after this answer (`Connection: close`).
    pub close: bool,
}

impl Answer {
    /// An answer with `body`, whose length it states.
    pub fn new(status: u16, fields: Vec<(&'static str, String)>, body: Vec<u8>) -> Answer {
        let length = body.len() as u64;
        Answer {
            status,
            fields,
            body,
            length,
            close: false,
        }
    }

    /// A short plain-text answer: `why` and a line end.
    pub fn text(status: u16, why: &str) -> Answer {
        Answer::new(
            status,
            vec![
                ("Content-Type", "text/plain; charset=utf-8".to_owned()),
                ("Cache-Control", "no-store".to_owned()),
            ],
            format!("{why}\n").into_bytes(),
        )
    }

    /// The value of the field `name`, if the answer has it.
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// The same answer to a `HEAD`: no body, the same length stated.
    pub fn without_body(mut self) -> Answer {
        self.body = Vec::new();
        self
    }

    /// The status line, the fields and the empty line.
    pub fn head(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(256);
        out.extend_from_slice(b"HTTP/1.1 ");
        out.extend_from_slice(self.status.to_string().as_bytes());
        out.push(b' ');
        out.extend_from_slice(reason(self.status).as_bytes());
        out.extend_from_slice(b"\r\n");
        let mut field = |name: &str, value: &str| {
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(b": ");
            out.extend_from_slice(value.as_bytes());
            out.extend_from_slice(b"\r\n");
        };
        for (name, value) in &self.fields {
            field(name, value);
        }
        field("Content-Length", &self.length.to_string());
        if self.close {
            field("Connection", "close");
        }
        out.extend_from_slice(b"\r\n");
        out
    }
}

/// The reason phrase of a status code the noticeboard gives.
pub fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        431 => "Request Header Fields Too Large",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        _ => "Unknown",
    }
}

/// A request to the store interface: its whole bytes. One request per connection; `fields` go
/// after `Host`, and a body is framed by `Content-Length`. With `key`, the replica's key and the
/// wall clock in ms, the request is signed with it (decision 0052).
pub fn store_request(
    method: &str,
    path: &str,
    store: SocketAddr,
    fields: &[(&str, String)],
    body: &[u8],
    key: Option<(&crate::Key, u64)>,
) -> Vec<u8> {
    let host = store.to_string();
    let mut out = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
    for (name, value) in fields {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some((key, now)) = key
        && let Ok(s) =
            bramble_sigv4::sign_with_key(&key.id, &key.secret, method, path, &host, body, now)
    {
        for (name, value) in s.fields() {
            out.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    if method == "PUT" {
        out.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    out.push_str("\r\n");
    let mut out = out.into_bytes();
    out.extend_from_slice(body);
    out
}

/// The store interface's answer, as the noticeboard uses it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreAnswer {
    /// The status code.
    pub status: u16,
    /// The `ETag`, as sent (in quotes): the object's SHA-256.
    pub etag: Option<String>,
    /// `x-bramble-ack`: `stored` or `safe`, on an answer to a `PUT`.
    pub ack: Option<String>,
    /// `x-bramble-short`: a put that asked to wait was answered before its wait was over, since
    /// too few boxes could hold it.
    pub short: bool,
    /// `x-bramble-unavailable`: the index names an object no box this one reaches can give.
    pub unavailable: bool,
    /// The body; empty for a `HEAD`.
    pub body: Vec<u8>,
}

/// What the bytes read so far from the store hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadAnswer {
    /// Not a whole answer yet.
    Partial,
    /// A whole answer.
    Done(StoreAnswer),
    /// Not an answer the noticeboard can use, and why.
    Malformed(&'static str),
}

/// Reads the store's answer from `buf`. `head_only` for the answer to a `HEAD`; `eof` once the
/// store closed. A body is framed by `Content-Length`, at most [`MAX_STORE_ANSWER`] in all.
pub fn read_answer(buf: &[u8], head_only: bool, eof: bool) -> ReadAnswer {
    let mut fields = [httparse::EMPTY_HEADER; MAX_FIELDS];
    let mut r = httparse::Response::new(&mut fields);
    let len = match r.parse(buf) {
        Ok(httparse::Status::Complete(len)) => len,
        Ok(httparse::Status::Partial) if buf.len() >= MAX_HEAD => {
            return ReadAnswer::Malformed("an answer head that is too large");
        }
        Ok(httparse::Status::Partial) if eof => return ReadAnswer::Malformed("closed early"),
        Ok(httparse::Status::Partial) => return ReadAnswer::Partial,
        Err(_) => return ReadAnswer::Malformed("a malformed answer head"),
    };
    let status = r.code.unwrap_or(0);
    let one = |name: &str| -> Result<Option<String>, &'static str> {
        let mut found = None;
        for h in r
            .headers
            .iter()
            .filter(|h| h.name.eq_ignore_ascii_case(name))
        {
            if found.is_some() {
                return Err("a field given twice");
            }
            let v = std::str::from_utf8(h.value).map_err(|_| "a field that is not text")?;
            if v.len() > 255 || !v.bytes().all(|b| b == b' ' || b.is_ascii_graphic()) {
                return Err("a field the noticeboard cannot read");
            }
            found = Some(v.trim().to_owned());
        }
        Ok(found)
    };
    let (Ok(etag), Ok(ack), Ok(short), Ok(unavailable), Ok(length)) = (
        one("etag"),
        one("x-bramble-ack"),
        one("x-bramble-short"),
        one("x-bramble-unavailable"),
        one("content-length"),
    ) else {
        return ReadAnswer::Malformed("a field given twice, or not one the noticeboard can read");
    };
    let length: usize = match length {
        None => 0,
        Some(v) => match v.parse() {
            Ok(n) => n,
            Err(_) => return ReadAnswer::Malformed("a Content-Length that is no number"),
        },
    };
    if length > MAX_STORE_ANSWER - MAX_HEAD {
        return ReadAnswer::Malformed("a body larger than the noticeboard reads");
    }
    let has_body = !head_only && !matches!(status, 100..=199 | 204 | 304);
    let body = if has_body {
        let rest = buf.get(len..).unwrap_or_default();
        if rest.len() < length {
            return if eof {
                ReadAnswer::Malformed("closed early")
            } else {
                ReadAnswer::Partial
            };
        }
        rest.get(..length).unwrap_or_default().to_vec()
    } else {
        Vec::new()
    };
    ReadAnswer::Done(StoreAnswer {
        status,
        etag,
        ack,
        short: short.is_some(),
        unavailable: unavailable.is_some(),
        body,
    })
}

/// One page of a listing, as the noticeboard reads S3's `ListBucketResult` (asked with
/// `encoding-type=url`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// The keys, percent-decoded, in the order given; a key that does not decode is left out.
    pub keys: Vec<String>,
    /// `IsTruncated`: there are more keys than this page.
    pub truncated: bool,
}

/// Reads a page of a listing; `None` if the body is not one. Keys that are not UTF-8 once
/// decoded are left out (no note's key is one).
pub fn read_listing(body: &[u8]) -> Option<Listing> {
    let text = std::str::from_utf8(body).ok()?;
    if !text.contains("<ListBucketResult") {
        return None;
    }
    let elements = |within: &'_ str, name: &str| -> Vec<String> {
        let (open, close) = (format!("<{name}>"), format!("</{name}>"));
        let mut out = Vec::new();
        let mut rest = within;
        while let Some((_, after)) = rest.split_once(open.as_str()) {
            let Some((value, tail)) = after.split_once(close.as_str()) else {
                break;
            };
            out.push(value.to_owned());
            rest = tail;
        }
        out
    };
    let mut listing = Listing::default();
    for contents in elements(text, "Contents") {
        for key in elements(&contents, "Key") {
            if let Some(k) = percent_decode(&key) {
                listing.keys.push(k);
            }
        }
    }
    listing.truncated = elements(text, "IsTruncated")
        .first()
        .is_some_and(|t| t == "true");
    Some(listing)
}

/// `%XX` decoded; `None` for a `%` without two hex digits, or bytes that are not UTF-8.
fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        if c == b'%' {
            let hex = b.get(i + 1..i + 3)?;
            let v = u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?;
            out.push(v);
            i += 3;
        } else {
            out.push(c);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_head_and_its_framing() {
        let text =
            b"PUT /notes/abcdefgh?x HTTP/1.1\r\nHost: board\r\nContent-Length: 5\r\n\r\nhello";
        let Head::Complete(r, len) = read_head(text) else {
            panic!("not complete")
        };
        assert_eq!(&text[len..], b"hello");
        assert_eq!(r.path(), "/notes/abcdefgh");
        assert_eq!(r.framing(), Framing::Length(5));
        let te = b"PUT / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n";
        let Head::Complete(r, _) = read_head(te) else {
            panic!()
        };
        assert!(matches!(r.framing(), Framing::Refused(501, _)));
        let two = b"PUT / HTTP/1.1\r\nContent-Length: 5\r\nContent-Length: 6\r\n\r\n";
        let Head::Complete(r, _) = read_head(two) else {
            panic!()
        };
        assert!(matches!(r.framing(), Framing::Refused(400, _)));
        assert_eq!(read_head(b"GET / HTTP/1.1\r\n"), Head::Partial);
    }

    #[test]
    fn a_store_answer_and_a_listing() {
        let a = b"HTTP/1.1 202 Accepted\r\nx-bramble-ack: stored\r\nETag: \"ab\"\r\nContent-Length: 0\r\n\r\n";
        let ReadAnswer::Done(a) = read_answer(a, false, false) else {
            panic!()
        };
        assert_eq!((a.status, a.ack.as_deref()), (202, Some("stored")));
        assert!(!a.short);
        let a = b"HTTP/1.1 202 Accepted\r\nx-bramble-ack: stored\r\nx-bramble-short: members\r\nContent-Length: 0\r\n\r\n";
        let ReadAnswer::Done(a) = read_answer(a, false, false) else {
            panic!()
        };
        assert!(a.short);
        let body = "<?xml version=\"1.0\"?><ListBucketResult><IsTruncated>false</IsTruncated>\
            <Contents><Key>copied/abcdefgh</Key><ETag>\"x\"</ETag></Contents>\
            <Contents><Key>notes/abcdefgh</Key></Contents>\
            <Contents><Key>notes/%FF</Key></Contents></ListBucketResult>";
        let l = read_listing(body.as_bytes()).unwrap();
        assert_eq!(l.keys, vec!["copied/abcdefgh", "notes/abcdefgh"]);
        assert!(!l.truncated);
        assert_eq!(read_listing(b"<Error/>"), None);
    }

    #[test]
    fn a_store_request() {
        let r = store_request(
            "PUT",
            "/board/notes/abcdefgh",
            "[fd00:1a::1]:8080".parse().unwrap(),
            &[("x-bramble-wait", "safe".to_owned())],
            b"xy",
            None,
        );
        assert_eq!(
            r,
            b"PUT /board/notes/abcdefgh HTTP/1.1\r\nHost: [fd00:1a::1]:8080\r\n\
              Connection: close\r\nx-bramble-wait: safe\r\nContent-Length: 2\r\n\r\nxy"
        );
        // Signed with the replica's key: a box that issued it takes it.
        let key = crate::Key {
            id: "board-1-0".to_owned(),
            secret: "ab".repeat(32),
        };
        let now = 1_767_225_600_000;
        let r = store_request(
            "PUT",
            "/board/notes/abcdefgh",
            "[fd00:1a::1]:8080".parse().unwrap(),
            &[],
            b"xy",
            Some((&key, now)),
        );
        let text = String::from_utf8(r).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        assert_eq!(body, "xy");
        let fields: Vec<(String, String)> = head
            .split("\r\n")
            .skip(1)
            .map(|l| l.split_once(": ").unwrap())
            .map(|(n, v)| (n.to_ascii_lowercase(), v.to_owned()))
            .collect();
        let fields: Vec<(&str, &[u8])> = fields
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_bytes()))
            .collect();
        let request = bramble_access::Request {
            method: "PUT",
            target: "/board/notes/abcdefgh",
            fields: &fields,
        };
        assert_eq!(
            bramble_access::signer(&request, now, None, |id| (id == key.id)
                .then_some(key.secret.as_str())),
            Ok(Some(bramble_access::Signer::Key("board-1-0".to_owned())))
        );
    }

    proptest! {
        /// No bytes make the readers panic.
        #[test]
        fn no_bytes_panic(bytes in prop::collection::vec(any::<u8>(), 0..2048), eof: bool) {
            let _ = read_head(&bytes);
            if let Head::Complete(r, _) = read_head(&bytes) {
                let _ = r.framing();
            }
            let _ = read_answer(&bytes, false, eof);
            let _ = read_answer(&bytes, true, eof);
            let _ = read_listing(&bytes);
        }
    }
}
