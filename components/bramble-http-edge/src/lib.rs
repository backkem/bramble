//! The box's HTTP edge device (decision 0067, section 13.4): it takes the node's absolute-form
//! requests over the netstack's TCP and makes each through its two imports, `wasi:http/client`
//! and `bramble:http/websocket`, the same bytes on every host; only what serves those two imports
//! differs (`bramble-http-client` in `brambled`, the page's binding in a tab, a stand-in in the
//! scenarios).
//!
//! It holds no rules, no lines and no bounds of its own: the node's out side has them, and is the
//! only one that reaches it (it listens on the box's system segment). What it reads it reads with
//! `bramble-http-wire`, so whatever reaches it is held to the codec's bounds and never makes it
//! panic. This file is what it decides; `src/component.rs` the glue, compiled for wasm only.
//!
//! - A **request** is made as it came: its method, its URL, its end-to-end fields and its body;
//!   the answer is read whole and written back with its framing anew. An answer it does not get
//!   is `502`.
//! - A **WebSocket's handshake** opens a WebSocket to its URL in its `ws:` or `wss:` form, with its
//!   end-to-end fields and its subprotocols. Opened, it answers `101` for the node's key and
//!   relays messages both ways; refused, it answers the status the server gave; forbidden by
//!   whoever serves its import (a refusal by rules there, as in the scenarios' stand-in), `403`
//!   with `bramble-refused` and the reason, which the node strips like every answer's; failed,
//!   `502`.

#![deny(unsafe_code)]

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;

use bramble_http_wire::{self as wire, Request, RequestTarget, Scheme, Target};

/// The setting of where it listens, under its app prefix.
pub const LISTEN_KEY: &str = "app.bramble-http-edge.listen";

/// What a request read from the node asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Asked {
    /// A request to make: its method, its URL and its fields; its body follows.
    Request {
        /// The method.
        method: String,
        /// The URL, `http:` or `https:`.
        url: Target,
        /// Its end-to-end fields.
        fields: Vec<(String, Vec<u8>)>,
    },
    /// A WebSocket to open.
    WebSocket {
        /// The URL in its `ws:` or `wss:` form.
        url: String,
        /// Its end-to-end fields.
        fields: Vec<(String, Vec<u8>)>,
        /// The subprotocols offered.
        protocols: Vec<String>,
        /// The key of the node's handshake, as sent: what the `101` answers.
        key: String,
    },
}

/// What a request read from the node asks for, or the status to answer it with.
pub fn asked(request: &Request) -> Result<Asked, u16> {
    let RequestTarget::Absolute(url) = &request.target else {
        return Err(400);
    };
    let fields = request.end_to_end();
    if let Some(key) = request.websocket_key() {
        return Ok(Asked::WebSocket {
            url: websocket_url(url),
            fields,
            protocols: request.protocols(),
            key: key.to_owned(),
        });
    }
    if request.upgrade() {
        return Err(400);
    }
    Ok(Asked::Request {
        method: request.method.clone(),
        url: url.clone(),
        fields,
    })
}

/// A target's URL in its WebSocket form: `ws:` for `http:`, `wss:` for `https:`.
pub fn websocket_url(target: &Target) -> String {
    let scheme = match target.scheme {
        Scheme::Http => "ws",
        _ => "wss",
    };
    format!("{scheme}://{}{}", target.authority, target.path_and_query)
}

/// An answer of the edge's own: `status`, closing; `refused` carries `bramble-refused` (a
/// refusal by whoever serves its WebSocket import).
pub fn own_answer(status: u16, refused: Option<&str>) -> Vec<u8> {
    let fields: Vec<(String, Vec<u8>)> = refused
        .map(|why| vec![("bramble-refused".to_owned(), clean(why).into_bytes())])
        .unwrap_or_default();
    wire::answer_head(status, &fields, 0)
}

/// An answer passed back: `status`, the fields that are not its framing or its connection's, and
/// its body, whole.
pub fn passed_answer(status: u16, fields: &[(String, Vec<u8>)], body: &[u8]) -> Vec<u8> {
    const OWN: [&str; 8] = [
        "connection",
        "keep-alive",
        "proxy-connection",
        "transfer-encoding",
        "content-length",
        "trailer",
        "upgrade",
        "te",
    ];
    let kept: Vec<(String, Vec<u8>)> = fields
        .iter()
        .filter(|(n, v)| {
            !OWN.iter().any(|o| n.eq_ignore_ascii_case(o)) && wire::valid_field_value(v)
        })
        .cloned()
        .collect();
    let mut out = wire::answer_head(status, &kept, body.len());
    out.extend_from_slice(body);
    out
}

/// Words fit for a field value: no CR, LF or NUL, at most 200 bytes.
fn clean(words: &str) -> String {
    words
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n' | '\0'))
        .take(200)
        .collect()
}

#[cfg(test)]
mod tests {
    use bramble_http_wire::{Asked as Reading, answer, request, request_head, upgrade_head};

    use super::*;

    #[test]
    fn what_the_node_asks_for() {
        let t = Target::parse("https://relay.example/v1/info?x=1").unwrap();
        let head = request_head("GET", &t, &[("x-a".to_owned(), b"1".to_vec())], 0).unwrap();
        let (r, _) = request(&head).unwrap().unwrap();
        assert_eq!(
            asked(&r),
            Ok(Asked::Request {
                method: "GET".into(),
                url: t,
                fields: vec![("x-a".to_owned(), b"1".to_vec())],
            })
        );
        let t = Target::parse_websocket("ws://relay.example:8080/c").unwrap();
        let head = upgrade_head(&t, &[], &["p".to_owned()], &[1; 16]).unwrap();
        let (r, _) = request(&head).unwrap().unwrap();
        let Ok(Asked::WebSocket { url, protocols, .. }) = asked(&r) else {
            panic!("a WebSocket");
        };
        assert_eq!(
            (url.as_str(), protocols),
            ("ws://relay.example:8080/c", vec!["p".to_owned()])
        );
        let (r, _) = request(b"GET /x HTTP/1.1\r\n\r\n").unwrap().unwrap();
        assert_eq!(asked(&r), Err(400));
        let (r, _) = request(b"GET http://a.example/ HTTP/1.1\r\nUpgrade: h2c\r\n\r\n")
            .unwrap()
            .unwrap();
        assert_eq!(asked(&r), Err(400));
    }

    #[test]
    fn answers_written_back() {
        let a = passed_answer(
            200,
            &[
                ("Transfer-Encoding".to_owned(), b"chunked".to_vec()),
                ("x-b".to_owned(), b"2".to_vec()),
            ],
            b"hello",
        );
        let (read, _) = answer(&a, true, Reading::Request).unwrap().unwrap();
        assert_eq!((read.status, read.body.as_slice()), (200, &b"hello"[..]));
        assert_eq!(read.text("transfer-encoding"), None);
        assert_eq!(read.text("x-b"), Some("2"));
        let (read, _) = answer(&own_answer(403, Some("no\r\nway")), true, Reading::Request)
            .unwrap()
            .unwrap();
        assert_eq!(
            (read.status, read.text("bramble-refused")),
            (403, Some("noway"))
        );
    }
}
