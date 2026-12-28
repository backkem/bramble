//! The out side's laws: who may ask, what the rules let out, what comes back (never a
//! `bramble-refused` from outside), the two endpoints, a WebSocket relayed both ways, every
//! bound, and no bytes from a device or from the edge that make it panic.

use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};

use bramble_gossip::Time;
use bramble_http_wire::{
    self as wire, Asked, Message, Received, Receiver, Target, accept_for_text, server,
};
use proptest::prelude::*;

use super::{Ctx, Forward, Listener, MAX_AT_ONCE, Rule, Setup, Who};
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
    /// The replicas' keys: id to secret and app.
    keys: BTreeMap<String, (String, String)>,
    /// How far the box's wall clock is from `WALL + now`, in ms.
    skew: i64,
    /// The box's access core, if it is in a mesh.
    core: Option<bramble_access::hook::Core>,
}

/// The wall clock at the out side's start, in ms since the Unix epoch.
const WALL: u64 = 1_800_000_000_000;
/// This box's app subnet, and a replica in it.
const SUBNET: &str = "fd00:1a:5::";
const REPLICA: &str = "fd00:1a:5::10";
/// Where the out side listens for apps.
const APPS: &str = "[fd00:1a::1]:3128";

fn harness(edge: bool) -> Harness {
    harness_with(edge, &[])
}

/// With the owner's out rules, their fields as `brambled --allow` takes them.
fn harness_with(edge: bool, out_rules: &[&str]) -> Harness {
    Harness {
        forward: Forward::new(
            Setup {
                listen: "169.254.1.1:3128".parse().unwrap(),
                edge: edge.then(|| EDGE.parse().unwrap()),
                rules: vec![Rule::parse(&format!("{MEETING} https://relay.example")).unwrap()],
                out_rules: out_rules
                    .iter()
                    .map(|r| bramble_out_rules::Rule::from_fields(r).unwrap())
                    .collect(),
                apps: out_rules
                    .iter()
                    .any(|r| r.starts_with("from=app:"))
                    .then(|| APPS.parse().unwrap()),
                workbench: None,
            },
            WALL,
        ),
        now: 1_000,
        seed: 7,
        contact: Some(CONTACT.to_owned()),
        held: Vec::new(),
        effects: Vec::new(),
        commands: Vec::new(),
        keys: BTreeMap::new(),
        skew: 0,
        core: None,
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
            held_changes: self.held.len() as u64,
            random: &mut random,
            effects: Vec::new(),
            commands: Vec::new(),
            wall: (WALL + self.now).saturating_add_signed(self.skew),
            subnet: bramble_appnet::Prefix::new(SUBNET.parse().unwrap(), 64),
            keys: &self.keys,
            core: self.core.as_mut(),
        };
        let r = g(&mut self.forward, &mut cx);
        let (effects, commands) = (cx.effects, cx.commands);
        self.effects.extend(effects);
        self.commands.extend(commands);
        self.seed = seed;
        r
    }

    fn accept(&mut self, ip: &str) -> ClientId {
        self.with(|f, cx| f.accepted(cx, from(ip), Listener::System))
    }

    /// A connection at the apps' listener.
    fn accept_app(&mut self, ip: &str) -> ClientId {
        self.with(|f, cx| f.accepted(cx, from(ip), Listener::Apps))
    }

    /// The box's wall clock now.
    fn wall(&self) -> u64 {
        (WALL + self.now).saturating_add_signed(self.skew)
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

    /// The last connection asked for to the edge device, reported up.
    fn edge_up(&mut self) -> ClientId {
        let up = self
            .effects
            .iter()
            .rev()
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
    // A CONNECT no tunnel rule names (decision 0091).
    let id = h.accept(MEETING);
    h.send(id, b"CONNECT relay.example:443 HTTP/1.1\r\n\r\n");
    assert_eq!(read_answer(&h.written_to(id)).status, 403);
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

/// Asked with the tag of the answer the device has, it answers once that is another, and says
/// `304` when it still is not after the wait asked for, a minute at most (decision 0110).
#[test]
fn the_held_endpoint_waits_for_another_answer() {
    let mut h = harness(true);
    let ask = |h: &mut Harness, tag: &str, prefer: &str| {
        let id = h.accept(MEETING);
        let ask = format!("GET /held HTTP/1.1\r\nIf-None-Match: {tag}\r\n{prefer}\r\n");
        h.send(id, ask.as_bytes());
        id
    };
    let answer = |h: &mut Harness, id| {
        let a = read_answer(&h.written_to(id));
        let tag = a.text("etag").unwrap().to_owned();
        (a.status, a.body, tag)
    };
    let id = ask(&mut h, "\"another\"", "Prefer: wait=60\r\n");
    let (status, _, tag) = answer(&mut h, id);
    assert_eq!(status, 200, "it has another answer: no wait");
    let id = ask(&mut h, &tag, "");
    assert_eq!(
        answer(&mut h, id),
        (304, vec![], tag.clone()),
        "no wait asked"
    );

    let id = ask(&mut h, &tag, "Prefer: respond-async, wait=600\r\n");
    assert!(h.written_to(id).is_empty());
    let changes = |h: &Harness| h.held.len() as u64;
    assert!(!h.forward.held_moved(changes(&h)));
    assert_eq!(h.forward.next_deadline(), Some(Time::from_millis(61_000)));
    h.now = 30_000;
    h.held = vec![ObjectHash::from_bytes([0x0a; 32])];
    assert!(h.forward.held_moved(changes(&h)));
    h.with(|f, cx| f.tick(cx));
    let (status, body, other) = answer(&mut h, id);
    assert_eq!((status, body.len()), (200, 65));
    assert_ne!(other, tag);

    let id = ask(&mut h, &other, "Prefer: wait=5\r\n");
    h.now = 34_999;
    h.with(|f, cx| f.tick(cx));
    assert!(h.written_to(id).is_empty() && !h.closed(id));
    h.now = 35_000;
    h.with(|f, cx| f.tick(cx));
    assert_eq!(answer(&mut h, id), (304, vec![], other));
    assert!(h.closed(id) && h.lines().is_empty());
}

// ---- The owner's out rules (decision 0074). ----

const PROVIDER: &str = "from=169.254.1.4 to=https://provider.example/v1/messages methods=POST \
                        secret=provider header=x-api-key cap=3";
/// A secret's rule that names `GET`, as a WebSocket's handshake is.
const STREAM: &str = "from=169.254.1.4 to=https://provider.example/v1/stream methods=GET \
                      secret=provider header=x-api-key cap=3";
const ELSEWHERE: &str = "from=169.254.1.4 to=https://elsewhere.example/";
const MESSAGES: &str = "https://provider.example/v1/messages";

fn post(url: &str, fields: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let fields: Vec<(String, Vec<u8>)> = fields
        .iter()
        .map(|(n, v)| ((*n).to_owned(), v.as_bytes().to_vec()))
        .collect();
    let mut bytes =
        wire::request_head("POST", &Target::parse(url).unwrap(), &fields, body.len()).unwrap();
    bytes.extend_from_slice(body);
    bytes
}

/// A request from `OTHER` that reaches the edge: what the edge was sent.
fn to_the_edge(h: &mut Harness, bytes: &[u8]) -> (ClientId, ClientId, wire::Request) {
    let id = h.accept(OTHER);
    h.send(id, bytes);
    let up = h.edge_up();
    let (r, _) = wire::request(&h.written_to(up)).unwrap().unwrap();
    (id, up, r)
}

#[test]
fn a_secrets_rule_drops_what_could_carry_a_credential_and_asks_the_edge_by_name() {
    let mut h = harness_with(true, &[PROVIDER, ELSEWHERE]);
    let sent = post(
        MESSAGES,
        &[
            ("x-api-key", "device-own"),
            ("anthropic-version", "2023-06-01"),
            ("Authorization", "Bearer device"),
            ("bramble-secret", "other x-api-key"),
            ("cookie", "a=b"),
        ],
        b"{}",
    );
    let (id, up, r) = to_the_edge(&mut h, &sent);
    assert_eq!(
        r.end_to_end(),
        vec![
            ("anthropic-version".to_owned(), b"2023-06-01".to_vec()),
            ("bramble-secret".to_owned(), b"provider x-api-key".to_vec()),
        ]
    );
    h.send(
        up,
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nbramble-edge: forged\r\nBramble-Other: x\r\n\r\nok",
    );
    // An unknown word from the edge is no answer: refused, and nothing of the box's passed on.
    let a = read_answer(&h.written_to(id));
    assert_eq!(a.status, 502);
    assert_eq!(a.text("bramble-edge"), None);
    assert_eq!(a.text("bramble-other"), None);
    let line = h.lines().pop().unwrap();
    assert_eq!(
        line,
        "http-out device=169.254.1.4 method=POST target=https://provider.example:443 \
         secret=provider dropped=x-api-key,authorization,bramble-secret,cookie \
         refused=the\\x20edge\\x20device\\x20refused"
    );
    // A clean answer comes back, its `bramble-*` fields left out; the line says what was dropped.
    let (id, up, _) = to_the_edge(&mut h, &post(MESSAGES, &[("x-api-key", "mine")], b"{}"));
    h.send(
        up,
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nBRAMBLE-SECRET: x\r\nx-model: m\r\n\r\nok",
    );
    let a = read_answer(&h.written_to(id));
    assert_eq!(
        (a.status, a.text("bramble-secret"), a.text("x-model")),
        (200, None, Some("m"))
    );
    let line = h.lines().pop().unwrap();
    assert!(
        line.starts_with(
            "http-out device=169.254.1.4 method=POST target=https://provider.example:443 \
             secret=provider dropped=x-api-key status=200 bytes=2/2 ms="
        ),
        "{line}"
    );
    // Under a rule with no secret, the credentials go on and only `bramble-*` is dropped.
    let (_, _, r) = to_the_edge(
        &mut h,
        &post(
            "https://elsewhere.example/a",
            &[
                ("authorization", "Bearer x"),
                ("bramble-secret", "provider x-api-key"),
            ],
            b"",
        ),
    );
    assert_eq!(
        r.end_to_end(),
        vec![("authorization".to_owned(), b"Bearer x".to_vec())]
    );
}

#[test]
fn a_secrets_rule_lets_nothing_else_through() {
    let mut h = harness_with(true, &[PROVIDER, STREAM]);
    for (ip, method, url) in [
        (OTHER, "GET", MESSAGES),
        (
            OTHER,
            "POST",
            "https://provider.example/v1/messages/batches",
        ),
        (
            OTHER,
            "POST",
            "https://provider.example/v1/messages/../models",
        ),
        (OTHER, "POST", "https://provider.example/v1/%6dessages"),
        (OTHER, "POST", "https://provider.example:8443/v1/messages"),
        (OTHER, "POST", "http://provider.example/v1/messages"),
        (OTHER, "POST", "https://other.example/v1/messages"),
        (MEETING, "POST", MESSAGES),
    ] {
        let id = h.accept(ip);
        let bytes = wire::request_head(method, &Target::parse(url).unwrap(), &[], 0).unwrap();
        h.send(id, &bytes);
        let a = read_answer(&h.written_to(id));
        assert_eq!(
            (a.status, a.text("bramble-refused")),
            (403, Some("not allowed")),
            "{method} {url}"
        );
    }
    assert!(
        !h.effects
            .iter()
            .any(|e| matches!(e, Effect::ClientConnect { .. })),
        "nothing reached the edge"
    );
    // A WebSocket to the rule's own URL.
    let id = h.accept(OTHER);
    let t = Target::parse_websocket("wss://provider.example/v1/stream").unwrap();
    h.send(id, &wire::upgrade_head(&t, &[], &[], &[3; 16]).unwrap());
    let a = read_answer(&h.written_to(id));
    assert_eq!(
        (a.status, a.text("bramble-refused")),
        (403, Some("a secret goes on requests only"))
    );
}

#[test]
fn the_cap_counts_what_went_through_in_the_last_hour() {
    let mut h = harness_with(true, &[PROVIDER]);
    for _ in 0..3 {
        let (id, up, _) = to_the_edge(&mut h, &post(MESSAGES, &[], b"{}"));
        h.send(up, b"HTTP/1.1 500 Oops\r\nContent-Length: 0\r\n\r\n");
        assert_eq!(read_answer(&h.written_to(id)).status, 500);
        h.now += 1_000;
    }
    // The fourth in the hour, and a fifth: refused, before a byte of the body, not counted.
    for _ in 0..2 {
        let id = h.accept(OTHER);
        let head = post(MESSAGES, &[], b"{}");
        h.send(id, &head[..head.len() - 2]);
        let a = read_answer(&h.written_to(id));
        assert_eq!(
            (a.status, a.text("bramble-refused"), a.text("retry-after")),
            (429, Some("over the cap of 3 an hour"), Some("3597"))
        );
    }
    let line = h.lines().pop().unwrap();
    assert!(
        line.ends_with("secret=provider refused=over\\x20the\\x20cap\\x20of\\x203\\x20an\\x20hour"),
        "{line}"
    );
    // The first leaves the hour: one more goes.
    h.now = 1_000 + bramble_out_rules::HOUR_MS;
    to_the_edge(&mut h, &post(MESSAGES, &[], b"{}"));
}

#[test]
fn the_edges_refusals_reach_the_device_in_the_boxs_words() {
    let mut h = harness_with(true, &[PROVIDER]);
    for (word, status, words) in [
        ("no-secret", 403, "this box holds no secret provider"),
        ("no-secrets-here", 403, "this host keeps no secrets"),
        ("not-https", 403, "the secret provider goes over https only"),
        (
            "echoed",
            502,
            "the answer carried the secret provider: withheld",
        ),
    ] {
        h.now += bramble_out_rules::HOUR_MS;
        let (id, up, _) = to_the_edge(&mut h, &post(MESSAGES, &[], b"{}"));
        let answer =
            format!("HTTP/1.1 {status} No\r\nbramble-edge: {word}\r\nContent-Length: 0\r\n\r\n");
        h.send(up, answer.as_bytes());
        let a = read_answer(&h.written_to(id));
        assert_eq!((a.status, a.text("bramble-refused")), (status, Some(words)));
        assert_eq!(a.text("bramble-edge"), None);
    }
}

// ---- A lease in a secret's place (decision 0078). ----

const LEASED: &str = "from=169.254.1.4 to=https://provider.example/v1/messages methods=POST \
                      lease=provider header=authorization cap=3";
const LEASED_STREAM: &str = "from=169.254.1.4 to=https://provider.example/v1/stream methods=GET \
                             lease=provider header=authorization cap=3";

/// The node asks its edge for a lease by name as for a secret: the same fields dropped, its own
/// field added, `lease=` in its line; it never sees the value.
#[test]
fn a_leases_rule_asks_the_edge_by_name_and_drops_what_a_secrets_does() {
    let mut h = harness_with(true, &[LEASED, LEASED_STREAM]);
    let sent = post(
        MESSAGES,
        &[
            ("authorization", "Bearer device-own"),
            ("anthropic-version", "2023-06-01"),
            ("x-api-key", "device"),
            ("bramble-lease", "other authorization"),
            ("bramble-secret", "provider x-api-key"),
        ],
        b"{}",
    );
    let (id, up, r) = to_the_edge(&mut h, &sent);
    assert_eq!(
        r.end_to_end(),
        vec![
            ("anthropic-version".to_owned(), b"2023-06-01".to_vec()),
            (
                "bramble-lease".to_owned(),
                b"provider authorization".to_vec()
            ),
        ]
    );
    h.send(up, b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
    assert_eq!(read_answer(&h.written_to(id)).status, 200);
    let line = h.lines().pop().unwrap();
    assert!(
        line.starts_with(
            "http-out device=169.254.1.4 method=POST target=https://provider.example:443 \
             lease=provider dropped=authorization,x-api-key,bramble-lease,bramble-secret \
             status=200 bytes=2/2 ms="
        ),
        "{line}"
    );
    // A WebSocket under a lease's rule: refused.
    let id = h.accept(OTHER);
    let t = Target::parse_websocket("wss://provider.example/v1/stream").unwrap();
    h.send(id, &wire::upgrade_head(&t, &[], &[], &[3; 16]).unwrap());
    let a = read_answer(&h.written_to(id));
    assert_eq!(
        (a.status, a.text("bramble-refused")),
        (403, Some("a lease goes on requests only"))
    );
}

/// The edge's refusals for a lease: the lease's words, or the kind's when the edge gives them,
/// and its `retry-after` while the lease waits.
#[test]
fn the_edges_lease_refusals_reach_the_device_in_words() {
    let mut h = harness_with(true, &[LEASED]);
    for (edge, status, words, after) in [
        (
            "bramble-edge: no-lease\r\n",
            403,
            "this box holds no lease provider",
            None,
        ),
        (
            "bramble-edge: not-for-host\r\n",
            403,
            "the lease provider is not for this host",
            None,
        ),
        (
            "bramble-edge: lease-unanswered\r\nretry-after: 30\r\n",
            502,
            "whoever gives the lease provider did not answer",
            Some("30"),
        ),
        (
            "bramble-edge: lease-refused\r\nbramble-edge-words: this box's clock is 95 s ahead\r\n\
             retry-after: 60\r\n",
            403,
            "this box's clock is 95 s ahead",
            Some("60"),
        ),
        // Words that are no words, and a retry-after that is no number: the box's own, none.
        (
            "bramble-edge: lease-refused\r\nbramble-edge-words: \t\r\nretry-after: soon\r\n",
            403,
            "the lease provider has no value to give",
            None,
        ),
    ] {
        h.now += bramble_out_rules::HOUR_MS;
        let (id, up, _) = to_the_edge(&mut h, &post(MESSAGES, &[], b"{}"));
        let answer = format!("HTTP/1.1 {status} No\r\n{edge}Content-Length: 0\r\n\r\n");
        h.send(up, answer.as_bytes());
        let a = read_answer(&h.written_to(id));
        assert_eq!(
            (a.status, a.text("bramble-refused"), a.text("retry-after")),
            (status, Some(words), after),
            "{edge}"
        );
        assert_eq!(a.text("bramble-edge"), None);
        assert_eq!(a.text("bramble-edge-words"), None);
    }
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

// ---- An app as the requester (decision 0075). ----

const AGENT_RULE: &str = "from=app:probe to=https://provider.example/v1/ methods=POST \
                          secret=provider header=x-api-key cap=3 wait=120 body=256";
const PROBE_KEY: (&str, &str) = ("probe-1-0", "0f1e2d3c4b5a69788796a5b4c3d2e1f0");
const OTHER_KEY: (&str, &str) = ("pages-1-0", "a5b4c3d2e1f00f1e2d3c4b5a69788796");

/// The out side with the agent's rule and two replicas' keys: `probe` and `pages`.
fn app_harness() -> Harness {
    let mut h = harness_with(true, &[AGENT_RULE]);
    for ((id, secret), app) in [(PROBE_KEY, "probe"), (OTHER_KEY, "pages")] {
        h.keys
            .insert(id.to_owned(), (secret.to_owned(), app.to_owned()));
    }
    h
}

/// A post to `url` signed with `key` at the box's wall clock (or `at`), over `origin` as `host`.
fn signed(
    h: &Harness,
    url: &str,
    body: &[u8],
    key: (&str, &str),
    origin: Option<&str>,
    at: Option<u64>,
) -> Vec<u8> {
    let target = Target::parse(url).unwrap();
    let origin = origin.map_or_else(|| super::origin(&target), str::to_owned);
    let s = bramble_sigv4::sign_with_key(
        key.0,
        key.1,
        "POST",
        &target.path_and_query,
        &origin,
        body,
        at.unwrap_or(h.wall()),
    )
    .unwrap();
    let mut fields: Vec<(String, Vec<u8>)> = s
        .fields()
        .iter()
        .map(|(n, v)| ((*n).to_owned(), v.as_bytes().to_vec()))
        .collect();
    fields.push(("x-api-key".to_owned(), b"the-apps-own".to_vec()));
    let mut bytes = wire::request_head_within(
        wire::Form::Absolute,
        "POST",
        &target,
        &fields,
        body.len(),
        wire::bounds::LARGE_BODY,
    )
    .unwrap();
    bytes.extend_from_slice(body);
    bytes
}

fn connects(h: &Harness) -> usize {
    h.effects
        .iter()
        .filter(|e| matches!(e, Effect::ClientConnect { .. }))
        .count()
}

/// The listener for apps is the node's only while a rule names an app, and its config says
/// where: the LAN address its replicas reach the store at, port 3128.
#[test]
fn no_listener_for_apps_without_a_rule_that_names_one() {
    let mut config = NodeConfig::from_config(Vec::new()).unwrap();
    config.http_out = Some("169.254.1.1:3128".parse().unwrap());
    config.apps_store = Some("[fd00:1a::1]:8080".parse().unwrap());
    config.out_rules = vec![bramble_out_rules::Rule::from_fields(PROVIDER).unwrap()];
    assert_eq!(config.out_for_apps(), None);
    config
        .out_rules
        .push(bramble_out_rules::Rule::from_fields(AGENT_RULE).unwrap());
    assert_eq!(config.out_for_apps(), Some(APPS.parse().unwrap()));
    config.http_out = None;
    assert_eq!(config.out_for_apps(), None);
    // An out side without the listener refuses what the glue might still hand it.
    let mut h = harness_with(true, &[PROVIDER]);
    assert!(!h.forward.takes_apps());
    let id = h.accept_app(REPLICA);
    let a = read_answer(&h.written_to(id));
    assert_eq!(a.text("bramble-refused"), Some("not this box's apps"));
}

#[test]
fn only_this_boxs_app_subnet_reaches_the_listener_for_apps() {
    let mut h = app_harness();
    for ip in ["fd00:1a:6::10", "fd00:1b:5::10", "169.254.1.4", "10.0.0.9"] {
        let id = h.accept_app(ip);
        h.send(
            id,
            &signed(
                &h,
                "https://provider.example/v1/messages",
                b"{}",
                PROBE_KEY,
                None,
                None,
            ),
        );
        let a = read_answer(&h.written_to(id));
        assert_eq!(a.status, 403, "{ip}");
        assert_eq!(a.text("bramble-refused"), Some("not this box's apps"));
    }
    assert_eq!(connects(&h), 0);
    assert!(h.lines()[0].starts_with("http-out from=fd00:1a:6::10 refused=not"));
    // Nor are the meeting device's endpoints there.
    let id = h.accept_app(REPLICA);
    h.send(id, b"GET /contact HTTP/1.1\r\n\r\n");
    assert_eq!(read_answer(&h.written_to(id)).status, 400);
}

#[test]
fn an_app_proves_itself_by_its_replicas_signature_before_any_rule() {
    let mut h = app_harness();
    let url = "https://provider.example/v1/messages";
    let refused = |h: &mut Harness, bytes: &[u8]| {
        let id = h.accept_app(REPLICA);
        h.send(id, bytes);
        let a = read_answer(&h.written_to(id));
        assert_eq!(a.status, 403);
        a.text("bramble-refused").unwrap().to_owned()
    };
    // Unsigned.
    assert_eq!(
        refused(&mut h, &post(url, &[], b"{}")),
        "a request out from an app must carry its replica's signature"
    );
    // A key this box did not make, and one signed for another destination.
    let made_up = signed(
        &h,
        url,
        b"{}",
        ("probe-9-9", "00112233445566778899aabbccddeeff"),
        None,
        None,
    );
    assert_eq!(
        refused(&mut h, &made_up),
        "this signature is not one this box made"
    );
    let elsewhere = signed(
        &h,
        url,
        b"{}",
        PROBE_KEY,
        Some("https://elsewhere.example"),
        None,
    );
    assert_eq!(
        refused(&mut h, &elsewhere),
        "this signature is not one this box made"
    );
    let plain = signed(
        &h,
        url,
        b"{}",
        PROBE_KEY,
        Some("http://provider.example"),
        None,
    );
    assert_eq!(
        refused(&mut h, &plain),
        "this signature is not one this box made"
    );
    // Dated outside the skew.
    let old = signed(
        &h,
        url,
        b"{}",
        PROBE_KEY,
        None,
        Some(h.wall() - 20 * 60 * 1_000),
    );
    assert_eq!(
        refused(&mut h, &old),
        "this signature's date is too far from this box's clock"
    );
    // A body that is not the one signed: read, then refused.
    let mut swapped = signed(&h, url, b"{}", PROBE_KEY, None, None);
    let n = swapped.len();
    swapped[n - 2..].copy_from_slice(b"[]");
    assert_eq!(refused(&mut h, &swapped), "the body is not the one signed");
    // Signed well, taken once.
    h.now += 1_000;
    let once = signed(&h, url, b"{}", PROBE_KEY, None, None);
    let (id, up, _) = {
        let id = h.accept_app(REPLICA);
        h.send(id, &once);
        let up = h.edge_up();
        let (r, _) = wire::request(&h.written_to(up)).unwrap().unwrap();
        (id, up, r)
    };
    let _ = (id, up);
    assert_eq!(refused(&mut h, &once), "this signature was used before");
    assert_eq!(connects(&h), 1, "nothing refused reached the edge");
    let lines = h.lines();
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("http-out from=fd00:1a:5::10 method=POST"))
    );
    assert!(
        lines
            .iter()
            .all(|l| !l.contains("/v1") && !l.contains("probe-1-0"))
    );
}

#[test]
fn a_signed_request_is_held_to_its_apps_rule_and_its_signature_stays_here() {
    let mut h = app_harness();
    let url = "https://provider.example/v1/messages";
    let id = h.accept_app(REPLICA);
    h.send(id, &signed(&h, url, b"{\"q\":1}", PROBE_KEY, None, None));
    let up = h.edge_up();
    let sent = h.written_to(up);
    let (r, used) = wire::request(&sent).unwrap().unwrap();
    let names: Vec<String> = r
        .end_to_end()
        .into_iter()
        .map(|(n, _)| n.to_ascii_lowercase())
        .collect();
    assert_eq!(names, vec!["bramble-secret", "bramble-wait"], "{names:?}");
    assert_eq!(
        field_of(&r, "bramble-secret").as_deref(),
        Some("provider x-api-key")
    );
    assert_eq!(field_of(&r, "bramble-wait").as_deref(), Some("120000"));
    assert_eq!(&sent[used..], b"{\"q\":1}");
    h.send(up, b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
    assert_eq!(read_answer(&h.written_to(id)).status, 200);
    let line = h.lines().pop().unwrap();
    assert!(
        line.starts_with(
            "http-out app=probe method=POST target=https://provider.example:443 \
             secret=provider dropped=x-api-key status=200"
        ),
        "{line}"
    );
    // Another app's replica, signed well: no rule names it.
    let id = h.accept_app(REPLICA);
    h.send(id, &signed(&h, url, b"{}", OTHER_KEY, None, None));
    let a = read_answer(&h.written_to(id));
    assert_eq!(
        (a.status, a.text("bramble-refused")),
        (403, Some("not allowed"))
    );
    assert!(
        h.lines()
            .pop()
            .unwrap()
            .starts_with("http-out app=pages method=POST")
    );
    // A device is not the app.
    let id = h.accept(OTHER);
    h.send(id, &post(url, &[], b"{}"));
    assert_eq!(read_answer(&h.written_to(id)).status, 403);
}

#[test]
fn a_rules_wait_and_body_bound() {
    let mut h = app_harness();
    let url = "https://provider.example/v1/messages";
    let id = h.accept_app(REPLICA);
    h.send(id, &signed(&h, url, b"{}", PROBE_KEY, None, None));
    let up = h.edge_up();
    h.written_to(up);
    // Past the default 30 s and short of the rule's 120: still waiting.
    h.now += 119_999;
    h.with(|f, cx| f.tick(cx));
    assert!(h.written_to(id).is_empty());
    h.now += 1;
    h.with(|f, cx| f.tick(cx));
    assert_eq!(read_answer(&h.written_to(id)).status, 504);
    assert!(h.closed(up));
    // A body of 200 KiB is read and sent; one of 300 KiB is refused before it is read.
    let big = vec![b'a'; 200 * 1024];
    let id = h.accept_app(REPLICA);
    h.send(id, &signed(&h, url, &big, PROBE_KEY, None, None));
    let up = h.edge_up();
    let (r, _) = wire::request_within(&h.written_to(up), wire::bounds::LARGE_BODY)
        .unwrap()
        .unwrap();
    assert_eq!(r.length, big.len());
    let too_big = vec![b'a'; 300 * 1024];
    let bytes = signed(&h, url, &too_big, PROBE_KEY, None, None);
    let head_end = bytes.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let id = h.accept_app(REPLICA);
    h.send(id, &bytes[..head_end]);
    let a = read_answer(&h.written_to(id));
    assert_eq!(a.status, 413);
    assert_eq!(
        a.text("bramble-refused"),
        Some("a body larger than this rule's 256 KiB")
    );
    // A device's rule without the fields keeps 30 s and 64 KiB.
    let mut h = harness_with(true, &[ELSEWHERE]);
    let id = h.accept(OTHER);
    h.send(id, &post("https://elsewhere.example/x", &[], b""));
    let up = h.edge_up();
    let (r, _) = wire::request(&h.written_to(up)).unwrap().unwrap();
    assert_eq!(field_of(&r, "bramble-wait"), None);
    h.now += super::ANSWER_TIME;
    h.with(|f, cx| f.tick(cx));
    assert_eq!(read_answer(&h.written_to(id)).status, 504);
    let id = h.accept(OTHER);
    h.send(
        id,
        b"POST https://elsewhere.example/x HTTP/1.1\r\nContent-Length: 65537\r\n\r\n",
    );
    assert_eq!(read_answer(&h.written_to(id)).status, 413);
}

/// A request's field, as text.
fn field_of(r: &wire::Request, name: &str) -> Option<String> {
    r.end_to_end()
        .into_iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| String::from_utf8(v).unwrap())
}

// ---- Tunnels (decision 0091). ----

/// The sign-in device, and its one tunnel rule.
const SIGN_IN: &str = "169.254.1.5";
const TUNNEL_RULE: &str = "from=169.254.1.5 to=tunnel://api.anthropic.com:443 cap=2";
/// What the node writes to its edge for that rule, whatever the device wrote.
const TO_EDGE: &[u8] = b"CONNECT api.anthropic.com:443 HTTP/1.1\r\nHost: api.anthropic.com:443\r\n\
                         bramble-tunnel: api.anthropic.com:443\r\n\r\n";

/// A tunnel opened for `ip` and answered `200` by the edge, its first bytes each way taken.
fn opened(h: &mut Harness, ip: &str) -> (ClientId, ClientId) {
    let id = h.accept(ip);
    // The workbench asks for an address, the others for the host their rule names.
    let to = if ip == BENCH {
        "8.8.8.8:443"
    } else {
        "api.anthropic.com:443"
    };
    h.send(id, format!("CONNECT {to} HTTP/1.1\r\n\r\n").as_bytes());
    let up = h.edge_up();
    let sent = String::from_utf8(h.written_to(up)).unwrap();
    assert_eq!(
        sent.replace(to, "api.anthropic.com:443").as_bytes(),
        TO_EDGE
    );
    h.send(up, b"HTTP/1.1 200 OK\r\n\r\n");
    assert_eq!(
        h.written_to(id),
        b"HTTP/1.1 200 Connection established\r\n\r\n"
    );
    (id, up)
}

#[test]
fn a_tunnel_carries_bytes_both_ways_to_its_rules_host_alone() {
    let mut h = harness_with(true, &[TUNNEL_RULE]);
    let id = h.accept(SIGN_IN);
    // The name in another case, a credential and a field of the device's, and the first bytes of
    // its TLS before the answer: the edge gets the node's own CONNECT, the bytes after the `200`.
    h.send(
        id,
        b"CONNECT API.Anthropic.com:443 HTTP/1.1\r\nHost: elsewhere.example:443\r\n\
          Proxy-Authorization: Basic eA==\r\nbramble-tunnel: elsewhere.example:443\r\n\
          User-Agent: Go-http-client/1.1\r\n\r\nhello",
    );
    let up = h.edge_up();
    assert_eq!(h.written_to(up), TO_EDGE);
    h.send(up, b"HTTP/1.1 200 OK\r\n\r\nfirst");
    assert_eq!(
        h.written_to(id),
        b"HTTP/1.1 200 Connection established\r\n\r\nfirst"
    );
    assert_eq!(h.written_to(up), b"hello");
    // Then as they come, each way.
    h.send(id, b"more");
    assert_eq!(h.written_to(up), b"more");
    h.send(up, b"back");
    assert_eq!(h.written_to(id), b"back");
    // The far end closes: both are closed, one line with no byte of what was carried.
    h.now += 2_000;
    h.with(|f, cx| f.eof(cx, up));
    assert!(h.closed(id) && h.closed(up));
    let lines = h.lines();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with(
            "tunnel-out device=169.254.1.5 target=api.anthropic.com:443 status=200 bytes=9/9 ms=2000"
        ) && lines[0].ends_with("closed=ended"),
        "{lines:?}"
    );
}

#[test]
fn a_tunnel_no_rule_names_is_refused_by_the_box() {
    let app = "from=app:probe to=https://provider.example/v1/ methods=POST secret=provider \
               header=x-api-key cap=3";
    let mut h = harness_with(true, &[TUNNEL_RULE, app]);
    let why = "no tunnel rule names this device, host and port";
    for (ip, target) in [
        (OTHER, "api.anthropic.com:443"),
        (MEETING, "api.anthropic.com:443"),
        (SIGN_IN, "api.anthropic.com:8443"),
        (SIGN_IN, "elsewhere.example:443"),
        (SIGN_IN, "relay.example:443"),
    ] {
        let id = h.accept(ip);
        h.send(id, format!("CONNECT {target} HTTP/1.1\r\n\r\n").as_bytes());
        let a = read_answer(&h.written_to(id));
        assert_eq!(
            (a.status, a.text("bramble-refused")),
            (403, Some(why)),
            "{ip} {target}"
        );
        assert!(h.closed(id));
    }
    // An app's replica opens none, even at its own listener.
    let id = h.accept_app(REPLICA);
    h.send(id, b"CONNECT api.anthropic.com:443 HTTP/1.1\r\n\r\n");
    let a = read_answer(&h.written_to(id));
    assert_eq!(
        (a.status, a.text("bramble-refused")),
        (403, Some("a tunnel is a device's alone"))
    );
    // Not one reached the edge; each said in a line.
    assert!(
        !h.effects
            .iter()
            .any(|e| matches!(e, Effect::ClientConnect { .. }))
    );
    let lines = h.lines();
    assert_eq!(lines.len(), 6, "{lines:?}");
    assert!(
        lines[0].starts_with("tunnel-out device=169.254.1.4 target=api.anthropic.com:443 refused=")
    );
    // A request is no tunnel: the tunnel rule lets none through.
    let id = h.accept(SIGN_IN);
    h.send(id, &get("https://api.anthropic.com/v1/messages"));
    assert_eq!(read_answer(&h.written_to(id)).status, 403);
}

#[test]
fn a_tunnel_counts_against_its_cap_when_it_opens() {
    let mut h = harness_with(true, &[TUNNEL_RULE]);
    opened(&mut h, SIGN_IN);
    // The second asked and never answered: counted all the same.
    let id = h.accept(SIGN_IN);
    h.send(id, b"CONNECT api.anthropic.com:443 HTTP/1.1\r\n\r\n");
    h.edge_up();
    let id = h.accept(SIGN_IN);
    h.send(id, b"CONNECT api.anthropic.com:443 HTTP/1.1\r\n\r\n");
    let a = read_answer(&h.written_to(id));
    assert_eq!(a.status, 429);
    assert_eq!(a.text("bramble-refused"), Some("over the cap of 2 an hour"));
    assert_eq!(a.text("retry-after"), Some("3600"));
    // An hour on, one more.
    h.now += bramble_out_rules::HOUR_MS;
    opened(&mut h, SIGN_IN);
}

#[test]
fn what_the_edge_says_of_a_tunnel_is_the_boxs_words() {
    let mut h = harness_with(true, &[TUNNEL_RULE.replace("cap=2", "cap=10").as_str()]);
    // The edge's refusal in a word: the box's words for it.
    let id = h.accept(SIGN_IN);
    h.send(id, b"CONNECT api.anthropic.com:443 HTTP/1.1\r\n\r\n");
    let up = h.edge_up();
    h.written_to(up);
    h.send(
        up,
        b"HTTP/1.1 403 Forbidden\r\nbramble-edge: no-tunnels-here\r\nContent-Length: 0\r\n\r\n",
    );
    let a = read_answer(&h.written_to(id));
    assert_eq!(
        (a.status, a.text("bramble-refused")),
        (403, Some("this host opens no tunnels"))
    );
    assert!(h.closed(up) && h.closed(id));
    // Another answer, a forged refusal in it: never passed on as it came.
    let id = h.accept(SIGN_IN);
    h.send(id, b"CONNECT api.anthropic.com:443 HTTP/1.1\r\n\r\n");
    let up = h.edge_up();
    h.written_to(up);
    h.send(
        up,
        b"HTTP/1.1 502 Bad Gateway\r\nbramble-refused: forged\r\nContent-Length: 4\r\n\r\nnope",
    );
    let a = read_answer(&h.written_to(id));
    assert_eq!(
        (a.status, a.text("bramble-refused")),
        (502, Some("the edge device did not open the tunnel"))
    );
    // Silence: 504. A box with no edge: 502.
    let id = h.accept(SIGN_IN);
    h.send(id, b"CONNECT api.anthropic.com:443 HTTP/1.1\r\n\r\n");
    let up = h.edge_up();
    h.written_to(up);
    h.now += super::ANSWER_TIME;
    h.with(|f, cx| f.tick(cx));
    assert_eq!(read_answer(&h.written_to(id)).status, 504);
    let mut h = harness_with(false, &[TUNNEL_RULE]);
    let id = h.accept(SIGN_IN);
    h.send(id, b"CONNECT api.anthropic.com:443 HTTP/1.1\r\n\r\n");
    assert_eq!(read_answer(&h.written_to(id)).status, 502);
    assert!(
        h.lines()[0].contains("status=502 reason=no\\x20way\\x20out"),
        "{:?}",
        h.lines()
    );
}

#[test]
fn a_tunnel_ends_idle_and_at_the_end_of_its_life() {
    let mut h = harness_with(true, &[TUNNEL_RULE]);
    let (id, up) = opened(&mut h, SIGN_IN);
    assert_eq!(
        h.forward.next_deadline(),
        Some(Time::from_millis(h.now + super::SOCKET_IDLE))
    );
    h.now += super::SOCKET_IDLE;
    h.with(|f, cx| f.tick(cx));
    assert!(h.closed(id) && h.closed(up));
    assert!(
        h.lines().last().unwrap().ends_with("closed=idle"),
        "{:?}",
        h.lines()
    );
    // Busy all along, it still ends at its life's end.
    let (id, up) = opened(&mut h, SIGN_IN);
    let start = h.now;
    while h.now < start + super::TUNNEL_LIFE - 100_000 {
        h.now += 100_000;
        h.send(id, b"x");
        h.written_to(up);
        h.with(|f, cx| f.tick(cx));
        assert!(!h.closed(id));
    }
    assert_eq!(
        h.forward.next_deadline(),
        Some(Time::from_millis(start + super::TUNNEL_LIFE))
    );
    h.now = start + super::TUNNEL_LIFE;
    h.with(|f, cx| f.tick(cx));
    assert!(h.closed(id) && h.closed(up));
    assert!(
        h.lines().last().unwrap().ends_with("closed=life"),
        "{:?}",
        h.lines()
    );
}

// ---- The workbench's tunnels (decision 0096): the core's yes, asked again. ----

const BENCH: &str = "169.254.1.6";
/// The device beside it.
const BUILDER: &str = "169.254.1.16";
const NOT_GRANTED: &str = "no grant lets it";

/// A box with a workbench.
fn harness_with_a_workbench() -> Harness {
    let mut h = harness(true);
    h.forward.setup.workbench = Some(crate::workbench::tests::bench());
    h.core = Some(crate::workbench::tests::core(WALL));
    h
}

impl Harness {
    /// Time passes to the out side's next deadline, `n` times.
    fn deadlines(&mut self, n: usize) {
        for _ in 0..n {
            let at = self.forward.next_deadline().expect("a deadline");
            assert!(at.as_millis() > self.now, "no deadline that is past");
            self.now = at.as_millis();
            self.with(|f, cx| f.tick(cx));
        }
    }
}

/// Quiet for hours, it stays; the core is asked every ten seconds and nothing more is written.
#[test]
fn a_workbenchs_tunnel_lasts_while_the_core_says_yes() {
    let mut h = harness_with_a_workbench();
    let (id, up) = opened(&mut h, BENCH);
    let start = h.now;
    h.deadlines(1_080);
    assert_eq!(h.now, start + 3 * 3_600_000);
    assert!(!h.closed(id) && !h.closed(up));
    h.send(id, b"still");
    assert_eq!(h.written_to(up), b"still");
    h.send(up, b"here");
    assert_eq!(h.written_to(id), b"here");
    h.with(|f, cx| f.eof(cx, id));
    assert!(h.closed(id) && h.closed(up));
    let lines = h.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines[0].starts_with("access yes point=connect-out principal=service:system/workbench#")
            && lines[0].ends_with("action=connect resource=system/internet/8.8.8.8:443 by=local"),
        "{lines:?}"
    );
    assert!(
        lines[1].starts_with("tunnel-out device=169.254.1.6"),
        "{lines:?}"
    );
    assert!(lines[1].ends_with("closed=ended"), "{lines:?}");
}

/// The core says no from some instant on: the tunnel ends within one of its intervals, busy or
/// not, in the core's words. This stands where a sign-in device's tunnel has the end of its life.
#[test]
fn a_workbenchs_tunnel_ends_within_an_interval_of_the_cores_no() {
    for taken_back in [
        // The grant is taken back; the box is in no mesh any more.
        (|h: &mut Harness| {
            let core = h.core.as_mut().unwrap();
            core.local_grants(bramble_access::hook::LocalGrants::new());
        }) as fn(&mut Harness),
        |h| h.core = None,
    ] {
        let mut h = harness_with_a_workbench();
        let (id, up) = opened(&mut h, BENCH);
        h.deadlines(3);
        h.now += 1_234;
        h.send(id, b"x");
        h.written_to(up);
        taken_back(&mut h);
        let no = h.now;
        // Busy through the interval: that keeps nothing open.
        h.now += 5_000;
        h.send(up, b"y");
        h.written_to(id);
        assert!(!h.closed(id));
        h.deadlines(1);
        assert!(h.closed(id) && h.closed(up));
        assert!(h.now - no <= 10_000, "{} ms", h.now - no);
        let last = h.lines().last().unwrap().clone();
        assert!(last.ends_with("closed=refused"), "{last}");
        // Nor is one opened from then on.
        let id = h.accept(BENCH);
        h.send(id, b"CONNECT 8.8.8.8:443 HTTP/1.1\r\n\r\n");
        assert!(matches!(read_answer(&h.written_to(id)).status, 403 | 503));
    }
}

/// An address that is not public, a name, and whatever else it asks of the out side, is refused in
/// the core's words before anything goes out.
#[test]
fn a_workbench_reaches_the_internet_and_nothing_else() {
    let mut h = harness_with_a_workbench();
    h.held = vec![ObjectHash::from_bytes([9; 32])];
    let connect = |to: &str| format!("CONNECT {to} HTTP/1.1\r\n\r\n").into_bytes();
    let asks = [
        (connect("example.com:443"), "no address and port"),
        (connect("192.168.1.1:80"), "a private address"),
        (connect("127.0.0.1:22"), "a loopback address"),
        (connect("169.254.1.3:3128"), "a link-local address"),
        (connect("[fd00::1]:80"), "a unique local address"),
        (get("https://api.anthropic.com/v1/messages"), NOT_GRANTED),
        (get("https://relay.example/v1/info"), NOT_GRANTED),
        (b"GET /contact HTTP/1.1\r\n\r\n".to_vec(), NOT_GRANTED),
        (b"GET /held HTTP/1.1\r\n\r\n".to_vec(), NOT_GRANTED),
        (
            b"POST http://169.254.1.1:3128/contact HTTP/1.1\r\nContent-Length: 1\r\n\r\nx".to_vec(),
            NOT_GRANTED,
        ),
    ];
    for (n, (asked, why)) in asks.iter().enumerate() {
        let shown = String::from_utf8_lossy(asked).into_owned();
        let id = h.accept(BENCH);
        h.send(id, asked);
        let a = read_answer(&h.written_to(id));
        assert_eq!(a.status, 403, "{shown}");
        let words = a.text("bramble-refused").unwrap_or_default();
        assert!(words.contains(why), "{shown}: {words}");
        assert!(h.closed(id));
        let is_no = |l: &&String| l.starts_with("access no point=connect-out");
        assert_eq!(h.lines().iter().filter(is_no).count(), n + 1, "{shown}");
    }

    let out = |e: &Effect| matches!(e, Effect::ClientConnect { .. });
    assert!(!h.effects.iter().any(out));
    assert!(h.commands.is_empty());
    // The other devices have what they had.
    let id = h.accept(MEETING);
    h.send(id, b"GET /contact HTTP/1.1\r\n\r\n");
    assert_eq!(read_answer(&h.written_to(id)).status, 200);
}

/// Its tunnels take no one else's place, and past their own bound the quietest gives way.
#[test]
fn a_workbenchs_quietest_tunnel_gives_way() {
    let mut h = harness_with_a_workbench();
    let mut ids = Vec::new();
    for _ in 0..super::BENCH_AT_ONCE {
        ids.push(opened(&mut h, BENCH).0);
        h.now += 1;
    }
    let (first, second) = (ids[0], ids[1]);
    h.send(first, b"busy");
    let bench = Who::Device(BENCH.parse().unwrap());
    assert_eq!(h.with(|f, _| f.at_once(bench)), super::BENCH_AT_ONCE);
    let id = h.accept(MEETING);
    h.send(id, b"GET /contact HTTP/1.1\r\n\r\n");
    assert_eq!(read_answer(&h.written_to(id)).status, 200);
    // Nor does a device beside it, however many it opens: past the bound it has no room of its own.
    for n in 0..=super::BENCH_AT_ONCE {
        let id = h.accept(BUILDER);
        let said = h.written_to(id);
        if n < super::BENCH_AT_ONCE {
            assert!(said.is_empty(), "{n}");
        } else {
            assert_eq!(read_answer(&said).status, 503);
        }
    }
    assert!(!h.closed(second));
    h.now += 1;
    opened(&mut h, BENCH);
    assert!(h.closed(second) && !h.closed(first));
    assert!(h.lines().iter().any(|l| l.ends_with("closed=room")));
    assert_eq!(h.with(|f, _| f.at_once(bench)), super::BENCH_AT_ONCE);
}

/// The device beside the workbench: the node connects to its one port itself, once the core said yes
/// for its service, and what the workbench sent meanwhile goes first. The device itself is let nothing.
#[test]
fn a_workbench_reaches_the_device_beside_it_through_the_node() {
    const PORT: &str = "169.254.1.16:8080";
    let mut h = harness_with_a_workbench();
    let ask = |h: &mut Harness, from: &str| {
        let id = h.accept(from);
        h.send(
            id,
            format!("CONNECT {PORT} HTTP/1.1\r\n\r\nGET /").as_bytes(),
        );
        id
    };
    let id = ask(&mut h, BENCH);
    let connects = |h: &Harness| -> Vec<(ClientId, SocketAddr)> {
        (h.effects.iter())
            .filter_map(|e| match e {
                Effect::ClientConnect { client, to, .. } => Some((*client, *to)),
                _ => None,
            })
            .collect()
    };
    let [(up, to)] = connects(&h)[..] else {
        panic!("one connection");
    };
    assert_eq!(to, PORT.parse().unwrap(), "not the edge");
    h.with(|f, cx| f.connected(cx, up));
    assert_eq!(h.written_to(up), b"GET /", "no CONNECT of the node's");
    assert_eq!(read_answer(&h.written_to(id)).status, 200);
    h.send(up, b"built");
    assert_eq!(h.written_to(id), b"built");
    // Asked again while it lasts, and ended by a no.
    h.deadlines(2);
    assert!(!h.closed(id));
    let core = h.core.as_mut().unwrap();
    core.local_grants(bramble_access::hook::LocalGrants::new());
    h.deadlines(1);
    assert!(h.closed(id) && h.closed(up));
    let lines = h.lines();
    assert!(
        lines[0].contains("principal=service:system/workbench#")
            && lines[0].contains("resource=system/service/beside-builder"),
        "{lines:?}"
    );
    assert!(
        lines.last().unwrap().ends_with("closed=refused"),
        "{lines:?}"
    );

    // Nobody listens there.
    let mut h = harness_with_a_workbench();
    let id = ask(&mut h, BENCH);
    let (up, _) = connects(&h)[0];
    h.with(|f, cx| f.connect_failed(cx, up));
    assert_eq!(read_answer(&h.written_to(id)).status, 502);

    // The device beside it, whatever it asks: by its own port or the Internet.
    let mut h = harness_with_a_workbench();
    for from in [BUILDER, "fe80::10"] {
        for (to, why) in [
            (PORT, NOT_GRANTED),
            ("8.8.8.8:443", NOT_GRANTED),
            ("169.254.1.6:80", "a link-local address"),
        ] {
            let id = h.accept(from);
            h.send(id, format!("CONNECT {to} HTTP/1.1\r\n\r\n").as_bytes());
            let a = read_answer(&h.written_to(id));
            let words = a.text("bramble-refused").unwrap_or_default();
            assert!(
                a.status == 403 && words.contains(why),
                "{from} {to}: {words}"
            );
        }
        let id = h.accept(from);
        h.send(id, b"GET /held HTTP/1.1\r\n\r\n");
        assert_eq!(read_answer(&h.written_to(id)).status, 403);
    }
    assert!(connects(&h).is_empty());
}
