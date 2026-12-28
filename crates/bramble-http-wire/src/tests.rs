//! The codec's laws: requests in absolute form that a proxy reads back as written, answers read
//! whole however they are cut, WebSocket frames and messages both ways, every bound, and no
//! bytes from the other end that make it panic; the client's half and the server's, each read by
//! the other. Run natively and as wasm.

use std::prelude::rust_2024::*;
use std::{format, vec};

use crate::{
    Asked, Failure, Fault, Message, Received, Receiver, Scheme, Target, accept_for, answer, bounds,
    check_upgrade, close_frame, message_frame, proxy_address, request_head, upgrade_head,
};
use proptest::prelude::*;

fn field(name: &str, value: &str) -> (String, Vec<u8>) {
    (name.to_owned(), value.as_bytes().to_vec())
}

/// A proxy's reading of a request head: its request line and fields.
fn read_request(head: &[u8]) -> (String, String, Vec<(String, String)>) {
    let text = std::str::from_utf8(head).unwrap();
    let text = text.strip_suffix("\r\n\r\n").unwrap();
    let mut lines = text.split("\r\n");
    let mut first = lines.next().unwrap().split(' ');
    let method = first.next().unwrap().to_owned();
    let target = first.next().unwrap().to_owned();
    assert_eq!(first.next(), Some("HTTP/1.1"));
    let fields = lines
        .map(|l| {
            let (n, v) = l.split_once(": ").unwrap();
            (n.to_owned(), v.to_owned())
        })
        .collect();
    (method, target, fields)
}

/// A server's frame: final or not, unmasked.
fn server_frame(fin: bool, opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![if fin { 0x80 } else { 0 } | opcode];
    let n = payload.len();
    if n < 126 {
        out.push(n as u8);
    } else if n <= 0xffff {
        out.push(126);
        out.extend_from_slice(&(n as u16).to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(n as u64).to_be_bytes());
    }
    out.extend_from_slice(payload);
    out
}

/// A server's reading of a client's frame: final, opcode, unmasked payload.
fn read_client_frame(f: &[u8]) -> (bool, u8, Vec<u8>) {
    assert!(f[1] & 0x80 != 0, "a client's frames are masked");
    let (len, at) = match f[1] & 0x7f {
        126 => (u16::from_be_bytes([f[2], f[3]]) as usize, 4),
        127 => (
            u64::from_be_bytes(f[2..10].try_into().unwrap()) as usize,
            10,
        ),
        n => (n as usize, 2),
    };
    let mask = &f[at..at + 4];
    let payload = f[at + 4..at + 4 + len]
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ mask[i % 4])
        .collect();
    assert_eq!(f.len(), at + 4 + len);
    (f[0] & 0x80 != 0, f[0] & 0x0f, payload)
}

#[test]
fn to_the_server_itself_a_request_names_its_path_and_its_host() {
    let t = Target::parse("https://relay.example:8443/v1/info?x=1").unwrap();
    let head =
        crate::request_head_as(crate::Form::Origin, "GET", &t, &[field("A", "b")], 0).unwrap();
    let (method, target, fields) = read_request(&head);
    assert_eq!((method.as_str(), target.as_str()), ("GET", "/v1/info?x=1"));
    assert_eq!(fields[0], ("Host".into(), "relay.example:8443".into()));
    let ws = Target::parse_websocket("wss://relay.example/listen").unwrap();
    let up = crate::upgrade_head_as(crate::Form::Origin, &ws, &[], &[], &[7; 16]).unwrap();
    assert!(up.starts_with(b"GET /listen HTTP/1.1\r\nHost: relay.example\r\n"));
    // The absolute form is the proxy's, and what `request_head` writes.
    assert_eq!(
        crate::request_head_as(crate::Form::Absolute, "GET", &t, &[], 0).unwrap(),
        request_head("GET", &t, &[], 0).unwrap()
    );
}

#[test]
fn a_request_is_written_in_absolute_form_even_for_https() {
    let t = Target::parse("https://relay.example/v1/info?x=1#frag").unwrap();
    assert_eq!(t.scheme, Scheme::Https);
    assert_eq!(t.absolute(), "https://relay.example/v1/info?x=1");
    let head = request_head("GET", &t, &[field("Accept", "application/cbor")], 0).unwrap();
    let (method, target, fields) = read_request(&head);
    assert_eq!(method, "GET");
    assert_eq!(target, "https://relay.example/v1/info?x=1");
    assert_eq!(
        fields,
        vec![
            ("Host".into(), "relay.example".into()),
            ("Accept".into(), "application/cbor".into()),
            ("Connection".into(), "close".into()),
        ]
    );
    let post = request_head("POST", &t, &[], 3).unwrap();
    let (_, _, fields) = read_request(&post);
    assert!(fields.contains(&("Content-Length".into(), "3".into())));
    let empty_post = request_head("POST", &t, &[], 0).unwrap();
    assert!(
        read_request(&empty_post)
            .2
            .contains(&("Content-Length".into(), "0".into()))
    );
}

#[test]
fn urls_and_fields_it_does_not_carry_are_refused() {
    for url in [
        "relay.example/x",
        "ftp://relay.example/",
        "https://user@relay.example/",
        "https:///x",
        "https://relay example/",
        "https://relay.example:99999/",
        "https://relay.example/a b",
        "https://[not-v6]/",
    ] {
        assert_eq!(Target::parse(url), Err(Failure::BadUrl), "{url}");
    }
    let v6 = Target::parse("http://[2001:db8::1]:8080").unwrap();
    assert_eq!(v6.absolute(), "http://[2001:db8::1]:8080/");
    let t = Target::parse("http://relay.example/").unwrap();
    for name in [
        "Host",
        "content-length",
        "Connection",
        "Transfer-Encoding",
        "Upgrade",
    ] {
        assert_eq!(
            request_head("GET", &t, &[field(name, "x")], 0),
            Err(Failure::ForbiddenField(name.into()))
        );
    }
    assert!(matches!(
        request_head("GET", &t, &[field("A", "b\r\nEvil: 1")], 0),
        Err(Failure::BadField(_))
    ));
    assert!(matches!(
        request_head("GET", &t, &[field("A b", "c")], 0),
        Err(Failure::BadField(_))
    ));
    assert_eq!(request_head("CONNECT", &t, &[], 0), Err(Failure::BadMethod));
    assert_eq!(request_head("G T", &t, &[], 0), Err(Failure::BadMethod));
    assert_eq!(proxy_address("10.0.0.1:3128").unwrap().port(), 3128);
    assert!(proxy_address("[fd00::1]:3128").is_ok());
    assert_eq!(proxy_address("proxy:3128"), Err(Failure::BadProxy));
}

/// A rule's own body bound (decision 0075): what the caller says, up to the large bound and never
/// past it, both ways.
#[test]
fn a_body_bound_of_the_callers() {
    let t = Target::parse("https://provider.example/v1/messages").unwrap();
    let large = bounds::LARGE_BODY;
    for (max, body, ok) in [
        (256 * 1024, 256 * 1024, true),
        (256 * 1024, 256 * 1024 + 1, false),
        (large, large, true),
        (large * 4, large + 1, false),
    ] {
        let head = crate::request_head_within(crate::Form::Absolute, "POST", &t, &[], body, max);
        assert_eq!(head.is_ok(), ok, "{max} {body}");
        let read = format!(
            "POST {} HTTP/1.1\r\nContent-Length: {body}\r\n\r\n",
            t.in_form(crate::Form::Absolute)
        );
        match crate::request_within(read.as_bytes(), max) {
            Ok(Some((r, _))) => assert!(ok && r.length == body, "{max} {body}"),
            Err(refusal) => assert!(!ok && refusal.status == 413, "{max} {body}"),
            Ok(None) => unreachable!("a whole head"),
        }
    }
    // The default bound is unchanged.
    let read = format!(
        "POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
        bounds::REQUEST_BODY + 1
    );
    assert_eq!(crate::request(read.as_bytes()).unwrap_err().status, 413);
}

#[test]
fn the_request_bounds() {
    let t = Target::parse("http://relay.example/").unwrap();
    assert!(request_head("POST", &t, &[], bounds::REQUEST_BODY).is_ok());
    assert_eq!(
        request_head("POST", &t, &[], bounds::REQUEST_BODY + 1),
        Err(Failure::BodyTooLarge)
    );
    let many: Vec<_> = (0..bounds::FIELDS)
        .map(|i| field(&format!("F{i}"), "v"))
        .collect();
    assert_eq!(
        request_head("GET", &t, &many, 0),
        Err(Failure::HeadTooLarge)
    );
    let few = &many[..bounds::FIELDS - 3];
    assert!(request_head("GET", &t, few, 0).is_ok());
    let long = field("Long", &"x".repeat(bounds::HEAD));
    assert_eq!(
        request_head("GET", &t, &[long], 0),
        Err(Failure::HeadTooLarge)
    );
}

#[test]
fn an_answer_is_read_by_its_length_its_chunks_or_its_close() {
    let a = b"HTTP/1.1 202 Accepted\r\nSiggy-Message-Id: m\r\nContent-Length: 2\r\n\r\nokEXTRA";
    let (r, used) = answer(a, false, Asked::Request).unwrap().unwrap();
    assert_eq!(
        (r.status, r.text("siggy-message-id"), &r.body[..]),
        (202, Some("m"), &b"ok"[..])
    );
    assert_eq!(&a[used..], b"EXTRA");
    let c = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2;x=y\r\nab\r\n1\r\nc\r\n0\r\nT: 1\r\n\r\n";
    let (r, used) = answer(c, false, Asked::Request).unwrap().unwrap();
    assert_eq!((r.body.as_slice(), used), (&b"abc"[..], c.len()));
    let close = b"HTTP/1.0 200 OK\r\n\r\nall of it";
    assert_eq!(answer(close, false, Asked::Request), Ok(None));
    assert_eq!(
        answer(close, true, Asked::Request).unwrap().unwrap().0.body,
        b"all of it"
    );
    let interim = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 204 No Content\r\n\r\n";
    assert_eq!(
        answer(interim, false, Asked::Request)
            .unwrap()
            .unwrap()
            .0
            .status,
        204
    );
    let head = b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n";
    assert_eq!(
        answer(head, false, Asked::Head).unwrap().unwrap().0.body,
        b""
    );
    assert_eq!(
        answer(
            b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nab",
            true,
            Asked::Request
        ),
        Err(Failure::CutShort)
    );
}

#[test]
fn malformed_answers_are_refused() {
    let cases: [(&[u8], Failure); 8] = [
        (
            b"HTTP/2 200 OK\r\n\r\n",
            Failure::Malformed("not an HTTP/1.1 status line"),
        ),
        (
            b"HTTP/1.1 20 OK\r\n\r\n",
            Failure::Malformed("a bad status code"),
        ),
        (
            b"HTTP/1.1 200 OK\r\nA: 1\r\n folded\r\n\r\n",
            Failure::Malformed("a folded field line"),
        ),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n",
            Failure::Malformed("two Content-Lengths"),
        ),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n",
            Failure::Malformed("a bad Content-Length"),
        ),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 1\r\n\r\n",
            Failure::Malformed("both Transfer-Encoding and Content-Length"),
        ),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\n",
            Failure::TransferCoding,
        ),
        (
            b"HTTP/1.1 101 Switching Protocols\r\n\r\n",
            Failure::Malformed("a switch of protocols not asked for"),
        ),
    ];
    for (bytes, want) in cases {
        assert_eq!(
            answer(bytes, false, Asked::Request),
            Err(want),
            "{:?}",
            String::from_utf8_lossy(bytes)
        );
    }
}

#[test]
fn the_answer_bounds() {
    let max = bounds::ANSWER_BODY;
    let over = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", max + 1);
    assert_eq!(
        answer(over.as_bytes(), false, Asked::Request),
        Err(Failure::AnswerBodyTooLarge)
    );
    let mut at = format!("HTTP/1.1 200 OK\r\nContent-Length: {max}\r\n\r\n").into_bytes();
    at.extend(std::iter::repeat_n(7u8, max));
    assert_eq!(
        answer(&at, false, Asked::Request)
            .unwrap()
            .unwrap()
            .0
            .body
            .len(),
        max
    );
    let mut close = b"HTTP/1.1 200 OK\r\n\r\n".to_vec();
    close.extend(std::iter::repeat_n(7u8, max + 1));
    assert_eq!(
        answer(&close, false, Asked::Request),
        Err(Failure::AnswerBodyTooLarge)
    );
    let mut chunks = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
    for _ in 0..=max / 4096 {
        chunks.extend_from_slice(b"1000\r\n");
        chunks.extend(std::iter::repeat_n(1u8, 4096));
        chunks.extend_from_slice(b"\r\n");
    }
    assert_eq!(
        answer(&chunks, false, Asked::Request),
        Err(Failure::AnswerBodyTooLarge)
    );
    let huge_chunk = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffff\r\n";
    assert_eq!(
        answer(huge_chunk, false, Asked::Request),
        Err(Failure::AnswerBodyTooLarge)
    );
    let long_head = format!("HTTP/1.1 200 OK\r\nA: {}\r\n", "x".repeat(bounds::HEAD));
    assert_eq!(
        answer(long_head.as_bytes(), false, Asked::Request),
        Err(Failure::AnswerHeadTooLarge)
    );
    let mut many = String::from("HTTP/1.1 200 OK\r\n");
    for i in 0..=bounds::FIELDS {
        many.push_str(&format!("F{i}: v\r\n"));
    }
    many.push_str("\r\n");
    assert_eq!(
        answer(many.as_bytes(), false, Asked::Request),
        Err(Failure::AnswerHeadTooLarge)
    );
}

#[test]
fn a_websocket_opens_by_an_absolute_upgrade() {
    // RFC 6455, section 1.3's example key.
    let key: [u8; 16] = *b"the sample nonce";
    assert_eq!(accept_for(&key), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    let t = Target::parse_websocket("wss://relay.example/v1/listen").unwrap();
    let protocols = vec!["siggy.v1".to_owned()];
    let head = upgrade_head(&t, &[field("Origin", "x")], &protocols, &key).unwrap();
    let (method, target, fields) = read_request(&head);
    assert_eq!(
        (method.as_str(), target.as_str()),
        ("GET", "https://relay.example/v1/listen")
    );
    for f in [
        ("Upgrade", "websocket"),
        ("Connection", "Upgrade"),
        ("Sec-WebSocket-Version", "13"),
        ("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ=="),
        ("Sec-WebSocket-Protocol", "siggy.v1"),
        ("Origin", "x"),
    ] {
        assert!(fields.contains(&(f.0.into(), f.1.into())), "{f:?}");
    }
    assert!(matches!(
        upgrade_head(&t, &[field("Sec-WebSocket-Key", "x")], &[], &key),
        Err(Failure::ForbiddenField(_))
    ));
    let ok = b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\nSec-WebSocket-Protocol: siggy.v1\r\n\r\n\x81\x02hi";
    let (a, used) = answer(ok, false, Asked::Upgrade).unwrap().unwrap();
    assert_eq!(
        check_upgrade(&a, &key, &protocols),
        Ok(Some("siggy.v1".into()))
    );
    let mut r = Receiver::new(&ok[used..]);
    assert_eq!(
        r.read(),
        Ok(Some(Received::Message(Message::Text("hi".into()))))
    );
    assert_eq!(
        check_upgrade(&a, &key, &[]),
        Err(Failure::BadUpgrade("a subprotocol not asked for"))
    );
    assert_eq!(
        check_upgrade(&a, &[0; 16], &protocols),
        Err(Failure::BadUpgrade("a wrong Sec-WebSocket-Accept"))
    );
    let refused =
        b"HTTP/1.1 403 Forbidden\r\nbramble-refused: not allowed\r\nContent-Length: 0\r\n\r\n";
    let (a, _) = answer(refused, false, Asked::Upgrade).unwrap().unwrap();
    assert_eq!(a.text("Bramble-Refused"), Some("not allowed"));
    assert_eq!(
        check_upgrade(&a, &key, &protocols),
        Err(Failure::Refused(403))
    );
}

#[test]
fn what_a_server_breaks_closes_with_its_code() {
    let cases: [(Vec<u8>, u16); 7] = [
        (vec![0x81 | 0x40, 0], 1002),
        (vec![0x81, 0x80, 0, 0, 0, 0], 1002),
        (server_frame(false, 9, b""), 1002),
        (server_frame(true, 0, b"x"), 1002),
        (server_frame(true, 3, b""), 1002),
        (server_frame(true, 1, &[0xff, 0xfe]), 1007),
        (server_frame(true, 8, &[0x03, 0xed]), 1002),
    ];
    for (bytes, code) in cases {
        let mut r = Receiver::new(&bytes);
        assert_eq!(r.read().map_err(|f| f.code), Err(code), "{bytes:?}");
    }
    let mut big = vec![0x82, 127];
    big.extend_from_slice(&((bounds::MESSAGE + 1) as u64).to_be_bytes());
    assert_eq!(
        Receiver::new(&big).read(),
        Err(Fault {
            code: 1009,
            why: "a frame too large"
        })
    );
    let mut two = server_frame(false, 2, &vec![0; bounds::MESSAGE]);
    two.extend(server_frame(true, 0, &[0]));
    assert_eq!(Receiver::new(&two).read().map_err(|f| f.code), Err(1009));
    assert_eq!(
        message_frame(&Message::Binary(vec![0; bounds::MESSAGE + 1]), [1, 2, 3, 4]),
        Err(Failure::MessageTooLarge)
    );
}

#[test]
fn control_frames_between_fragments() {
    let mut bytes = server_frame(false, 1, b"ab");
    bytes.extend(server_frame(true, 9, b"p"));
    bytes.extend(server_frame(true, 0, b"c"));
    bytes.extend(server_frame(true, 8, &[0x03, 0xe8, b'b', b'y', b'e']));
    let mut r = Receiver::new(&bytes);
    assert_eq!(r.read(), Ok(Some(Received::Ping(b"p".to_vec()))));
    assert_eq!(
        r.read(),
        Ok(Some(Received::Message(Message::Text("abc".into()))))
    );
    assert_eq!(
        r.read(),
        Ok(Some(Received::Close(Some(1000), "bye".into())))
    );
    assert_eq!(r.read(), Ok(None));
    let (fin, op, payload) = read_client_frame(&close_frame(1001, &"é".repeat(100), [9, 9, 9, 9]));
    assert!(fin && op == 8 && payload.len() <= 125);
    assert!(std::str::from_utf8(&payload[2..]).is_ok());
}

fn arb_message() -> impl Strategy<Value = Message> {
    prop_oneof![
        ".{0,300}".prop_map(Message::Text),
        proptest::collection::vec(any::<u8>(), 0..65_000).prop_map(Message::Binary),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A client's frame is the message, masked: a server unmasks it back.
    #[test]
    fn a_clients_frame_round_trips(m in arb_message(), mask in any::<[u8; 4]>()) {
        let f = message_frame(&m, mask).unwrap();
        let (fin, op, payload) = read_client_frame(&f);
        prop_assert!(fin);
        let back = match op {
            1 => Message::Text(String::from_utf8(payload).unwrap()),
            2 => Message::Binary(payload),
            _ => unreachable!(),
        };
        prop_assert_eq!(back, m);
    }

    /// A server's message, cut into fragments and fed in pieces of any size, is read whole once.
    #[test]
    fn a_servers_message_is_read_whole(
        m in arb_message(),
        cuts in proptest::collection::vec(1usize..5000, 0..4),
        piece in 1usize..9000,
    ) {
        let (op, payload) = match &m {
            Message::Text(t) => (1u8, t.as_bytes().to_vec()),
            Message::Binary(b) => (2, b.clone()),
        };
        let mut bytes = Vec::new();
        let mut rest = payload.as_slice();
        let mut first = true;
        for c in &cuts {
            let c = (*c).min(rest.len());
            let (a, b) = rest.split_at(c);
            bytes.extend(server_frame(false, if first { op } else { 0 }, a));
            first = false;
            rest = b;
        }
        bytes.extend(server_frame(true, if first { op } else { 0 }, rest));
        let mut r = Receiver::default();
        let mut got = Vec::new();
        for p in bytes.chunks(piece) {
            r.push(p);
            while let Some(x) = r.read().unwrap() {
                got.push(x);
            }
        }
        prop_assert_eq!(got, vec![Received::Message(m)]);
    }

    /// An answer cut anywhere is not read until it is whole, and then the same.
    #[test]
    fn an_answer_cut_anywhere(
        body in proptest::collection::vec(any::<u8>(), 0..3000),
        chunked in any::<bool>(),
        at in any::<prop::sample::Index>(),
    ) {
        let mut bytes = b"HTTP/1.1 200 OK\r\nX-A: 1\r\n".to_vec();
        if chunked {
            bytes.extend_from_slice(b"Transfer-Encoding: chunked\r\n\r\n");
            for c in body.chunks(700) {
                bytes.extend(format!("{:x}\r\n", c.len()).into_bytes());
                bytes.extend_from_slice(c);
                bytes.extend_from_slice(b"\r\n");
            }
            bytes.extend_from_slice(b"0\r\n\r\n");
        } else {
            bytes.extend(format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes());
            bytes.extend_from_slice(&body);
        }
        let cut = at.index(bytes.len());
        prop_assert_eq!(answer(&bytes[..cut], false, Asked::Request), Ok(None));
        prop_assert_eq!(answer(&bytes[..cut], true, Asked::Request), Err(Failure::CutShort));
        let (a, used) = answer(&bytes, false, Asked::Request).unwrap().unwrap();
        prop_assert_eq!(used, bytes.len());
        prop_assert_eq!((a.status, a.fields.len(), a.body), (200, 2, body));
    }

    /// No bytes from the proxy make the answer's reader or the frames' reader panic.
    #[test]
    fn no_bytes_panic(
        bytes in proptest::collection::vec(any::<u8>(), 0..600),
        ended in any::<bool>(),
        prefix in 0usize..4,
    ) {
        let heads: [&[u8]; 4] = [
            b"",
            b"HTTP/1.1 200 OK\r\n",
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            b"HTTP/1.1 101 Switching Protocols\r\n",
        ];
        let mut input = heads[prefix].to_vec();
        input.extend_from_slice(&bytes);
        for asked in [Asked::Request, Asked::Head, Asked::Upgrade] {
            let _ = answer(&input, ended, asked);
        }
        let mut r = Receiver::new(&bytes);
        while let Ok(Some(_)) = r.read() {}
    }
}

mod routing;
mod server_half;

/// The machine itself, and no name a stranger may have resolved to it.
#[test]
fn a_host_that_is_the_machine_itself() {
    let read = |v: &str| {
        crate::Host::read([v.as_bytes()].into_iter())
            .unwrap()
            .is_loopback()
    };
    for own in [
        "localhost:8023",
        "127.0.0.1:8023",
        "127.0.0.1",
        "[::1]:8023",
        "LOCALHOST:1",
    ] {
        assert!(read(own), "{own}");
    }
    for other in [
        "board.localhost:8023",
        "10.0.0.1:8023",
        "127.0.0.1.example:80",
        "example",
        "",
    ] {
        assert!(!read(other), "{other}");
    }
}
