//! The server's half, read against the client's: what one writes, the other reads back.

use std::prelude::rust_2024::*;
use std::{format, vec};

use proptest::prelude::*;

use super::{arb_message, field};
use crate::{
    Asked, Message, Received, Receiver, RequestTarget, Scheme, Target, accept_for, accept_for_text,
    answer, answer_head, bounds, check_switch, check_upgrade, close_frame, message_frame, request,
    request_head, request_or_tunnel, server, switch_head, upgrade_head,
};

fn target(url: &str) -> Target {
    Target::parse(url).unwrap()
}

#[test]
fn a_proxy_reads_what_a_client_writes() {
    let t = target("https://relay.example/v1/r/x/send?a=1");
    let head = request_head("POST", &t, &[field("x-proof", "abc")], 3).unwrap();
    let mut bytes = head.clone();
    bytes.extend_from_slice(b"abcrest");
    let (r, used) = request(&bytes).unwrap().unwrap();
    assert_eq!(used, head.len());
    assert_eq!(r.method, "POST");
    assert_eq!(r.target, RequestTarget::Absolute(t.clone()));
    assert_eq!(r.length, 3);
    assert_eq!(r.end_to_end(), vec![field("x-proof", "abc")]);
    assert_eq!((t.host(), t.port()), ("relay.example".to_owned(), 443));
    assert_eq!(r.websocket_key(), None);
    assert_eq!(request(&head[..head.len() - 1]), Ok(None));
}

#[test]
fn hosts_and_ports() {
    for (url, host, port) in [
        ("http://a.example/", "a.example", 80),
        ("https://A.Example:8443/x", "a.example", 8443),
        ("http://[fd00::1]:3128/", "[fd00::1]", 3128),
        ("https://[fd00::1]/", "[fd00::1]", 443),
        ("http://10.0.0.1:81", "10.0.0.1", 81),
    ] {
        let t = target(url);
        assert_eq!((t.host().as_str(), t.port()), (host, port), "{url}");
    }
    assert_eq!(Scheme::Https.as_str(), "https");
}

#[test]
fn an_origin_form_is_for_the_server_itself() {
    let (r, _) = request(b"GET /contact HTTP/1.1\r\nHost: x\r\n\r\n")
        .unwrap()
        .unwrap();
    assert_eq!(r.target, RequestTarget::Origin("/contact".to_owned()));
}

#[test]
fn what_a_server_refuses_and_with_what() {
    let big = vec![b'a'; bounds::HEAD + 1];
    let mut long = b"GET http://a.example/ HTTP/1.1\r\nx: ".to_vec();
    long.extend_from_slice(&big);
    long.extend_from_slice(b"\r\n\r\n");
    let mut many = b"GET http://a.example/ HTTP/1.1\r\n".to_vec();
    for i in 0..=bounds::FIELDS {
        many.extend_from_slice(format!("f{i}: v\r\n").as_bytes());
    }
    many.extend_from_slice(b"\r\n");
    let cases: [(&[u8], u16); 10] = [
        (&long, 400),
        (&many, 400),
        (b"CONNECT a.example:443 HTTP/1.1\r\n\r\n", 501),
        (
            b"POST http://a.example/ HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
            501,
        ),
        (
            b"POST http://a.example/ HTTP/1.1\r\nContent-Length: 65537\r\n\r\n",
            413,
        ),
        (
            b"POST http://a.example/ HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n",
            400,
        ),
        (b"GET ftp://a.example/ HTTP/1.1\r\n\r\n", 400),
        (b"GET http://u@a.example/ HTTP/1.1\r\n\r\n", 400),
        (b"GET http://a.example/ HTTP/1.0\r\n\r\n", 400),
        (b"GET http://a.example/ HTTP/1.1\r\n folded\r\n\r\n", 400),
    ];
    for (bytes, status) in cases {
        let got = request(bytes).map(|_| ()).map_err(|r| r.status);
        assert_eq!(got, Err(status), "{:?}", String::from_utf8_lossy(bytes));
    }
    // Past the head's bound before its end: refused without waiting for it.
    assert_eq!(request(&big).unwrap_err().status, 400);
}

#[test]
fn a_tunnels_connect_is_read_only_where_asked() {
    // Read as a tunnel's request by a server that relays tunnels (decision 0091), its name in lower
    // case; `request` and `request_within` still answer 501.
    let bytes =
        b"CONNECT API.Anthropic.com:443 HTTP/1.1\r\nHost: api.anthropic.com:443\r\n\r\nrest";
    assert_eq!(request(bytes).unwrap_err().status, 501);
    let (r, used) = request_or_tunnel(bytes, bounds::LARGE_BODY)
        .unwrap()
        .unwrap();
    assert_eq!(&bytes[used..], b"rest");
    assert_eq!(r.method, "CONNECT");
    assert_eq!(
        r.target,
        RequestTarget::Tunnel {
            host: "api.anthropic.com".to_owned(),
            port: 443
        }
    );
    let (r, _) = request_or_tunnel(b"CONNECT [2001:db8::1]:8443 HTTP/1.1\r\n\r\n", 0)
        .unwrap()
        .unwrap();
    assert_eq!(
        r.target,
        RequestTarget::Tunnel {
            host: "[2001:db8::1]".to_owned(),
            port: 8443
        }
    );
    // A request of another method is read as before.
    let (r, _) = request_or_tunnel(b"GET http://a.example/ HTTP/1.1\r\n\r\n", 0)
        .unwrap()
        .unwrap();
    assert_eq!(
        r.target,
        RequestTarget::Absolute(target("http://a.example/"))
    );
    for bad in [
        &b"CONNECT a.example HTTP/1.1\r\n\r\n"[..],
        b"CONNECT a.example:0 HTTP/1.1\r\n\r\n",
        b"CONNECT a.example:0443 HTTP/1.1\r\n\r\n",
        b"CONNECT a.example:65536 HTTP/1.1\r\n\r\n",
        b"CONNECT :443 HTTP/1.1\r\n\r\n",
        b"CONNECT a_b.example:443 HTTP/1.1\r\n\r\n",
        b"CONNECT http://a.example:443 HTTP/1.1\r\n\r\n",
        b"CONNECT /a HTTP/1.1\r\n\r\n",
        b"CONNECT [::ffff:1.2.3.4:443 HTTP/1.1\r\n\r\n",
        b"connect a.example:443 HTTP/1.1\r\n\r\n",
        b"CONNECT a.example:443 HTTP/1.1\r\nContent-Length: 1\r\n\r\nx",
    ] {
        let got = request_or_tunnel(bad, bounds::LARGE_BODY).map(|_| ());
        assert_eq!(
            got.map_err(|r| r.status),
            Err(400),
            "{:?}",
            String::from_utf8_lossy(bad)
        );
    }
}

#[test]
fn a_tunnels_answer_ends_at_its_head() {
    // A 2xx to a CONNECT ends at its head: what follows is the tunnel's first bytes.
    let bytes = b"HTTP/1.1 200 Connection established\r\n\r\n\x16\x03\x01";
    let (a, used) = answer(bytes, false, Asked::Tunnel).unwrap().unwrap();
    assert_eq!(a.status, 200);
    assert_eq!(&bytes[used..], b"\x16\x03\x01");
    // A refusal is read whole, as any answer.
    let refused = b"HTTP/1.1 403 Forbidden\r\nContent-Length: 2\r\n\r\nno";
    let (a, used) = answer(refused, false, Asked::Tunnel).unwrap().unwrap();
    assert_eq!(
        (a.status, a.body.as_slice(), used),
        (403, &b"no"[..], refused.len())
    );
    assert_eq!(answer(&refused[..40], false, Asked::Tunnel), Ok(None));
}

#[test]
fn hop_by_hop_fields_are_not_passed_on() {
    let (r, _) = request(
        b"GET http://a.example/ HTTP/1.1\r\nHost: a.example\r\nConnection: close, x-hop\r\n\
          X-Hop: 1\r\nKeep-Alive: 5\r\nProxy-Authorization: no\r\nAccept: */*\r\n\r\n",
    )
    .unwrap()
    .unwrap();
    assert_eq!(r.end_to_end(), vec![field("Accept", "*/*")]);
}

#[test]
fn a_websocket_both_ways() {
    let key = [9u8; 16];
    let protocols = vec!["one".to_owned(), "two".to_owned()];
    let t = Target::parse_websocket("wss://relay.example/v1/r/x/connect").unwrap();
    let head = upgrade_head(&t, &[field("x-proof", "p")], &protocols, &key).unwrap();
    let (r, _) = request(&head).unwrap().unwrap();
    let sent = r.websocket_key().unwrap().to_owned();
    assert!(r.upgrade());
    assert_eq!(r.protocols(), protocols);
    assert_eq!(r.end_to_end(), vec![field("x-proof", "p")]);
    let switch = switch_head(&sent, Some("two"));
    let (a, used) = answer(&switch, false, Asked::Upgrade).unwrap().unwrap();
    assert_eq!(used, switch.len());
    assert_eq!(
        check_upgrade(&a, &key, &protocols),
        Ok(Some("two".to_owned()))
    );
    assert_eq!(
        check_switch(&a, &sent, &protocols),
        Ok(Some("two".to_owned()))
    );
    assert_eq!(accept_for(&key), accept_for_text(&sent));
    // Frames: the client's masked, read by the server; the server's plain, read by the client.
    let hi = message_frame(&Message::Text("hi".into()), [1, 2, 3, 4]).unwrap();
    let mut at_server = Receiver::from_client(&hi);
    assert_eq!(
        at_server.read(),
        Ok(Some(Received::Message(Message::Text("hi".into()))))
    );
    at_server.push(&close_frame(1000, "bye", [5; 4]));
    assert_eq!(
        at_server.read(),
        Ok(Some(Received::Close(Some(1000), "bye".into())))
    );
    let mut at_client = Receiver::new(&server::close_frame(1009, "too large"));
    assert_eq!(
        at_client.read(),
        Ok(Some(Received::Close(Some(1009), "too large".into())))
    );
    // Each end refuses the other's framing.
    let plain = server::message_frame(&Message::Binary(vec![1])).unwrap();
    assert_eq!(Receiver::from_client(&plain).read().unwrap_err().code, 1002);
    let masked = message_frame(&Message::Binary(vec![1]), [7; 4]).unwrap();
    assert_eq!(Receiver::new(&masked).read().unwrap_err().code, 1002);
    assert_eq!(
        Receiver::new(&server::pong_frame(b"p")).read(),
        Ok(Some(Received::Pong))
    );
}

#[test]
fn a_key_that_is_not_sixteen_bytes_is_no_websocket() {
    for key in [
        "",
        "abc",
        "AAAAAAAAAAAAAAAAAAAAAAAA",
        "AAAAAAAAAAAAAAAAAAAAA*==",
    ] {
        let text = format!(
            "GET http://a.example/ HTTP/1.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: {key}\r\n\r\n"
        );
        let (r, _) = request(text.as_bytes()).unwrap().unwrap();
        assert_eq!(r.websocket_key(), None, "{key}");
        assert!(r.upgrade());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// An answer a server writes is read back whole by the client: status, fields, body.
    #[test]
    fn an_answer_round_trips(
        status in prop_oneof![Just(200u16), Just(204), Just(403), Just(502), 200u16..599],
        value in "[a-z0-9]{0,40}",
        body in proptest::collection::vec(any::<u8>(), 0..2000),
    ) {
        let fields = vec![field("x-a", &value)];
        let mut bytes = answer_head(status, &fields, body.len());
        let has_body = !matches!(status, 204 | 304);
        if has_body {
            bytes.extend_from_slice(&body);
        }
        let (a, used) = answer(&bytes, false, Asked::Request).unwrap().unwrap();
        prop_assert_eq!(used, bytes.len());
        prop_assert_eq!(a.status, status);
        prop_assert_eq!(a.text("x-a"), Some(value.as_str()));
        let expect = if has_body { body } else { Vec::new() };
        prop_assert_eq!(a.body, expect);
    }

    /// A client's messages, fed to the server's reader in pieces of any size, come out whole and
    /// in order; the server's come out at the client's.
    #[test]
    fn messages_both_ways(
        m in arb_message(),
        mask in any::<[u8; 4]>(),
        cut in 1usize..70_000,
    ) {
        let mut bytes = message_frame(&m, mask).unwrap();
        bytes.extend(message_frame(&m, mask).unwrap());
        let mut r = Receiver::from_client(&[]);
        let mut got = Vec::new();
        for piece in bytes.chunks(cut) {
            r.push(piece);
            while let Some(x) = r.read().unwrap() {
                got.push(x);
            }
        }
        prop_assert_eq!(got, vec![Received::Message(m.clone()), Received::Message(m.clone())]);
        prop_assert_eq!(r.buffered(), 0);
        let mut c = Receiver::new(&server::message_frame(&m).unwrap());
        prop_assert_eq!(c.read().unwrap(), Some(Received::Message(m)));
    }

    /// No bytes from a client make the request's reader or the client frames' reader panic, and
    /// whatever it reads as a request it reads within the bounds.
    #[test]
    fn no_bytes_from_a_client_panic(
        bytes in proptest::collection::vec(any::<u8>(), 0..600),
        prefix in 0usize..3,
    ) {
        let heads: [&[u8]; 3] = [
            b"",
            b"GET http://a.example/ HTTP/1.1\r\n",
            b"GET http://a.example/ HTTP/1.1\r\nUpgrade: websocket\r\nConnection: upgrade\r\n",
        ];
        let mut input = heads[prefix].to_vec();
        input.extend_from_slice(&bytes);
        if let Ok(Some((r, used))) = request(&input) {
            prop_assert!(used <= bounds::HEAD);
            prop_assert!(r.length <= bounds::REQUEST_BODY);
            let _ = (r.websocket_key(), r.protocols(), r.end_to_end());
        }
        let mut f = Receiver::from_client(&bytes);
        while let Ok(Some(_)) = f.read() {}
    }
}
