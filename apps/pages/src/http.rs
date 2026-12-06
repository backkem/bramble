//! HTTP/1.1 heads as Pages reads and writes them: a visitor's request head, Pages'
//! answers, and the store interface's answers. No I/O and no state.

use std::net::SocketAddr;
use std::rc::Rc;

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

    /// The entity tags of its `If-None-Match` fields, weak ones as strong (`W/"x"` as `"x"`).
    pub fn if_none_match(&self) -> Vec<String> {
        self.all("if-none-match")
            .flat_map(|v| v.split(|&b| b == b','))
            .filter_map(|t| std::str::from_utf8(t.trim_ascii()).ok())
            .filter(|t| !t.is_empty())
            .map(|t| t.strip_prefix("W/").unwrap_or(t).to_owned())
            .collect()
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
    pub body: Rc<[u8]>,
    /// The `Content-Length` to state; none is stated for `304`.
    pub length: u64,
    /// Close the connection after this answer (`Connection: close`).
    pub close: bool,
}

impl Answer {
    /// An answer with `body`, whose length it states.
    pub fn new(status: u16, fields: Vec<(&'static str, String)>, body: Rc<[u8]>) -> Answer {
        let length = body.len() as u64;
        Answer {
            status,
            fields,
            body,
            length,
            close: false,
        }
    }

    /// The value of the field `name`, if the answer has it.
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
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
        if self.status != 304 {
            field("Content-Length", &self.length.to_string());
        }
        if self.close {
            field("Connection", "close");
        }
        out.extend_from_slice(b"\r\n");
        out
    }
}

/// The reason phrase of a status code Pages gives.
pub fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        304 => "Not Modified",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Content Too Large",
        414 => "URI Too Long",
        431 => "Request Header Fields Too Large",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Unknown",
    }
}

/// A request to the store interface: its whole bytes. One request per connection. With `key`,
/// the replica's key and the wall clock in ms, the request is signed with it (decision 0052).
pub fn store_request(
    method: &str,
    path: &str,
    store: SocketAddr,
    key: Option<(&crate::Key, u64)>,
) -> Vec<u8> {
    let host = store.to_string();
    let mut out = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
    if let Some((key, now)) = key
        && let Ok(s) =
            bramble_access::sign_with_key(&key.id, &key.secret, method, path, &host, b"", now)
    {
        for (name, value) in s.fields() {
            out.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    out.push_str("\r\n");
    out.into_bytes()
}

/// The store interface's answer, as Pages uses it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreAnswer {
    /// The status code.
    pub status: u16,
    /// The `ETag`, as sent (in quotes): the object's SHA-256.
    pub etag: Option<String>,
    /// The `Content-Type`.
    pub content_type: Option<String>,
    /// The `Content-Length` it stated.
    pub length: u64,
    /// The body; empty for a `HEAD`.
    pub body: Rc<[u8]>,
}

/// What the bytes read so far from the store hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadAnswer {
    /// Not a whole answer yet.
    Partial,
    /// A whole answer.
    Done(StoreAnswer),
    /// Not an answer Pages can use, and why.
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
            if v.is_empty()
                || v.len() > 255
                || !v.bytes().all(|b| b == b' ' || b.is_ascii_graphic())
            {
                return Err("a field Pages cannot pass on");
            }
            found = Some(v.to_owned());
        }
        Ok(found)
    };
    let fields = (one("etag"), one("content-type"), one("content-length"));
    let (Ok(etag), Ok(content_type), Ok(length)) = fields else {
        return ReadAnswer::Malformed("a field given twice, or not one Pages can pass on");
    };
    let length: u64 = match length {
        None => 0,
        Some(v) => match v.trim().parse() {
            Ok(n) => n,
            Err(_) => return ReadAnswer::Malformed("a Content-Length that is no number"),
        },
    };
    if length > (MAX_STORE_ANSWER - MAX_HEAD) as u64 {
        return ReadAnswer::Malformed("a body larger than the store's cap");
    }
    let has_body = !head_only && !matches!(status, 100..=199 | 204 | 304);
    let body: Rc<[u8]> = if has_body {
        // At most the cap, so it fits a usize on every target.
        let want = length as usize;
        let rest = buf.get(len..).unwrap_or_default();
        if rest.len() < want {
            return if eof {
                ReadAnswer::Malformed("closed early")
            } else {
                ReadAnswer::Partial
            };
        }
        Rc::from(rest.get(..want).unwrap_or_default())
    } else {
        Rc::from(&[][..])
    };
    ReadAnswer::Done(StoreAnswer {
        status,
        etag,
        content_type,
        length,
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_head_is_read_with_its_fields() {
        let text =
            b"GET /a%20b?x HTTP/1.1\r\nHost: pages\r\nIf-None-Match: \"ab\", W/\"cd\"\r\n\r\n";
        let Head::Complete(r, len) = read_head(text) else {
            panic!("not complete")
        };
        assert_eq!(len, text.len());
        assert_eq!(r.method, "GET");
        assert_eq!(r.target, "/a%20b?x");
        assert_eq!(r.if_none_match(), vec!["\"ab\"", "\"cd\""]);
        assert!(!r.closes());
        assert_eq!(read_head(b"GET / HTTP/1.1\r\nHost: a\r\n"), Head::Partial);
        let Head::Complete(r, _) = read_head(b"GET / HTTP/1.0\r\n\r\n") else {
            panic!()
        };
        assert!(r.closes());
    }

    #[test]
    fn heads_past_the_bounds_are_too_large() {
        let many: String = (0..=MAX_FIELDS).map(|i| format!("h{i}: v\r\n")).collect();
        assert_eq!(
            read_head(format!("GET / HTTP/1.1\r\n{many}\r\n").as_bytes()),
            Head::TooLarge
        );
        let long = format!("GET /{} HTTP/1.1\r\n", "a".repeat(MAX_HEAD));
        assert_eq!(read_head(long.as_bytes()), Head::TooLarge);
        assert!(matches!(
            read_head(b"GET / HTTP/2\r\n\r\n"),
            Head::Invalid(_)
        ));
        assert!(matches!(read_head(b"\x00\x01\r\n\r\n"), Head::Invalid(_)));
    }

    #[test]
    fn an_answer_states_its_length_but_not_for_304() {
        let mut a = Answer::new(
            200,
            vec![("ETag", "\"ab\"".to_owned())],
            Rc::from(&b"xy"[..]),
        );
        assert_eq!(
            a.head(),
            b"HTTP/1.1 200 OK\r\nETag: \"ab\"\r\nContent-Length: 2\r\n\r\n".to_vec()
        );
        a.status = 304;
        a.close = true;
        assert_eq!(
            a.head(),
            b"HTTP/1.1 304 Not Modified\r\nETag: \"ab\"\r\nConnection: close\r\n\r\n".to_vec()
        );
    }

    #[test]
    fn store_answers() {
        let ok = b"HTTP/1.1 200 OK\r\nETag: \"ab\"\r\nContent-Type: text/html\r\nContent-Length: 3\r\n\r\nabc";
        let ReadAnswer::Done(a) = read_answer(ok, false, false) else {
            panic!()
        };
        assert_eq!(a.status, 200);
        assert_eq!(a.etag.as_deref(), Some("\"ab\""));
        assert_eq!(a.content_type.as_deref(), Some("text/html"));
        assert_eq!(&a.body[..], b"abc");
        assert_eq!(
            read_answer(&ok[..ok.len() - 1], false, false),
            ReadAnswer::Partial
        );
        assert!(matches!(
            read_answer(&ok[..ok.len() - 1], false, true),
            ReadAnswer::Malformed(_)
        ));
        // A HEAD states a length and has no body.
        let head = b"HTTP/1.1 200 OK\r\nETag: \"ab\"\r\nContent-Length: 300\r\n\r\n";
        let ReadAnswer::Done(a) = read_answer(head, true, false) else {
            panic!()
        };
        assert_eq!((a.length, a.body.len()), (300, 0));
        // Larger than the store's cap, a field twice, a field with a control byte.
        let big = b"HTTP/1.1 200 OK\r\nContent-Length: 1048577\r\n\r\n";
        assert!(matches!(
            read_answer(big, false, false),
            ReadAnswer::Malformed(_)
        ));
        let twice = b"HTTP/1.1 200 OK\r\nETag: \"a\"\r\nETag: \"b\"\r\n\r\n";
        assert!(matches!(
            read_answer(twice, true, false),
            ReadAnswer::Malformed(_)
        ));
        let bad = b"HTTP/1.1 200 OK\r\nContent-Type: a\x7fb\r\n\r\n";
        assert!(matches!(
            read_answer(bad, true, false),
            ReadAnswer::Malformed(_)
        ));
    }

    #[test]
    fn a_store_request_is_one_plain_head() {
        assert_eq!(
            store_request(
                "GET",
                "/web/index.html",
                "[fd00:1a::1]:8080".parse().unwrap(),
                None,
            ),
            b"GET /web/index.html HTTP/1.1\r\nHost: [fd00:1a::1]:8080\r\nConnection: close\r\n\r\n"
                .to_vec()
        );
    }

    proptest! {
        #[test]
        fn no_bytes_make_it_panic(
            bytes in proptest::collection::vec(any::<u8>(), 0..512),
            head_only in any::<bool>(),
            eof in any::<bool>(),
        ) {
            let _ = read_head(&bytes);
            let _ = read_answer(&bytes, head_only, eof);
        }
    }
}
