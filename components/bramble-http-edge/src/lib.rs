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
//! - **A secret** (decision 0074): the node asks for one by name and field in `bramble-secret:
//!   <name> <header>`. The edge takes that field out, refuses unless the URL is `https:`, reads the
//!   secret from its disk `secrets` at that request ([`DiskSource`]), puts `<header>: <value>` on
//!   in place of any field of that name, and withholds an answer that carries the value's bytes.
//!   Its refusals are answers with `bramble-edge: <word>` and no body ([`refusal`]); the node puts
//!   them in words. It keeps no value between requests and journals none.
//! - **A lease** (decision 0078): the node asks for one by name and field in
//!   `bramble-lease: <name> <header>`. The edge takes that field out, refuses unless the URL is
//!   `https:`, reads the lease's text from its disk `leases` at that request, and keeps one
//!   machine per lease of the kind its text names ([`Leases`]; the kinds it makes: [`kinds`],
//!   `federation` and `sign-in`), made anew when the text changes and dropped when it is gone. The
//!   machine gives the value, asks first (an ask made as the kind gives it, nothing of the
//!   device's in it: to the world through `wasi:http/client`, or to the box's sign-in device on
//!   the system segment over the edge's own TCP), says to wait for another request's ask, or
//!   refuses in its own words. The value goes on only to the host and port the kind names
//!   (`not-for-host`), in place of any field of that name; an answer that carries it is withheld.
//!   A `401` to a request it went on drops the value, and the request is sent once more with a
//!   new one. The value lives in the edge's memory alone; no ask, answer to an ask or value is
//!   journalled or reaches the node. The lease's text read at a request, the fields that
//!   carried a value and an ask's answer are overwritten once used (best effort).
//! - **A wait** (decision 0075): when a rule's wait is not the default the node says it in
//!   `bramble-wait: <ms>`. The edge takes that field out and sets it on its client's request as
//!   `first-byte-timeout` and `between-bytes-timeout`; a client that refuses options (the page's)
//!   is used without them. Only the node reaches the edge, so it reads a request's body up to the
//!   most a rule may let through, 1 MiB.
//! - **A tunnel** (decision 0091): a `CONNECT` to a host and port, with the node's
//!   `bramble-tunnel: <host>:<port>` naming that very host and port (the node's tunnel rule;
//!   `no-tunnel-rule` otherwise). The edge opens it through its third import,
//!   `bramble:http/tunnel`, to that host and port and no other, answers `200 Connection
//!   established` and relays bytes both ways until either end closes; an import that opens no
//!   tunnels (a tab's) is answered `no-tunnels-here`, one that fails `502`. The node holds its
//!   bounds.
//! - **The node alone.** Given `app.bramble-http-edge.node` (the node's address on the system
//!   segment), it refuses a connection from any other address (`not-from-node`). A host whose edge
//!   nothing else can reach (a tab's) need not set it.
//! - No field named `bramble-*` goes out with a request or back with an answer from outside: only
//!   the edge's own reach the node.

#![deny(unsafe_code)]

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;
mod lease;

use std::net::IpAddr;

use bramble_http_wire::{self as wire, Request, RequestTarget, Scheme, Target};
use bramble_out_rules::{
    Credential, EDGE_FIELD, EdgeRefusal, LEASE_FIELD, LeaseKind, LeaseText, LeaseUse, Refusal,
    SECRET_FIELD, SecretUse, Source, TUNNEL_FIELD, WAIT_FIELD, asked_lease, asked_secret,
    asked_tunnel, asked_wait, carries, decode_secret,
};

pub use lease::{Kinds, Leases, Next, Ticket, ask_target, lease_echo, lease_refusal};

/// The setting of where it listens, under its app prefix.
pub const LISTEN_KEY: &str = "app.bramble-http-edge.listen";
/// The setting of the node's address: the only one it serves, when set.
pub const NODE_KEY: &str = "app.bramble-http-edge.node";
/// The disk its secrets are on: a key per secret's name, its value a secret's text.
pub const SECRETS_DISK: &str = "secrets";
/// The disk its leases are on (decision 0078): a key per lease's name, its value a lease's text.
pub const LEASES_DISK: &str = "leases";

/// The kinds of lease this edge makes: `federation` (decision 0078, [`bramble_federation`]) and
/// `sign-in` (decision 0091, [`bramble_sign_in_lease`]), whose device is at its place in the box's
/// layout. A lease's text of another kind, or one its kind cannot read, is answered
/// `lease-unreadable` in words that say why.
pub fn kinds(text: &LeaseText) -> Result<Box<dyn LeaseKind>, String> {
    match text.kind() {
        bramble_federation::KIND => bramble_federation::Federation::from_text(text)
            .map(|f| Box::new(f) as Box<dyn LeaseKind>)
            .map_err(|e| e.to_string()),
        bramble_sign_in_lease::KIND => bramble_sign_in_lease::SignIn::from_text(text)
            .map(|s| Box::new(s) as Box<dyn LeaseKind>)
            .map_err(|e| e.to_string()),
        other => Err(format!("a lease of kind {other} is not one this box makes")),
    }
}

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
        /// Its end-to-end fields, none named `bramble-*`.
        fields: Vec<(String, Vec<u8>)>,
        /// The secret the node asks to be put on, and its field.
        secret: Option<SecretUse>,
        /// The lease the node asks to be put on, and its field (decision 0078); never with a
        /// secret.
        lease: Option<LeaseUse>,
        /// How long the node waits for the answer, in ms, when its rule says so (`bramble-wait`,
        /// decision 0075): what the edge sets as its client's timeouts.
        wait: Option<u64>,
    },
    /// A WebSocket to open.
    WebSocket {
        /// The URL in its `ws:` or `wss:` form.
        url: String,
        /// Its end-to-end fields, none named `bramble-*`.
        fields: Vec<(String, Vec<u8>)>,
        /// The subprotocols offered.
        protocols: Vec<String>,
        /// The key of the node's handshake, as sent: what the `101` answers.
        key: String,
    },
    /// A tunnel to open (decision 0091), to the host and port the node's tunnel rule names.
    Tunnel {
        /// The host, in lower case; an IPv6 address in brackets.
        host: String,
        /// The port.
        port: u16,
    },
    /// What the edge refuses in a word, with no body: a `CONNECT` without the node's
    /// `bramble-tunnel`, or with one for another host or port.
    Refused(EdgeRefusal),
}

/// What a request read from the node asks for, or the status to answer it with: `400` for a
/// `bramble-secret` or `bramble-lease` that names no name and field, both, a `bramble-wait` that
/// is no wait, or any of them on a WebSocket. A `CONNECT` is a tunnel only with the node's
/// `bramble-tunnel` naming its very host and port (decision 0091); else `no-tunnel-rule`.
pub fn asked(request: &Request) -> Result<Asked, u16> {
    if let RequestTarget::Tunnel { host, port } = &request.target {
        let named = request
            .values(TUNNEL_FIELD)
            .map(asked_tunnel)
            .collect::<Vec<_>>();
        return Ok(match named.as_slice() {
            [Some((h, p))] if h == host && p == port => Asked::Tunnel {
                host: host.clone(),
                port: *port,
            },
            _ => Asked::Refused(EdgeRefusal::NoTunnelRule),
        });
    }
    let RequestTarget::Absolute(url) = &request.target else {
        return Err(400);
    };
    let mut fields = request.end_to_end();
    let secret = fields
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(SECRET_FIELD))
        .map(|(_, v)| asked_secret(v).ok_or(400u16))
        .transpose()?;
    let lease = fields
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(LEASE_FIELD))
        .map(|(_, v)| asked_lease(v).ok_or(400u16))
        .transpose()?;
    let wait = fields
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(WAIT_FIELD))
        .map(|(_, v)| asked_wait(v).ok_or(400u16))
        .transpose()?;
    if secret.is_some() && lease.is_some() {
        return Err(400);
    }
    fields.retain(|(n, _)| !ours(n));
    if let Some(key) = request.websocket_key() {
        if secret.is_some() || lease.is_some() || wait.is_some() {
            return Err(400);
        }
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
        secret,
        lease,
        wait,
    })
}

/// Whether a field is named `bramble-*`: the box's own.
fn ours(name: &str) -> bool {
    name.get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("bramble-"))
}

/// Whether a connection from `peer` is served: any, unless the node's address is set; then the
/// node's alone.
pub fn from_node(node: Option<IpAddr>, peer: IpAddr) -> bool {
    node.is_none_or(|n| n == peer)
}

/// The edge's refusal: `bramble-edge: <word>`, no body; `403`, or `502` for an echo.
pub fn refusal(why: EdgeRefusal) -> Vec<u8> {
    let fields = [(EDGE_FIELD.to_owned(), why.word().as_bytes().to_vec())];
    wire::answer_head(why.status(), &fields, 0)
}

/// The secrets on the edge's disk, each read at the request that asks for it and never kept:
/// `read` gives a key's bytes (`Ok(None)`: none), or why the disk cannot be read. A host that
/// keeps no secrets serves the edge no disk `secrets`: `Err(Refusal::NoSecretsHere)`.
pub struct DiskSource<R> {
    read: R,
}

impl<R: FnMut(&str) -> Result<Option<Vec<u8>>, Refusal>> DiskSource<R> {
    /// A source over `read`.
    pub fn new(read: R) -> DiskSource<R> {
        DiskSource { read }
    }
}

impl<R: FnMut(&str) -> Result<Option<Vec<u8>>, Refusal>> Source for DiskSource<R> {
    fn credential(
        &mut self,
        name: &str,
        _field: &str,
        _now_ms: u64,
    ) -> Result<Credential, Refusal> {
        let Some(mut text) = (self.read)(name)? else {
            return Err(Refusal::NoSuchSecret);
        };
        let value = decode_secret(&text).map(<[u8]>::to_vec);
        text.fill(0);
        Ok(Credential {
            value: value.map_err(|_| Refusal::Unreadable)?,
            until_ms: None,
        })
    }
}

/// A request's fields with a secret put on, and the credential it came from.
type Put = (Vec<(String, Vec<u8>)>, Credential);

/// A request's fields with its secret put on: the value `source` gives for the secret's field, in
/// place of any field of that name, over `https:` only. Returns the fields and the credential,
/// whose value the answer is searched for.
pub fn with_secret(
    url: &Target,
    mut fields: Vec<(String, Vec<u8>)>,
    secret: &SecretUse,
    source: &mut dyn Source,
    now_ms: u64,
) -> Result<Put, EdgeRefusal> {
    if url.scheme != Scheme::Https {
        return Err(EdgeRefusal::NotHttps);
    }
    let credential = source.credential(secret.name(), secret.header(), now_ms)?;
    if credential.until_ms.is_some_and(|until| until <= now_ms) {
        return Err(EdgeRefusal::Expired);
    }
    fields.retain(|(n, _)| !n.eq_ignore_ascii_case(secret.header()));
    fields.push((secret.header().to_owned(), credential.value.clone()));
    Ok((fields, credential))
}

/// An answer to a request a secret was put on: withheld (`echoed`) if a field or the body carries
/// the value's bytes, else passed back.
pub fn checked_answer(
    status: u16,
    fields: &[(String, Vec<u8>)],
    body: &[u8],
    value: &[u8],
) -> Vec<u8> {
    let echoed = carries(body, value)
        || fields
            .iter()
            .any(|(n, v)| carries(v, value) || carries(n.as_bytes(), value));
    if echoed {
        refusal(EdgeRefusal::Echoed)
    } else {
        passed_answer(status, fields, body)
    }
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

/// An answer passed back: `status`, the fields that are not its framing, its connection's or
/// named `bramble-*`, and its body, whole.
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
            !OWN.iter().any(|o| n.eq_ignore_ascii_case(o)) && !ours(n) && wire::valid_field_value(v)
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

    const KEY: &[u8] = b"made-up-key-0123456789";

    fn text_of(value: &[u8]) -> Vec<u8> {
        bramble_out_rules::encode_secret(value).unwrap()
    }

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
                secret: None,
                lease: None,
                wait: None,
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

    /// The node's wait (decision 0075): read, taken out, refused when it is no wait or is on a
    /// WebSocket.
    #[test]
    fn the_nodes_wait() {
        let t = Target::parse("https://provider.example/v1/messages").unwrap();
        let ask = |value: &str| {
            let fields = [
                ("bramble-wait".to_owned(), value.as_bytes().to_vec()),
                ("x-a".to_owned(), b"1".to_vec()),
            ];
            let (r, _) = request(&request_head("POST", &t, &fields, 0).unwrap())
                .unwrap()
                .unwrap();
            asked(&r)
        };
        let Ok(Asked::Request { fields, wait, .. }) = ask("300000") else {
            panic!("a request");
        };
        assert_eq!(wait, Some(300_000));
        assert_eq!(fields, vec![("x-a".to_owned(), b"1".to_vec())]);
        for bad in ["0", "600001", "030", "soon", ""] {
            assert_eq!(ask(bad), Err(400), "{bad}");
        }
        let w = Target::parse_websocket("wss://provider.example/c").unwrap();
        let waits = [("bramble-wait".to_owned(), b"300000".to_vec())];
        let (r, _) = request(&upgrade_head(&w, &waits, &[], &[1; 16]).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(asked(&r), Err(400));
    }

    #[test]
    fn a_secret_asked_by_name_and_no_field_of_ours_sent_on() {
        let t = Target::parse("https://provider.example/v1/messages").unwrap();
        let fields = [
            ("Bramble-Secret".to_owned(), b"provider x-api-key".to_vec()),
            ("bramble-other".to_owned(), b"x".to_vec()),
            ("x-a".to_owned(), b"1".to_vec()),
        ];
        let (r, _) = request(&request_head("POST", &t, &fields, 0).unwrap())
            .unwrap()
            .unwrap();
        let Ok(Asked::Request { fields, secret, .. }) = asked(&r) else {
            panic!("a request");
        };
        assert_eq!(fields, vec![("x-a".to_owned(), b"1".to_vec())]);
        assert_eq!(secret, SecretUse::new("provider", "x-api-key"));
        // A field that names no secret and field, and one on a WebSocket: refused.
        let bad = [("bramble-secret".to_owned(), b"provider".to_vec())];
        let (r, _) = request(&request_head("POST", &t, &bad, 0).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(asked(&r), Err(400));
        let w = Target::parse_websocket("wss://provider.example/c").unwrap();
        let asks = [("bramble-secret".to_owned(), b"provider x-api-key".to_vec())];
        let (r, _) = request(&upgrade_head(&w, &asks, &[], &[1; 16]).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(asked(&r), Err(400));
    }

    #[test]
    fn the_value_goes_on_over_https_alone() {
        let secret = SecretUse::new("provider", "x-api-key").unwrap();
        let https = Target::parse("https://provider.example/v1/messages").unwrap();
        let reads = std::cell::RefCell::new(Vec::new());
        let mut source = DiskSource::new(|name: &str| {
            reads.borrow_mut().push(name.to_owned());
            Ok(Some(text_of(KEY)))
        });
        let fields = vec![
            ("X-Api-Key".to_owned(), b"device-own".to_vec()),
            ("x-a".to_owned(), b"1".to_vec()),
        ];
        let (sent, credential) =
            with_secret(&https, fields.clone(), &secret, &mut source, 0).unwrap();
        assert_eq!(
            sent,
            vec![
                ("x-a".to_owned(), b"1".to_vec()),
                ("x-api-key".to_owned(), KEY.to_vec()),
            ]
        );
        assert_eq!(credential.value, KEY);
        let http = Target::parse("http://provider.example/v1/messages").unwrap();
        assert_eq!(
            with_secret(&http, fields, &secret, &mut source, 0).err(),
            Some(EdgeRefusal::NotHttps)
        );
        // Read at the request that asked, and not for the one refused before.
        assert_eq!(*reads.borrow(), ["provider"]);
    }

    #[test]
    fn what_the_disk_holds_or_not() {
        let secret = SecretUse::new("provider", "x-api-key").unwrap();
        let t = Target::parse("https://provider.example/").unwrap();
        for (read, why) in [
            (Ok(None), EdgeRefusal::NoSecret),
            (Err(Refusal::NoSecretsHere), EdgeRefusal::NoSecretsHere),
            (
                Ok(Some(b"not a secret's text".to_vec())),
                EdgeRefusal::Unreadable,
            ),
            (
                Ok(Some(b"bramble-secret 1\nshort\n".to_vec())),
                EdgeRefusal::Unreadable,
            ),
        ] {
            let mut source = DiskSource::new(move |_: &str| read.clone());
            assert_eq!(
                with_secret(&t, vec![], &secret, &mut source, 0).err(),
                Some(why)
            );
        }
        let (read, _) = answer(&refusal(EdgeRefusal::NoSecretsHere), true, Reading::Request)
            .unwrap()
            .unwrap();
        assert_eq!(
            (read.status, read.text("bramble-edge"), read.body.len()),
            (403, Some("no-secrets-here"), 0)
        );
    }

    #[test]
    fn an_answer_that_carries_the_value_is_withheld() {
        for (fields, body) in [
            (vec![], [b"echo: ".as_slice(), KEY].concat()),
            (vec![("x-echo".to_owned(), KEY.to_vec())], b"ok".to_vec()),
        ] {
            let (read, _) = answer(
                &checked_answer(200, &fields, &body, KEY),
                true,
                Reading::Request,
            )
            .unwrap()
            .unwrap();
            assert_eq!(
                (read.status, read.text("bramble-edge")),
                (502, Some("echoed"))
            );
            assert!(read.body.is_empty());
        }
        let clean = checked_answer(200, &[], b"ok", KEY);
        let (read, _) = answer(&clean, true, Reading::Request).unwrap().unwrap();
        assert_eq!((read.status, read.body.as_slice()), (200, &b"ok"[..]));
    }

    /// A tunnel (decision 0091): opened only where the node's field names the `CONNECT`'s very
    /// host and port; refused in a word otherwise.
    #[test]
    fn a_tunnel_only_where_the_node_names_it() {
        let read = |head: &str| {
            let (r, _) = bramble_http_wire::request_or_tunnel(head.as_bytes(), 0)
                .unwrap()
                .unwrap();
            asked(&r)
        };
        assert_eq!(
            read(
                "CONNECT api.example:443 HTTP/1.1\r\nHost: api.example:443\r\n\
                 bramble-tunnel: api.example:443\r\n\r\n"
            ),
            Ok(Asked::Tunnel {
                host: "api.example".to_owned(),
                port: 443
            })
        );
        for head in [
            "CONNECT api.example:443 HTTP/1.1\r\n\r\n",
            "CONNECT api.example:443 HTTP/1.1\r\nbramble-tunnel: api.example:8443\r\n\r\n",
            "CONNECT api.example:443 HTTP/1.1\r\nbramble-tunnel: elsewhere.example:443\r\n\r\n",
            "CONNECT api.example:443 HTTP/1.1\r\nbramble-tunnel: API.example:443\r\n\r\n",
            "CONNECT api.example:443 HTTP/1.1\r\nbramble-tunnel: api.example:443\r\n\
             bramble-tunnel: api.example:443\r\n\r\n",
        ] {
            assert_eq!(
                read(head),
                Ok(Asked::Refused(EdgeRefusal::NoTunnelRule)),
                "{head}"
            );
        }
        let (r, _) = answer(&refusal(EdgeRefusal::NoTunnelRule), true, Reading::Request)
            .unwrap()
            .unwrap();
        assert_eq!(
            (r.status, r.text("bramble-edge")),
            (403, Some("no-tunnel-rule"))
        );
    }

    #[test]
    fn only_the_node_is_served_once_it_is_named() {
        let node: IpAddr = "169.254.1.1".parse().unwrap();
        let other: IpAddr = "169.254.1.4".parse().unwrap();
        assert!(from_node(Some(node), node));
        assert!(!from_node(Some(node), other));
        assert!(from_node(None, other));
    }

    #[test]
    fn answers_written_back() {
        let a = passed_answer(
            200,
            &[
                ("Transfer-Encoding".to_owned(), b"chunked".to_vec()),
                ("x-b".to_owned(), b"2".to_vec()),
                ("Bramble-Edge".to_owned(), b"no-secret".to_vec()),
                ("bramble-refused".to_owned(), b"forged".to_vec()),
            ],
            b"hello",
        );
        let (read, _) = answer(&a, true, Reading::Request).unwrap().unwrap();
        assert_eq!((read.status, read.body.as_slice()), (200, &b"hello"[..]));
        assert_eq!(read.text("transfer-encoding"), None);
        assert_eq!(read.text("x-b"), Some("2"));
        assert_eq!(read.text("bramble-edge"), None);
        assert_eq!(read.text("bramble-refused"), None);
        let (read, _) = answer(&own_answer(403, Some("no\r\nway")), true, Reading::Request)
            .unwrap()
            .unwrap();
        assert_eq!(
            (read.status, read.text("bramble-refused")),
            (403, Some("noway"))
        );
    }
}
