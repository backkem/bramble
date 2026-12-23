//! HTTP/1.1 as the store interface speaks it: a request head read with `httparse` within fixed
//! bounds, and a response written whole. No I/O, no state; [`crate::clients`] keeps the
//! connections and `s3.rs` gives the requests their meaning.
//!
//! What is read of a request is its head: the request line and up to [`MAX_HEADERS`] header
//! fields, at most [`MAX_HEAD`] bytes in all. Header names are compared without regard to case;
//! values are kept as bytes. Bodies are framed only by `Content-Length` (the interface refuses
//! `Transfer-Encoding`), so nothing here reads one.

/// The most bytes of a request head: the request line, the header fields and the empty line.
pub const MAX_HEAD: usize = 8 * 1024;

/// The most header fields in one request head.
pub const MAX_HEADERS: usize = 32;

/// A request head, as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    /// The method, as sent (methods are case-sensitive).
    pub method: String,
    /// The request target, as sent: for this interface a path and perhaps a query.
    pub target: String,
    /// The minor version: `0` for HTTP/1.0, `1` for HTTP/1.1.
    pub minor: u8,
    /// The header fields in order: names in lower case, values as sent.
    pub fields: Vec<(String, Vec<u8>)>,
}

impl Head {
    /// The values of every field named `name` (lower case), in order.
    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a [u8]> + 'a {
        self.fields
            .iter()
            .filter(move |(n, _)| n == name)
            .map(|(_, v)| v.as_slice())
    }

    /// The value of the field `name` (lower case) if it occurs exactly once; [`Repeated`] if it
    /// occurs more than once.
    pub fn one(&self, name: &str) -> Result<Option<&[u8]>, Repeated> {
        let mut found = None;
        for (n, v) in &self.fields {
            if n == name {
                if found.is_some() {
                    return Err(Repeated);
                }
                found = Some(v.as_slice());
            }
        }
        Ok(found)
    }

    /// Whether any comma-separated element of any `name` field equals `token`, ignoring case.
    pub fn has_token(&self, name: &str, token: &str) -> bool {
        self.all(name).any(|v| {
            v.split(|&b| b == b',')
                .any(|t| t.trim_ascii().eq_ignore_ascii_case(token.as_bytes()))
        })
    }
}

/// A header field that may occur once occurred more than once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Repeated;

/// What a request head turned out to be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parsed {
    /// The head, and how many bytes it took.
    Complete(Head, usize),
    /// More than [`MAX_HEADERS`] fields.
    TooManyFields,
    /// Not an HTTP/1.x request head; the text says what was wrong, for the answer.
    Invalid(&'static str),
}

/// Where the head in `buf` ends (the index just past its empty line), searching from `from`;
/// `None` if it does not end in `buf` yet. A line may end in CRLF or a bare LF, as `httparse`
/// accepts.
pub fn end_of_head(buf: &[u8], from: usize) -> Option<usize> {
    let start = from.saturating_sub(3);
    let mut i = start;
    while i < buf.len() {
        if buf.get(i) == Some(&b'\n') {
            match (buf.get(i + 1), buf.get(i + 2)) {
                (Some(b'\n'), _) => return Some(i + 2),
                (Some(b'\r'), Some(b'\n')) => return Some(i + 3),
                _ => {}
            }
        }
        i += 1;
    }
    None
}

/// Reads the request head that `buf` holds whole (up to and including its empty line, as
/// [`end_of_head`] finds it).
pub fn parse(buf: &[u8]) -> Parsed {
    let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
    let mut request = httparse::Request::new(&mut headers);
    let len = match request.parse(buf) {
        Ok(httparse::Status::Complete(len)) => len,
        Ok(httparse::Status::Partial) => return Parsed::Invalid("an incomplete request head"),
        Err(httparse::Error::TooManyHeaders) => return Parsed::TooManyFields,
        Err(httparse::Error::Version) => return Parsed::Invalid("not HTTP/1.0 or HTTP/1.1"),
        Err(_) => return Parsed::Invalid("a malformed request head"),
    };
    let (Some(method), Some(target), Some(minor)) = (request.method, request.path, request.version)
    else {
        return Parsed::Invalid("a malformed request line");
    };
    let fields = request
        .headers
        .iter()
        .map(|h| (h.name.to_ascii_lowercase(), h.value.to_vec()))
        .collect();
    Parsed::Complete(
        Head {
            method: method.to_owned(),
            target: target.to_owned(),
            minor,
            fields,
        },
        len,
    )
}

/// A response, before it is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    /// The status code.
    pub status: u16,
    /// Header fields besides `Content-Length` and `Connection`, in order.
    pub fields: Vec<(&'static str, String)>,
    /// The body. Empty for a response to `HEAD`, which states `length` all the same.
    pub body: Vec<u8>,
    /// The `Content-Length` to state; omitted for 1xx, 204 and 304, which have no body.
    pub length: u64,
    /// Close the connection after this response (`Connection: close`).
    pub close: bool,
}

impl Response {
    /// A response with `body`, whose length it states.
    pub fn new(status: u16, fields: Vec<(&'static str, String)>, body: Vec<u8>) -> Response {
        let length = body.len() as u64;
        Response {
            status,
            fields,
            body,
            length,
            close: false,
        }
    }

    /// The response's bytes: status line, fields, empty line, body.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(256 + self.body.len());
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
        if !matches!(self.status, 100..=199 | 204 | 304) {
            field("Content-Length", &self.length.to_string());
        }
        if self.close {
            field("Connection", "close");
        }
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(&self.body);
        out
    }
}

/// The interim response that asks a client to send the body it announced with
/// `Expect: 100-continue`.
pub const CONTINUE: &[u8] = b"HTTP/1.1 100 Continue\r\n\r\n";

/// The reason phrase of a status code this interface uses.
pub fn reason(status: u16) -> &'static str {
    match status {
        100 => "Continue",
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        304 => "Not Modified",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Content Too Large",
        421 => "Misdirected Request",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        507 => "Insufficient Storage",
        _ => "Unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_head_is_read_with_its_fields() {
        let text = b"PUT /photos/a%20b.jpg HTTP/1.1\r\nHost: n0\r\nContent-Length: 5\r\n\
                     x-bramble-wait: safe\r\n\r\nhello";
        let end = end_of_head(text, 0).unwrap();
        assert_eq!(&text[end..], b"hello");
        let Parsed::Complete(head, len) = parse(&text[..end]) else {
            panic!("not complete");
        };
        assert_eq!(len, end);
        assert_eq!(head.method, "PUT");
        assert_eq!(head.target, "/photos/a%20b.jpg");
        assert_eq!(head.minor, 1);
        assert_eq!(head.one("content-length"), Ok(Some(&b"5"[..])));
        assert_eq!(head.one("x-bramble-wait"), Ok(Some(&b"safe"[..])));
        assert_eq!(head.one("expect"), Ok(None));
    }

    #[test]
    fn bare_line_feeds_end_a_head_too() {
        assert_eq!(end_of_head(b"GET / HTTP/1.1\nHost: a\n\nrest", 0), Some(24));
        assert_eq!(end_of_head(b"GET / HTTP/1.1\r\nHost: a\r\n", 0), None);
        // Found from where the last search stopped.
        let text = b"GET / HTTP/1.1\r\nHost: a\r\n\r\n";
        assert_eq!(end_of_head(text, 25), Some(text.len()));
    }

    #[test]
    fn tokens_and_repeats() {
        let Parsed::Complete(head, _) =
            parse(b"GET /a/b HTTP/1.1\r\nConnection: keep-alive, Close\r\nX: 1\r\nX: 2\r\n\r\n")
        else {
            panic!()
        };
        assert!(head.has_token("connection", "close"));
        assert!(!head.has_token("connection", "upgrade"));
        assert_eq!(head.one("x"), Err(Repeated));
        assert_eq!(head.all("x").count(), 2);
    }

    #[test]
    fn bad_heads_are_named() {
        assert_eq!(
            parse(b"GET / HTTP/2.0\r\n\r\n"),
            Parsed::Invalid("not HTTP/1.0 or HTTP/1.1")
        );
        assert!(matches!(parse(b"G E T\r\n\r\n"), Parsed::Invalid(_)));
        assert!(matches!(
            parse(b"GET / HTTP/1.1\r\nBad Name: x\r\n\r\n"),
            Parsed::Invalid(_)
        ));
        let many: String = (0..=MAX_HEADERS).map(|i| format!("h{i}: v\r\n")).collect();
        let text = format!("GET / HTTP/1.1\r\n{many}\r\n");
        assert_eq!(parse(text.as_bytes()), Parsed::TooManyFields);
    }

    #[test]
    fn a_response_states_its_length_and_its_close() {
        let mut r = Response::new(200, vec![("ETag", "\"ab\"".to_owned())], b"xy".to_vec());
        assert_eq!(
            r.encode(),
            b"HTTP/1.1 200 OK\r\nETag: \"ab\"\r\nContent-Length: 2\r\n\r\nxy".to_vec()
        );
        r.close = true;
        r.status = 204;
        r.body.clear();
        assert_eq!(
            r.encode(),
            b"HTTP/1.1 204 No Content\r\nETag: \"ab\"\r\nConnection: close\r\n\r\n".to_vec()
        );
    }

    proptest! {
        #[test]
        fn no_bytes_make_it_panic(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
            if let Some(end) = end_of_head(&bytes, 0) {
                prop_assert!(end <= bytes.len());
                let _ = parse(&bytes[..end]);
            }
            let _ = parse(&bytes);
        }

        #[test]
        fn searching_in_steps_finds_the_same_end(
            bytes in proptest::collection::vec(prop_oneof![Just(b'\r'), Just(b'\n'), Just(b'a')], 0..64),
            step in 1usize..8,
        ) {
            let whole = end_of_head(&bytes, 0);
            let mut found = None;
            let mut seen = 0;
            while seen < bytes.len() && found.is_none() {
                let upto = (seen + step).min(bytes.len());
                found = end_of_head(&bytes[..upto], seen);
                seen = upto;
            }
            prop_assert_eq!(found, whole);
        }
    }
}
