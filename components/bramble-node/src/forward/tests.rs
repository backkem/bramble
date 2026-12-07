//! The out side's laws: who may ask, what the rules let out, what comes back (never a
//! `bramble-refused` from outside), the two endpoints, a WebSocket relayed both ways, every
//! bound, and no bytes from a device or from the edge that make it panic.

use std::net::{IpAddr, SocketAddr};

use bramble_gossip::Time;
use bramble_http_wire::{
    self as wire, Asked, Message, Received, Receiver, Target, accept_for_text, server,
};
use proptest::prelude::*;

use super::{Ctx, Forward, MAX_AT_ONCE, Rule, Setup};
use bramble_store::ObjectHash;

use crate::clients::ClientId;
use crate::config::NodeConfig;
use crate::host::Effect;

const MEETING: &str = "169.254.1.2";
const OTHER: &str = "169.254.1.4";
const EDGE: &str = "169.254.1.3:3128";
const CONTACT: &str = "0101010101010101010101010101010101010101010101010101010101010101\
                       @[fd62:7261:6d00::1]:7000 via 203.0.113.1:6081";

struct Harness {
    forward: Forward,
    now: u64,
    seed: u64,
    contact: Option<String>,
    held: Vec<ObjectHash>,
    effects: Vec<Effect>,
    commands: Vec<String>,
}

fn harness(edge: bool) -> Harness {
    Harness {
        forward: Forward::new(Setup {
            listen: "169.254.1.1:3128".parse().unwrap(),
            edge: edge.then(|| EDGE.parse().unwrap()),
            rules: vec![Rule::parse(&format!("{MEETING} https://relay.example")).unwrap()],
        }),
        now: 1_000,
        seed: 7,
        contact: Some(CONTACT.to_owned()),
        held: Vec::new(),
        effects: Vec::new(),
        commands: Vec::new(),
    }
}

fn from(ip: &str) -> SocketAddr {
    SocketAddr::new(ip.parse().unwrap(), 40_000)
}

impl Harness {
    fn with<R>(&mut self, g: impl FnOnce(&mut Forward, &mut Ctx<'_>) -> R) -> R {
        let mut seed = self.seed;
        let mut random = |bytes: &mut [u8]| {
            for b in bytes {
                seed = seed
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                *b = (seed >> 33) as u8;
            }
        };
        let all = self.held.clone();
        let held = move || all.clone();
        let mut cx = Ctx {
            now: Time::from_millis(self.now),
            contact: self.contact.clone(),
            held: &held,
            random: &mut random,
            effects: Vec::new(),
            commands: Vec::new(),
        };
        let r = g(&mut self.forward, &mut cx);
        let (effects, commands) = (cx.effects, cx.commands);
        self.effects.extend(effects);
        self.commands.extend(commands);
        self.seed = seed;
        r
    }

    fn accept(&mut self, ip: &str) -> ClientId {
        self.with(|f, cx| f.accepted(cx, from(ip)))
    }

    fn send(&mut self, id: ClientId, bytes: &[u8]) {
        self.with(|f, cx| f.bytes(cx, id, bytes));
    }

    /// The bytes written to `id` so far, each write then reported done.
    fn written_to(&mut self, id: ClientId) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let mut count = 0;
            self.effects.retain(|e| match e {
                Effect::ClientWrite { client, bytes } if *client == id => {
                    out.extend_from_slice(bytes);
                    count += 1;
                    false
                }
                _ => true,
            });
            if count == 0 {
                return out;
            }
            for _ in 0..count {
                self.with(|f, cx| f.written(cx, id));
            }
        }
    }

    /// The connection asked for to the edge device, reported up.
    fn edge_up(&mut self) -> ClientId {
        let up = self
            .effects
            .iter()
            .find_map(|e| match e {
                Effect::ClientConnect { client, to, .. } if *to == EDGE.parse().unwrap() => {
                    Some(*client)
                }
                _ => None,
            })
            .expect("a connection to the edge device");
        self.with(|f, cx| f.connected(cx, up));
        up
    }

    fn lines(&self) -> Vec<String> {
        self.effects
            .iter()
            .filter_map(|e| match e {
                Effect::Print(l) => Some(l.trim_end().to_owned()),
                _ => None,
            })
            .collect()
    }

    fn closed(&self, id: ClientId) -> bool {
        self.effects.iter().any(|e| {
            matches!(e, Effect::ClientClose { client } | Effect::ClientDrop { client } if *client == id)
        })
    }
}

fn read_answer(bytes: &[u8]) -> wire::Answer {
    wire::answer(bytes, true, Asked::Request)
        .unwrap()
        .unwrap()
        .0
}

fn get(url: &str) -> Vec<u8> {
    wire::request_head("GET", &Target::parse(url).unwrap(), &[], 0).unwrap()
}

#[test]
fn a_request_no_rule_names_is_refused_by_the_box() {
    let mut h = harness(true);
    for (ip, url) in [
        (OTHER, "https://relay.example/v1/info"),
        (MEETING, "https://other.example/"),
        (MEETING, "http://relay.example/v1/info"),
        (MEETING, "https://relay.example:8443/v1/info"),
    ] {
        let id = h.accept(ip);
        h.send(id, &get(url));
        let a = read_answer(&h.written_to(id));
        assert_eq!(a.status, 403, "{ip} {url}");
        assert_eq!(a.text("bramble-refused"), Some("not allowed"));
        assert!(h.closed(id));
    }
    let lines = h.lines();
    assert_eq!(lines.len(), 4);
    assert!(lines[0].starts_with("http-out device=169.254.1.4 method=GET"));
    assert!(lines[0].contains("target=https://relay.example:443 refused=not\\x20allowed"));
    // Never a path, a query or a field.
    assert!(lines.iter().all(|l| !l.contains("/v1")));
}

#[test]
fn only_the_system_segment_may_ask() {
    let mut h = harness(true);
    h.held = vec![ObjectHash::from_bytes([9; 32])];
    for ip in ["10.0.0.9", "fd62:7261:6d00::2", "203.0.113.7"] {
        // Refused at the connection, before a byte is read: the endpoints included.
        let id = h.accept(ip);
        h.send(id, b"GET /held HTTP/1.1\r\n\r\n");
        let written = h.written_to(id);
        let a = read_answer(&written);
        assert_eq!(a.status, 403);
        assert_eq!(a.text("bramble-refused"), Some("not on the system segment"));
        assert!(!String::from_utf8_lossy(&written).contains("0909"));
    }
    assert!(super::on_system_segment("169.254.1.9".parse().unwrap()));
    assert!(!super::on_system_segment(IpAddr::from([10, 0, 0, 1])));
}

#[test]
fn a_box_without_a_way_out_answers_502() {
    let mut h = harness(false);
    let id = h.accept(MEETING);
    h.send(id, &get("https://relay.example/v1/info"));
    assert_eq!(read_answer(&h.written_to(id)).status, 502);
    assert!(
        h.lines()[0].contains("status=502 reason=no\\x20way\\x20out"),
        "{:?}",
        h.lines()
    );
}

#[test]
fn an_allowed_request_goes_to_the_edge_and_its_answer_comes_back_clean() {
    let mut h = harness(true);
    let id = h.accept(MEETING);
    let head = wire::request_head(
        "POST",
        &Target::parse("https://relay.example/v1/r/x/ring").unwrap(),
        &[("x-proof".to_owned(), b"p".to_vec())],
        3,
    )
    .unwrap();
    h.send(id, &head);
    assert!(
        !h.effects
            .iter()
            .any(|e| matches!(e, Effect::ClientConnect { .. })),
        "the body first"
    );
    h.send(id, b"abc");
    let up = h.edge_up();
    let sent = h.written_to(up);
    let (r, used) = wire::request(&sent).unwrap().unwrap();
    assert_eq!(
        r.target,
        wire::RequestTarget::Absolute(Target::parse("https://relay.example/v1/r/x/ring").unwrap())
    );
    assert_eq!(r.end_to_end(), vec![("x-proof".to_owned(), b"p".to_vec())]);
    assert_eq!(&sent[used..], b"abc");
    // The answer: chunked, with a forged refusal and a field of its connection.
    h.send(
        up,
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nbramble-refused: forged\r\n\
          BRAMBLE-REFUSED: again\r\nKeep-Alive: 5\r\nx-relay: yes\r\n\r\n2\r\nok\r\n0\r\n\r\n",
    );
    let a = read_answer(&h.written_to(id));
    assert_eq!((a.status, a.body.as_slice()), (200, &b"ok"[..]));
    assert_eq!(a.text("bramble-refused"), None);
    assert_eq!(a.text("keep-alive"), None);
    assert_eq!(a.text("x-relay"), Some("yes"));
    assert!(h.closed(up) && h.closed(id));
    let line = h.lines().pop().unwrap();
    assert!(line.starts_with("http-out device=169.254.1.2 method=POST target=https://relay.example:443 status=200 bytes=2/3 ms="), "{line}");
}

#[test]
fn a_refusal_from_outside_is_no_refusal_of_the_box() {
    let mut h = harness(true);
    let id = h.accept(MEETING);
    h.send(id, &get("https://relay.example/v1/info"));
    let up = h.edge_up();
    h.written_to(up);
    h.send(
        up,
        b"HTTP/1.1 403 Forbidden\r\nbramble-refused: not allowed\r\nContent-Length: 0\r\n\r\n",
    );
    let a = read_answer(&h.written_to(id));
    assert_eq!((a.status, a.text("bramble-refused")), (403, None));
}

#[test]
fn what_the_edge_breaks_is_502_and_silence_is_504() {
    let mut h = harness(true);
    let id = h.accept(MEETING);
    h.send(id, &get("https://relay.example/v1/info"));
    let up = h.edge_up();
    h.send(up, b"not http\r\n\r\n");
    assert_eq!(read_answer(&h.written_to(id)).status, 502);
    // A connection that fails.
    let id = h.accept(MEETING);
    h.send(id, &get("https://relay.example/v1/info"));
    let up = h
        .effects
        .iter()
        .rev()
        .find_map(|e| match e {
            Effect::ClientConnect { client, .. } => Some(*client),
            _ => None,
        })
        .unwrap();
    h.with(|f, cx| f.connect_failed(cx, up));
    assert_eq!(read_answer(&h.written_to(id)).status, 502);
    // No answer within the bound.
    let id = h.accept(MEETING);
    h.send(id, &get("https://relay.example/v1/info"));
    let up = h.edge_up();
    h.written_to(up);
    h.now += super::ANSWER_TIME;
    h.with(|f, cx| f.tick(cx));
    assert_eq!(read_answer(&h.written_to(id)).status, 504);
    assert!(h.closed(up));
}

#[test]
fn the_bounds_of_a_request() {
    let mut h = harness(true);
    // A head that never ends.
    let id = h.accept(MEETING);
    h.send(id, b"GET https://relay.example/ HTTP/1.1\r\n");
    assert_eq!(
        h.forward.next_deadline(),
        Some(Time::from_millis(1_000 + super::HEAD_TIME))
    );
    h.now += super::HEAD_TIME;
    h.with(|f, cx| f.tick(cx));
    assert_eq!(read_answer(&h.written_to(id)).status, 408);
    // A body past its bound, refused before it is read.
    let id = h.accept(MEETING);
    h.send(
        id,
        b"POST https://relay.example/ HTTP/1.1\r\nContent-Length: 65537\r\n\r\n",
    );
    assert_eq!(read_answer(&h.written_to(id)).status, 413);
    // CONNECT.
    let id = h.accept(MEETING);
    h.send(id, b"CONNECT relay.example:443 HTTP/1.1\r\n\r\n");
    assert_eq!(read_answer(&h.written_to(id)).status, 501);
    // Too many at once.
    let mut h = harness(true);
    for _ in 0..MAX_AT_ONCE {
        h.accept(MEETING);
    }
    let id = h.accept(MEETING);
    assert_eq!(read_answer(&h.written_to(id)).status, 503);
}

#[test]
fn the_meeting_devices_two_endpoints() {
    let mut h = harness(true);
    for head in [
        &b"GET /contact HTTP/1.1\r\n\r\n"[..],
        &b"GET http://169.254.1.1:3128/contact HTTP/1.1\r\n\r\n"[..],
    ] {
        let id = h.accept(MEETING);
        h.send(id, head);
        let a = read_answer(&h.written_to(id));
        assert_eq!((a.status, a.body.as_slice()), (200, CONTACT.as_bytes()));
    }
    // A contact given, its body in two reads.
    let id = h.accept(MEETING);
    let head = format!(
        "POST http://169.254.1.1:3128/contact HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
        CONTACT.len()
    );
    h.send(id, head.as_bytes());
    h.send(id, &CONTACT.as_bytes()[..10]);
    assert!(h.written_to(id).is_empty());
    h.send(id, &CONTACT.as_bytes()[10..]);
    assert_eq!(read_answer(&h.written_to(id)).status, 202);
    assert_eq!(h.commands, vec![format!("contact {CONTACT}")]);
    // Not a contact; nothing else; a box with no contact.
    let id = h.accept(MEETING);
    h.send(
        id,
        b"POST /contact HTTP/1.1\r\nContent-Length: 5\r\n\r\nclaim",
    );
    assert_eq!(read_answer(&h.written_to(id)).status, 400);
    for head in [
        &b"GET /stats HTTP/1.1\r\n\r\n"[..],
        &b"DELETE /contact HTTP/1.1\r\n\r\n"[..],
    ] {
        let id = h.accept(MEETING);
        h.send(id, head);
        assert_eq!(read_answer(&h.written_to(id)).status, 404);
    }
    assert_eq!(h.commands.len(), 1, "no power beyond `contact`");
    h.contact = None;
    let id = h.accept(OTHER);
    h.send(id, b"GET /contact HTTP/1.1\r\n\r\n");
    assert_eq!(read_answer(&h.written_to(id)).status, 404);
    assert!(
        h.lines()
            .iter()
            .any(|l| l == "node-contact device=169.254.1.4 asked=read status=404")
    );
}

/// `GET /held` (decision 0067, section 11.12, a stopgap): what the box holds, one hash per line,
/// ascending as given, nothing when it holds nothing; never a line on the journal.
#[test]
fn the_held_endpoint_says_what_the_box_holds() {
    let mut h = harness(true);
    let id = h.accept(MEETING);
    h.send(id, b"GET http://169.254.1.1:3128/held HTTP/1.1\r\n\r\n");
    let a = read_answer(&h.written_to(id));
    assert_eq!((a.status, a.body.as_slice()), (200, &b""[..]));
    h.held = vec![
        ObjectHash::from_bytes([0x0a; 32]),
        ObjectHash::from_bytes([0xb0; 32]),
    ];
    let id = h.accept(MEETING);
    h.send(id, b"GET /held HTTP/1.1\r\n\r\n");
    let a = read_answer(&h.written_to(id));
    assert_eq!(a.status, 200);
    assert_eq!(
        String::from_utf8(a.body).unwrap(),
        format!("{}\n{}\n", "0a".repeat(32), "b0".repeat(32))
    );
    let id = h.accept(MEETING);
    h.send(id, b"POST /held HTTP/1.1\r\nContent-Length: 0\r\n\r\n");
    assert_eq!(read_answer(&h.written_to(id)).status, 404);
    assert!(h.lines().iter().all(|l| !l.contains("held")));
}

/// A WebSocket from the meeting through the out side to the edge: its two handshakes, then
/// messages both ways. Returns the harness, the device's connection and the edge's.
fn open_socket() -> (Harness, ClientId, ClientId) {
    let mut h = harness(true);
    let id = h.accept(MEETING);
    let t = Target::parse_websocket("wss://relay.example/v1/r/x/connect").unwrap();
    let key = [3u8; 16];
    let protocols = vec!["p1".to_owned()];
    h.send(id, &wire::upgrade_head(&t, &[], &protocols, &key).unwrap());
    let up = h.edge_up();
    let (r, _) = wire::request(&h.written_to(up)).unwrap().unwrap();
    let ours = r.websocket_key().unwrap().to_owned();
    assert_ne!(
        ours,
        wire::request(&wire::upgrade_head(&t, &[], &protocols, &key).unwrap())
            .unwrap()
            .unwrap()
            .0
            .websocket_key()
            .unwrap()
    );
    let mut switch = wire::switch_head(&ours, Some("p1"));
    switch.extend(server::message_frame(&Message::Text("early".into())).unwrap());
    h.send(up, &switch);
    let down = h.written_to(id);
    let (a, used) = wire::answer(&down, false, Asked::Upgrade).unwrap().unwrap();
    assert_eq!(
        wire::check_upgrade(&a, &key, &protocols),
        Ok(Some("p1".to_owned()))
    );
    let mut at_device = Receiver::new(&down[used..]);
    assert_eq!(
        at_device.read(),
        Ok(Some(Received::Message(Message::Text("early".into()))))
    );
    assert!(h.lines().iter().any(|l| {
        l.starts_with("ws-out device=169.254.1.2 target=https://relay.example:443 status=101")
    }));
    (h, id, up)
}

#[test]
fn a_websocket_is_relayed_both_ways() {
    let (mut h, id, up) = open_socket();
    h.send(
        id,
        &wire::message_frame(&Message::Binary(vec![1, 2, 3]), [9; 4]).unwrap(),
    );
    let mut at_edge = Receiver::from_client(&h.written_to(up));
    assert_eq!(
        at_edge.read(),
        Ok(Some(Received::Message(Message::Binary(vec![1, 2, 3]))))
    );
    // The edge closes: both ends get a close, the line says how many went each way.
    h.send(up, &server::close_frame(1000, "done"));
    let mut at_device = Receiver::new(&h.written_to(id));
    assert_eq!(
        at_device.read(),
        Ok(Some(Received::Close(Some(1000), "done".into())))
    );
    let mut at_edge = Receiver::from_client(&h.written_to(up));
    assert_eq!(
        at_edge.read(),
        Ok(Some(Received::Close(Some(1000), "done".into())))
    );
    let line = h.lines().pop().unwrap();
    assert_eq!(
        line,
        "ws-out device=169.254.1.2 target=https://relay.example:443 closed=1000 messages=1/1"
    );
    assert!(h.closed(id) && h.closed(up));
}

#[test]
fn a_message_past_the_bound_closes_both_ways_with_1009() {
    let (mut h, id, up) = open_socket();
    let big = Message::Binary(vec![0; wire::bounds::MESSAGE]);
    let mut frame = wire::message_frame(&big, [1; 4]).unwrap();
    // One byte more than a message may hold: its length rewritten, a byte added.
    frame[2..10].copy_from_slice(&(wire::bounds::MESSAGE as u64 + 1).to_be_bytes());
    frame.push(0);
    h.send(id, &frame);
    let mut at_device = Receiver::new(&h.written_to(id));
    assert!(matches!(
        at_device.read(),
        Ok(Some(Received::Close(Some(1009), _)))
    ));
    let mut at_edge = Receiver::from_client(&h.written_to(up));
    assert!(matches!(
        at_edge.read(),
        Ok(Some(Received::Close(Some(1009), _)))
    ));
}

#[test]
fn an_idle_websocket_closes_with_1001() {
    let (mut h, id, up) = open_socket();
    h.now += super::SOCKET_IDLE;
    h.with(|f, cx| f.tick(cx));
    let mut at_device = Receiver::new(&h.written_to(id));
    assert!(matches!(
        at_device.read(),
        Ok(Some(Received::Close(Some(1001), _)))
    ));
    let mut at_edge = Receiver::from_client(&h.written_to(up));
    assert!(matches!(
        at_edge.read(),
        Ok(Some(Received::Close(Some(1001), _)))
    ));
}

#[test]
fn the_out_sides_keys() {
    let pairs = |p: &[(&str, &str)]| -> Vec<(String, String)> {
        p.iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    };
    let c = NodeConfig::from_config(pairs(&[
        ("app.bramble-node.http-out", "169.254.1.1:3128"),
        ("app.bramble-node.http-edge", "169.254.1.3:3128"),
        (
            "app.bramble-node.meeting",
            "169.254.1.2 https://relay.example",
        ),
    ]))
    .unwrap();
    assert_eq!(c.http_out, Some("169.254.1.1:3128".parse().unwrap()));
    assert_eq!(c.http_edge, Some("169.254.1.3:3128".parse().unwrap()));
    assert_eq!(
        c.meeting.map(|r| r.to_string()).as_deref(),
        Some("169.254.1.2 https://relay.example:443/")
    );
    // Plain http only at a loopback host: a check's relay, which a tab reaches by its `fetch`.
    for (relay, rule) in [
        (
            "http://127.0.0.1:47843",
            "169.254.1.2 http://127.0.0.1:47843/",
        ),
        (
            "http://localhost:8080",
            "169.254.1.2 http://localhost:8080/",
        ),
        ("http://[::1]:8080", "169.254.1.2 http://[::1]:8080/"),
    ] {
        let meeting = format!("169.254.1.2 {relay}");
        let c = NodeConfig::from_config(pairs(&[
            ("app.bramble-node.http-out", "169.254.1.1:3128"),
            ("app.bramble-node.meeting", meeting.as_str()),
        ]))
        .unwrap();
        assert_eq!(c.meeting.map(|r| r.to_string()).as_deref(), Some(rule));
    }
    for bad in [
        &[
            ("app.bramble-node.http-out", "169.254.1.1:3128"),
            ("app.bramble-node.meeting", "169.254.1.2 http://10.0.0.1:80"),
        ][..],
        &[
            ("app.bramble-node.http-out", "169.254.1.1:3128"),
            (
                "app.bramble-node.meeting",
                "169.254.1.2 http://127.0.0.1.example",
            ),
        ][..],
        &[("app.bramble-node.http-out", "10.0.0.1:3128")][..],
        &[("app.bramble-node.http-edge", "169.254.1.3:3128")][..],
        &[
            ("app.bramble-node.http-out", "169.254.1.1:3128"),
            ("app.bramble-node.http-edge", "10.0.0.3:3128"),
        ][..],
        &[
            ("app.bramble-node.http-out", "169.254.1.1:3128"),
            (
                "app.bramble-node.meeting",
                "169.254.1.2 http://relay.example",
            ),
        ][..],
        &[
            ("app.bramble-node.http-out", "169.254.1.1:3128"),
            ("app.bramble-node.meeting", "10.0.0.2 https://relay.example"),
        ][..],
        &[(
            "app.bramble-node.meeting",
            "169.254.1.2 https://relay.example",
        )][..],
    ] {
        assert!(NodeConfig::from_config(pairs(bad)).is_err(), "{bad:?}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// No bytes from a device, or from the edge after an allowed request, make the out side
    /// panic; and whatever it writes back to a device is one whole answer, or a switch.
    #[test]
    fn no_bytes_make_it_panic(
        device in proptest::collection::vec(any::<u8>(), 0..400),
        edge in proptest::collection::vec(any::<u8>(), 0..400),
        prefix in 0usize..3,
        cut in 1usize..64,
        ended in any::<bool>(),
    ) {
        let heads: [&[u8]; 3] = [
            b"",
            b"GET https://relay.example/v1/info HTTP/1.1\r\n",
            b"GET https://relay.example/v1/r/x/connect HTTP/1.1\r\nUpgrade: websocket\r\nConnection: upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: AAAAAAAAAAAAAAAAAAAAAA==\r\n\r\n",
        ];
        let mut h = harness(true);
        let id = h.accept(MEETING);
        let mut input = heads[prefix].to_vec();
        input.extend_from_slice(&device);
        for piece in input.chunks(cut) {
            h.send(id, piece);
        }
        if let Some(up) = h.effects.iter().find_map(|e| match e {
            Effect::ClientConnect { client, .. } => Some(*client),
            _ => None,
        }) {
            h.with(|f, cx| f.connected(cx, up));
            h.written_to(up);
            for piece in edge.chunks(cut) {
                h.send(up, piece);
            }
            if ended {
                h.with(|f, cx| f.eof(cx, up));
            }
        }
        let back = h.written_to(id);
        if !back.is_empty() {
            prop_assert!(wire::answer(&back, true, Asked::Upgrade).is_ok());
        }
        h.now += 200_000;
        h.with(|f, cx| f.tick(cx));
    }
}

#[test]
fn the_accept_of_a_key_as_sent() {
    // The device's key is answered with the accept RFC 6455's example gives.
    assert_eq!(
        accept_for_text("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
}
