//! What a router reads of a request: whom its `Host` names, and the head it passes on.

use std::prelude::rust_2024::*;
use std::{format, vec};

use proptest::prelude::*;

use crate::{Ending, Host, HostFault, Picked, bounds, request, request_to_relay};

const LOCAL: Ending = Ending::Under("local");
const DEVICE: Ending = Ending::Under("localhost");

fn host(text: &str) -> Host {
    Host::read([text.as_bytes()].into_iter()).unwrap()
}

#[test]
fn a_name_is_picked_by_the_endings_the_caller_takes() {
    for (text, want) in [
        ("board.localhost", Picked::Label("board", DEVICE)),
        ("BOARD.LocalHost:47080", Picked::Label("board", DEVICE)),
        ("localhost:47080", Picked::Itself("localhost")),
        ("a.board.localhost", Picked::Below("localhost")),
        (".localhost", Picked::Below("localhost")),
        ("board.localhost.", Picked::Elsewhere),
        ("board.localhost.evil.example", Picked::Elsewhere),
        ("boardlocalhost", Picked::Elsewhere),
        ("board.local", Picked::Elsewhere),
        ("127.0.0.1:47080", Picked::Elsewhere),
        ("[::1]:47080", Picked::Elsewhere),
        ("", Picked::Elsewhere),
    ] {
        assert_eq!(host(text).pick(&[DEVICE]), want, "{text}");
    }
    assert_eq!(host("a.local").pick(&[]), Picked::Elsewhere);
    // Several endings: the one that takes the name says so.
    let several = [LOCAL, DEVICE, Ending::Bare];
    for (text, want) in [
        ("a.local", Picked::Label("a", LOCAL)),
        ("a.localhost", Picked::Label("a", DEVICE)),
        ("a.b.local", Picked::Below("local")),
        ("web:80", Picked::Label("web", Ending::Bare)),
        ("local", Picked::Label("local", Ending::Bare)),
        ("web.evil.example", Picked::Elsewhere),
        ("web.", Picked::Elsewhere),
        ("", Picked::Elsewhere),
        // An address is no label, whichever way it is written.
        ("10.0.0.1:80", Picked::Elsewhere),
        ("[fd00::1]:80", Picked::Elsewhere),
        ("[fd00::1]", Picked::Elsewhere),
        ("fd00::1", Picked::Elsewhere),
        ("::1", Picked::Elsewhere),
    ] {
        assert_eq!(host(text).pick(&several), want, "{text}");
    }
}

#[test]
fn the_roots_dot_and_the_port() {
    let h = host("board.localhost.:47080");
    assert_eq!(h.port(), Some(47080));
    assert_eq!(h.clone().pick(&[DEVICE]), Picked::Elsewhere);
    assert_eq!(
        h.without_root().pick(&[DEVICE]),
        Picked::Label("board", DEVICE)
    );
    assert_eq!(
        host("localhost..").without_root().pick(&[DEVICE]),
        Picked::Elsewhere
    );
    for no_port in ["localhost", "localhost:", "localhost:x", "localhost:65536"] {
        assert_eq!(host(no_port).port(), None, "{no_port}");
    }
}

#[test]
fn one_field_names_the_host() {
    let read = |values: &[&'static [u8]]| Host::read(values.iter().copied());
    assert_eq!(read(&[]), Err(HostFault::None));
    assert_eq!(read(&[b"localhost", b"localhost"]), Err(HostFault::Several));
}

/// The head passed on for `head`, as text.
fn relayed(head: &str) -> String {
    let (r, taken) = request_to_relay(head.as_bytes()).unwrap().unwrap();
    assert_eq!(taken, head.len());
    String::from_utf8(r.relayed().unwrap()).unwrap()
}

#[test]
fn a_head_is_passed_on_to_be_answered_once() {
    assert_eq!(
        relayed(
            "POST /a?b=1 HTTP/1.1\r\nHost: board.localhost:47080\r\nConnection: keep-alive, X-Mine\r\n\
             Keep-Alive: timeout=5\r\nX-Mine: 1\r\nTE: trailers\r\nCookie: a=b\r\nExpect: 100-continue\r\n\
             Transfer-Encoding: chunked\r\nUpgrade: h2c\r\n\r\n"
        ),
        "POST /a?b=1 HTTP/1.1\r\nHost: board.localhost:47080\r\nCookie: a=b\r\n\
         Expect: 100-continue\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
    );
    // A `Connection` that names what frames the body, or the host, hides neither.
    let kept = relayed(
        "PUT / HTTP/1.1\r\nHost: a.localhost\r\nContent-Length: 9999999999999\r\n\
         Connection: content-length, host\r\n\r\n",
    );
    assert_eq!(
        kept,
        "PUT / HTTP/1.1\r\nHost: a.localhost\r\nContent-Length: 9999999999999\r\nConnection: close\r\n\r\n"
    );
}

#[test]
fn a_websockets_handshake_stays_one() {
    let shake = "GET /live HTTP/1.1\r\nHost: a.localhost\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
                 Sec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: chat\r\n";
    let out = relayed(&format!(
        "{shake}Upgrade: websocket\r\nConnection: keep-alive, Upgrade\r\n\r\n"
    ));
    assert_eq!(
        out,
        format!("{shake}Connection: Upgrade\r\nUpgrade: websocket\r\n\r\n")
    );
    let (read, _) = request(out.as_bytes()).unwrap().unwrap();
    assert!(read.websocket_key().is_some());
}

#[test]
fn a_head_that_is_not_passed_on() {
    let status = |fields: &str| {
        let head = format!("POST / HTTP/1.1\r\nHost: a.localhost\r\n{fields}\r\n");
        request_to_relay(head.as_bytes()).unwrap_err().status
    };
    assert_eq!(
        status("Content-Length: 3\r\nTransfer-Encoding: chunked\r\n"),
        400
    );
    assert_eq!(status("Content-Length: 3\r\nContent-Length: 4\r\n"), 400);
    assert_eq!(status(&format!("X: {}\r\n", "x".repeat(bounds::HEAD))), 400);
    let tunnel = b"CONNECT a.localhost:80 HTTP/1.1\r\nHost: a.localhost\r\n\r\n";
    assert_eq!(request_to_relay(tunnel).unwrap_err().status, 501);
    // For a proxy, not for the one asked.
    let absolute = b"GET http://a.localhost/ HTTP/1.1\r\nHost: a.localhost\r\n\r\n";
    let (r, _) = request_to_relay(absolute).unwrap().unwrap();
    assert_eq!(r.relayed(), None);
}

proptest! {
    /// Only a name one label below the ending is its; whatever else a `Host` says, no label.
    #[test]
    fn nothing_but_a_label_and_the_ending(bytes in proptest::collection::vec(any::<u8>(), 0..40), tail in 0usize..4) {
        let mut value = bytes;
        value.extend_from_slice([&b""[..], b".localhost", b".localhost.", b".localhost:80"][tail]);
        let h = Host::read([value.as_slice()].into_iter()).unwrap();
        if let Picked::Label(label, _) = h.pick(&[DEVICE]) {
            prop_assert!(!label.is_empty() && !label.contains(['.', ':']));
            let text = std::str::from_utf8(&value).unwrap().trim().to_ascii_lowercase();
            let name = text.split(':').next().unwrap();
            prop_assert_eq!(name, format!("{label}.localhost"));
        }
    }

    /// Any head read is passed on as a head that reads the same: method, target, host and framing.
    #[test]
    fn what_is_passed_on_reads_the_same(
        named in proptest::sample::subsequence(vec!["host", "content-length", "x-a", "close"], 0..4),
        value in "[ -~]{0,20}",
        body in proptest::option::of(0u64..u64::MAX / 2),
    ) {
        let length = body.map(|n| format!("Content-Length: {n}\r\n")).unwrap_or_default();
        let head = format!(
            "PUT /x HTTP/1.1\r\nHost: a.localhost\r\nX-A: {value}\r\nX-B: {value}\r\n{length}Connection: {}\r\n\r\n",
            named.join(",")
        );
        let (r, _) = request_to_relay(head.as_bytes()).unwrap().unwrap();
        let out = r.relayed().unwrap();
        let (again, taken) = request_to_relay(&out).unwrap().unwrap();
        prop_assert_eq!(taken, out.len());
        prop_assert_eq!((&again.method, &again.target), (&r.method, &r.target));
        for name in ["host", "content-length", "x-b"] {
            prop_assert!(again.values(name).eq(r.values(name)), "{}", name);
        }
        prop_assert_eq!(again.values("x-a").count(), usize::from(!named.contains(&"x-a")));
        prop_assert_eq!(again.values("connection").collect::<Vec<_>>(), vec![b"close"]);
    }

    /// No bytes make the reader panic.
    #[test]
    fn no_head_panics(bytes in proptest::collection::vec(any::<u8>(), 0..300), at in 0usize..3) {
        let mut head = [&b""[..], b"GET / HTTP/1.1\r\n", b"GET / HTTP/1.1\r\nHost: "][at].to_vec();
        head.extend_from_slice(&bytes);
        head.extend_from_slice(b"\r\n\r\n");
        if let Ok(Some((r, _))) = request_to_relay(&head) {
            let _ = r.relayed();
            let _ = Host::read(r.values("host")).map(|h| h.without_root().pick(&[DEVICE]) == Picked::Elsewhere);
        }
    }
}
