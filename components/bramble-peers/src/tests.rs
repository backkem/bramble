//! Two links in memory, each behind a translation that maps endpoint-independently and filters
//! by address and port (wasmnet's router's default, and a home's), a STUN server between them,
//! and the meeting's part played by hand: descriptions and candidates carried across, the three
//! channels opening, messages both ways.

use std::collections::BTreeSet;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use proptest::prelude::*;

use super::*;

const STUN: &str = "192.0.2.2:3478";

/// A STUN server's success answer to the request `request`, mapping `from`.
fn answer(request: &[u8], from: SocketAddr) -> Option<Vec<u8>> {
    let id = request.get(8..20)?;
    let IpAddr::V4(ip) = from.ip() else {
        return None;
    };
    let mut m = vec![0x01, 0x01, 0x00, 0x0c];
    m.extend_from_slice(&stun::MAGIC.to_be_bytes());
    m.extend_from_slice(id);
    m.extend_from_slice(&[0x00, 0x20, 0x00, 0x08, 0x00, 0x01]);
    m.extend_from_slice(&(from.port() ^ 0x2112).to_be_bytes());
    for (b, k) in ip.octets().iter().zip(stun::MAGIC.to_be_bytes()) {
        m.push(b ^ k);
    }
    Some(m)
}

/// One place: its link, its socket's address, the translation's outer address (none: the
/// socket is reached directly) and the endpoints the inside has sent to.
struct Place {
    link: Link,
    inside: SocketAddr,
    outer: Option<SocketAddr>,
    sessions: BTreeSet<SocketAddr>,
    opened: BTreeSet<u16>,
    got: Vec<(u16, bool, Vec<u8>)>,
}

struct Net {
    now: Instant,
    places: [Place; 2],
    dropped: u64,
    /// Every datagram between the two places is lost (the STUN server still answers).
    cut: bool,
}

impl Net {
    fn new(inside: [&str; 2], outer: [Option<&str>; 2], stun: bool) -> Net {
        let now = Instant::now();
        let place = |i: usize| {
            let inside: SocketAddr = inside[i].parse().unwrap();
            Place {
                link: Link::new(
                    now,
                    inside,
                    &stun
                        .then(|| STUN.parse().unwrap())
                        .into_iter()
                        .collect::<Vec<_>>(),
                    [u8::try_from(i).unwrap(); 12],
                )
                .unwrap(),
                inside,
                outer: outer[i].map(|o| o.parse().unwrap()),
                sessions: BTreeSet::new(),
                opened: BTreeSet::new(),
                got: Vec::new(),
            }
        };
        Net {
            now,
            places: [place(0), place(1)],
            dropped: 0,
            cut: false,
        }
    }

    fn deliver(&mut self, from: SocketAddr, to: SocketAddr, bytes: &[u8]) {
        if to == STUN.parse().unwrap() {
            if let Some(a) = answer(bytes, from) {
                self.deliver(to, from, &a);
            }
            return;
        }
        if self.cut && from != STUN.parse().unwrap() {
            self.dropped += 1;
            return;
        }
        let now = self.now;
        for p in &mut self.places {
            let at = p.outer.unwrap_or(p.inside);
            if at != to {
                continue;
            }
            if p.outer.is_some() && !p.sessions.contains(&from) {
                self.dropped += 1;
                return;
            }
            p.link.receive(now, from, bytes);
            return;
        }
        self.dropped += 1;
    }

    /// Moves every datagram and every event until nothing moves, then advances the clock.
    fn step(&mut self) {
        loop {
            let mut moved = false;
            for i in 0..2 {
                while let Some((to, bytes)) = self.places[i].link.poll_transmit() {
                    let p = &mut self.places[i];
                    p.sessions.insert(to);
                    let from = p.outer.unwrap_or(p.inside);
                    self.deliver(from, to, &bytes);
                    moved = true;
                }
                while let Some(e) = self.places[i].link.poll_event() {
                    moved = true;
                    match e {
                        Event::Description { offer, sdp } => {
                            assert!(!sdp.contains("a=candidate"), "{sdp}");
                            self.places[1 - i].link.set_remote(offer, &sdp);
                            if offer {
                                self.places[1 - i].link.describe(false);
                            }
                        }
                        Event::Candidate(line) => self.places[1 - i].link.add_candidate(&line),
                        Event::ChannelOpen(c) => {
                            self.places[i].opened.insert(c);
                        }
                        Event::Message {
                            channel,
                            text,
                            data,
                        } => self.places[i].got.push((channel, text, data)),
                    }
                }
            }
            if !moved {
                break;
            }
        }
        let next = self.places[0]
            .link
            .deadline()
            .min(self.places[1].link.deadline());
        self.now = next.max(self.now + Duration::from_millis(1));
        for p in &mut self.places {
            p.link.timeout(self.now);
        }
    }

    /// Offers from place 0 and steps until both have the three channels, or 30 s pass.
    fn link(&mut self) -> Duration {
        let start = self.now;
        self.places[0].link.describe(true);
        while self.places.iter().any(|p| p.opened.len() < 3) {
            assert!(
                self.now - start < Duration::from_secs(30),
                "no link in 30 s: {:?}",
                self.places.iter().map(|p| &p.opened).collect::<Vec<_>>()
            );
            self.step();
        }
        self.now - start
    }
}

/// Behind two translations at the same inside address (two boxes' meeting devices), each link
/// learns its reflexive address from the STUN server, trickles it, and the two link: three
/// channels open at each end and carry a frame one way and an owner line the other.
#[test]
fn two_links_behind_two_translations() {
    let mut net = Net::new(
        ["169.254.1.2:49152", "169.254.1.2:49152"],
        [Some("192.0.2.20:1024"), Some("192.0.2.21:1024")],
        true,
    );
    let took = net.link();
    assert!(took < Duration::from_secs(10), "{took:?}");
    let frame = vec![7u8; 1514];
    assert!(net.places[0].link.send(2, false, &frame));
    assert!(net.places[1].link.send(1, true, b"{\"owner\":1}"));
    for _ in 0..20 {
        net.step();
    }
    assert!(net.places[1].got.contains(&(2, false, frame)));
    assert!(
        net.places[0]
            .got
            .contains(&(1, true, b"{\"owner\":1}".to_vec()))
    );
    for p in &net.places {
        let (after, counters) = p.link.opened().unwrap();
        assert!(after <= took);
        assert!(counters.sent > 0 && counters.received > 0);
        assert!(!p.link.is_over());
    }
}

/// With no STUN server and addresses ICE takes, the host candidates alone link.
#[test]
fn two_links_by_their_host_candidates() {
    let mut net = Net::new(["127.0.0.1:1000", "127.0.0.2:2000"], [None, None], false);
    net.link();
}

/// A link's events: its description first, then its candidates, the last one empty.
#[test]
fn a_description_comes_before_its_candidates() {
    let now = Instant::now();
    let mut link = Link::new(now, "127.0.0.1:1000".parse().unwrap(), &[], [0; 12]).unwrap();
    assert_eq!(link.poll_event(), None);
    link.describe(true);
    assert!(matches!(
        link.poll_event(),
        Some(Event::Description { offer: true, .. })
    ));
    assert!(matches!(link.poll_event(), Some(Event::Candidate(c)) if c.contains("typ host")));
    assert_eq!(link.poll_event(), Some(Event::Candidate(String::new())));
}

/// A STUN server that never answers: four requests, then the candidates end without one.
#[test]
fn a_silent_stun_server_is_given_up() {
    let mut now = Instant::now();
    let mut link = Link::new(
        now,
        "169.254.1.2:5000".parse().unwrap(),
        &[STUN.parse().unwrap()],
        [1; 12],
    )
    .unwrap();
    link.describe(true);
    let mut requests = 0;
    for _ in 0..100 {
        while let Some((to, _)) = link.poll_transmit() {
            if to == STUN.parse().unwrap() {
                requests += 1;
            }
        }
        now = link.deadline().max(now + Duration::from_millis(1));
        link.timeout(now);
    }
    assert_eq!(requests, STUN_TRIES);
    let events: Vec<_> = std::iter::from_fn(|| link.poll_event()).collect();
    assert_eq!(events.last(), Some(&Event::Candidate(String::new())));
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(
        link.poll_note(),
        Some(Note::Silent {
            server: STUN.parse().unwrap()
        })
    );
    assert!(link.offered().is_empty());
}

/// Steps one link alone, answering each Binding request to a server in `answering` as a server
/// that saw it come from `seen`, until `until` has passed; the requests each server got.
fn run_alone(
    link: &mut Link,
    mut now: Instant,
    answering: &[SocketAddr],
    seen: SocketAddr,
    until: Duration,
) -> Vec<SocketAddr> {
    let end = now + until;
    let mut asked = Vec::new();
    while now < end {
        while let Some((to, bytes)) = link.poll_transmit() {
            asked.push(to);
            if answering.contains(&to)
                && let Some(a) = answer(&bytes, seen)
            {
                link.receive(now, to, &a);
            }
        }
        now = link.deadline().max(now + Duration::from_millis(1)).min(end);
        link.timeout(now);
    }
    asked
}

/// Several servers are asked at once (a box's `--stun` and its uplink's own): each answer is a
/// note, a new address a candidate offered at once, and a silent server delays only the end of
/// the candidates, by [`STUN_TRIES`] requests.
#[test]
fn several_servers_are_asked_at_once_and_a_silent_one_only_delays_the_end() {
    let now = Instant::now();
    let (uplink, server, silent): (SocketAddr, SocketAddr, SocketAddr) = (
        "10.255.255.2:3478".parse().unwrap(),
        STUN.parse().unwrap(),
        "192.0.2.3:3478".parse().unwrap(),
    );
    let mut link = Link::new(
        now,
        "169.254.1.2:5000".parse().unwrap(),
        &[server, silent, uplink, server],
        [3; 12],
    )
    .unwrap();
    link.describe(true);
    let first: Vec<_> = std::iter::from_fn(|| link.poll_transmit())
        .map(|(to, _)| to)
        .collect();
    assert_eq!(first, [server, silent, uplink], "each once, at once");
    // The two that answer saw different addresses (the uplink a LAN address, the server the
    // home router's), then the silent one is given up.
    let seen_lan: SocketAddr = "192.168.1.20:40000".parse().unwrap();
    for (from, seen) in [
        (uplink, seen_lan),
        (server, "203.0.113.7:40000".parse().unwrap()),
    ] {
        let request = stun::binding_request(&[3; 12]);
        link.receive(now, from, &answer(&request, seen).unwrap());
    }
    let events: Vec<_> = std::iter::from_fn(|| link.poll_event()).collect();
    let candidates: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::Candidate(c) => Some(c.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(candidates.len(), 2, "no end yet: {events:?}");
    assert!(candidates[0].contains("192.168.1.20 40000 typ srflx"));
    assert!(candidates[1].contains("203.0.113.7 40000 typ srflx"));
    assert_eq!(
        link.offered(),
        [seen_lan, "203.0.113.7:40000".parse().unwrap()]
    );
    let asked = run_alone(&mut link, now, &[], seen_lan, Duration::from_secs(10));
    assert!(asked.iter().all(|a| *a == silent), "{asked:?}");
    assert_eq!(asked.len(), usize::try_from(STUN_TRIES).unwrap() - 1);
    assert_eq!(link.poll_event(), Some(Event::Candidate(String::new())));
    let notes: Vec<_> = std::iter::from_fn(|| link.poll_note()).collect();
    assert!(
        matches!(&notes[0], Note::Reflexive { server: s, candidate: Some(_), .. } if *s == uplink)
    );
    assert!(
        matches!(&notes[1], Note::Reflexive { server: s, candidate: Some(_), .. } if *s == server)
    );
    assert_eq!(notes[2], Note::Silent { server: silent });
}

/// Two servers that saw the same address (a machine on the Internet, or one mapping seen from
/// two sides): one candidate, and the second answer says it was no new one.
#[test]
fn the_same_address_from_two_servers_is_one_candidate() {
    let now = Instant::now();
    let (a, b): (SocketAddr, SocketAddr) =
        ("10.255.255.2:3478".parse().unwrap(), STUN.parse().unwrap());
    let seen: SocketAddr = "198.51.100.1:50000".parse().unwrap();
    let mut link = Link::new(now, "169.254.1.2:5000".parse().unwrap(), &[a, b], [4; 12]).unwrap();
    link.describe(true);
    run_alone(&mut link, now, &[a, b], seen, Duration::from_millis(10));
    let events: Vec<_> = std::iter::from_fn(|| link.poll_event()).collect();
    assert_eq!(events.len(), 3, "{events:?}");
    assert_eq!(events.last(), Some(&Event::Candidate(String::new())));
    let notes: Vec<_> = std::iter::from_fn(|| link.poll_note()).collect();
    assert!(
        matches!(&notes[0], Note::Reflexive { mapped, candidate: Some(_), .. } if *mapped == seen)
    );
    assert!(
        matches!(&notes[1], Note::Reflexive { mapped, candidate: None, .. } if *mapped == seen)
    );
    assert_eq!(link.offered(), [seen]);
}

/// A server known by name: the candidates do not end while its lookup is out, and end once it
/// found nothing; one it found is asked from then on.
#[test]
fn a_server_being_looked_up_holds_the_end_of_the_candidates() {
    let now = Instant::now();
    let mut link = Link::new(now, "169.254.1.2:5000".parse().unwrap(), &[], [5; 12]).unwrap();
    link.await_server();
    link.await_server();
    link.describe(true);
    assert!(matches!(link.poll_event(), Some(Event::Description { .. })));
    assert_eq!(link.poll_event(), None);
    link.server_known(None);
    assert_eq!(link.poll_event(), None, "one lookup is still out");
    link.server_known(Some(STUN.parse().unwrap()));
    assert_eq!(
        link.poll_transmit().map(|(to, _)| to),
        Some(STUN.parse::<SocketAddr>().unwrap())
    );
    let seen: SocketAddr = "203.0.113.9:4000".parse().unwrap();
    run_alone(
        &mut link,
        now,
        &[STUN.parse().unwrap()],
        seen,
        Duration::from_millis(600),
    );
    let events: Vec<_> = std::iter::from_fn(|| link.poll_event()).collect();
    assert!(matches!(&events[0], Event::Candidate(c) if c.contains("203.0.113.9 4000")));
    assert_eq!(events.get(1), Some(&Event::Candidate(String::new())));
}

/// Two links whose datagrams never reach each other (two routers that map each destination to
/// its own port, where only a relay server would help): ICE gives up, each link is over without
/// a channel, and each knows what it offered and what it heard, to say why.
#[test]
fn a_link_no_pair_reaches_ends_and_knows_both_sides_candidates() {
    let mut net = Net::new(
        ["169.254.1.2:49152", "169.254.1.2:49152"],
        [Some("192.0.2.20:1024"), Some("192.0.2.21:1024")],
        true,
    );
    net.cut = true;
    let start = net.now;
    net.places[0].link.describe(true);
    while !net.places.iter().all(|p| p.link.is_over()) {
        assert!(
            net.now - start < Duration::from_secs(120),
            "still not over after 120 s"
        );
        net.step();
    }
    eprintln!("over after {:?}", net.now - start);
    for (i, p) in net.places.iter().enumerate() {
        assert!(p.opened.is_empty());
        assert!(p.link.opened().is_none());
        let own: SocketAddr = format!("192.0.2.{}:1024", 20 + i).parse().unwrap();
        let other: SocketAddr = format!("192.0.2.{}:1024", 21 - i).parse().unwrap();
        assert_eq!(p.link.offered(), [own]);
        assert_eq!(p.link.heard(), [other]);
    }
}

/// A box's link told where its machine's loopback is (section 11.12): the uplink's answer naming
/// the inside address goes out as `127.0.0.1`, which a browser on the machine reaches, while the
/// note keeps what the server saw; a peer's candidate at `127.0.0.1` is heard as it was sent and
/// reached at the inside address.
#[test]
fn the_machines_loopback_is_offered_and_heard_as_the_machine_names_it() {
    let now = Instant::now();
    let uplink: SocketAddr = "10.255.255.2:3478".parse().unwrap();
    let inside: SocketAddr = "198.51.100.1:40000".parse().unwrap();
    let mut a = Link::new(now, "169.254.1.2:5000".parse().unwrap(), &[uplink], [3; 12]).unwrap();
    a.loopback_at("198.51.100.1".parse().unwrap());
    a.describe(true);
    run_alone(&mut a, now, &[uplink], inside, Duration::from_millis(100));
    let events: Vec<Event> = std::iter::from_fn(|| a.poll_event()).collect();
    let Some(Event::Description { sdp: offer, .. }) = events.first() else {
        panic!("{events:?}");
    };
    assert!(
        events.iter().any(|e| matches!(e, Event::Candidate(c)
            if c.contains(" 127.0.0.1 40000 typ srflx") && !c.contains("198.51.100.1"))),
        "{events:?}"
    );
    assert_eq!(a.offered(), ["127.0.0.1:40000".parse().unwrap()]);
    assert!(matches!(
        a.poll_note(),
        Some(Note::Reflexive { mapped, candidate: Some(c), .. })
            if mapped == inside && c.contains(" 127.0.0.1 ")
    ));
    // A peer on the machine, at 127.0.0.1: heard as sent, reached at the inside address.
    let sent_to = checks_to_a_peer_at_the_loopback(&mut a, offer, now);
    assert_eq!(a.heard(), ["127.0.0.1:6000".parse().unwrap()]);
    assert!(
        sent_to.contains(&"198.51.100.1:6000".parse().unwrap()),
        "{sent_to:?}"
    );
    assert!(
        !sent_to.contains(&"127.0.0.1:6000".parse().unwrap()),
        "{sent_to:?}"
    );
}

/// A box and a page of one machine link: the box's link reaches the page at the inside address and
/// hears it from there, the page sees the box at `127.0.0.1` (the uplink's socket). A stranger's
/// first DTLS flight, sent to both from the start, stops neither.
#[test]
fn a_box_and_a_page_of_one_machine_link_past_a_strangers_dtls() {
    let hello = one_machine(None);
    assert_eq!(hello.first(), Some(&22));
    one_machine(Some(&hello));
}

/// Links a box's link and a page's on one machine, a stranger sending both `stranger` all the
/// while; the first DTLS datagram the box's link was sent by the page's.
fn one_machine(stranger: Option<&[u8]>) -> Vec<u8> {
    let at = |a: &str| a.parse::<SocketAddr>().unwrap();
    let uplink = at("10.255.255.2:3478");
    let (page_inside, page) = (at("198.51.100.1:6000"), at("127.0.0.1:6000"));
    let (box_inside, box_outer) = (at("198.51.100.1:40000"), at("127.0.0.1:40000"));
    let mut now = Instant::now();
    let mut a = Link::new(now, at("169.254.1.2:5000"), &[uplink], [3; 12]).unwrap();
    a.loopback_at("198.51.100.1".parse().unwrap());
    let mut b = Link::new(now, page, &[], [4; 12]).unwrap();
    a.describe(true);
    let end = now + Duration::from_secs(10);
    let mut opened = [0; 2];
    let mut hello = Vec::new();
    while opened != [3, 3] {
        assert!(now < end, "no link in 10 s: channels open {opened:?}");
        if let Some(bytes) = stranger {
            a.receive(now, at("203.0.113.9:9"), bytes);
            b.receive(now, at("203.0.113.9:9"), bytes);
        }
        let mut moved = true;
        while moved {
            moved = false;
            while let Some((to, bytes)) = a.poll_transmit() {
                moved = true;
                if to == uplink {
                    a.receive(now, uplink, &answer(&bytes, box_inside).unwrap());
                } else if to == page_inside {
                    b.receive(now, box_outer, &bytes);
                }
            }
            while let Some((to, bytes)) = b.poll_transmit() {
                moved = true;
                if to == box_outer {
                    if hello.is_empty() && bytes.first() == Some(&22) {
                        hello.clone_from(&bytes);
                    }
                    a.receive(now, page_inside, &bytes);
                }
            }
            for (i, opened) in opened.iter_mut().enumerate() {
                let (from, to) = match i {
                    0 => (&mut a, &mut b),
                    _ => (&mut b, &mut a),
                };
                while let Some(e) = from.poll_event() {
                    moved = true;
                    match e {
                        Event::Description { offer, sdp } => {
                            to.set_remote(offer, &sdp);
                            if offer {
                                to.describe(false);
                            }
                        }
                        Event::Candidate(line) => to.add_candidate(&line),
                        Event::ChannelOpen(_) => *opened += 1,
                        Event::Message { .. } => {}
                    }
                }
            }
        }
        now = a
            .deadline()
            .min(b.deadline())
            .max(now + Duration::from_millis(1));
        a.timeout(now);
        b.timeout(now);
    }
    hello
}

/// A link not told where the machine's loopback is (its box's grant does not name the
/// loopback): a peer's `127.0.0.1` is taken as given, and nothing goes to the inside alias.
#[test]
fn a_link_not_told_of_the_loopback_translates_nothing() {
    let now = Instant::now();
    let mut a = Link::new(now, "169.254.1.2:5000".parse().unwrap(), &[], [7; 12]).unwrap();
    a.describe(true);
    let events: Vec<Event> = std::iter::from_fn(|| a.poll_event()).collect();
    let Some(Event::Description { sdp: offer, .. }) = events.first() else {
        panic!("{events:?}");
    };
    let sent_to = checks_to_a_peer_at_the_loopback(&mut a, offer, now);
    assert_eq!(a.heard(), ["127.0.0.1:6000".parse().unwrap()]);
    assert!(
        sent_to.contains(&"127.0.0.1:6000".parse().unwrap()),
        "{sent_to:?}"
    );
    assert!(
        sent_to.iter().all(|s| s.ip().to_string() != "198.51.100.1"),
        "{sent_to:?}"
    );
}

/// A peer at `127.0.0.1:6000` answers `a`'s offer and trickles its host candidate to it; where
/// `a` then sends its checks.
fn checks_to_a_peer_at_the_loopback(
    a: &mut Link,
    offer: &str,
    now: Instant,
) -> BTreeSet<SocketAddr> {
    let mut b = Link::new(now, "127.0.0.1:6000".parse().unwrap(), &[], [4; 12]).unwrap();
    b.set_remote(true, offer);
    b.describe(false);
    let theirs: Vec<Event> = std::iter::from_fn(|| b.poll_event()).collect();
    let Some(Event::Description { sdp: answer, .. }) = theirs.first() else {
        panic!("{theirs:?}");
    };
    a.set_remote(false, answer);
    for e in &theirs {
        if let Event::Candidate(c) = e {
            a.add_candidate(c);
        }
    }
    let mut sent_to = BTreeSet::new();
    let mut t = now;
    for _ in 0..20 {
        while let Some((to, _)) = a.poll_transmit() {
            sent_to.insert(to);
        }
        t = a.deadline().max(t + Duration::from_millis(1));
        a.timeout(t);
    }
    sent_to
}

/// Link `a` that never reaches the other end, whose datagrams all go nowhere: it offers (or
/// answers) and hears `candidate` (an mDNS name: nothing it can use; an address: a pair whose
/// checks are never answered). Steps it alone until it is over; how long that took.
fn left_alone(offers: bool, candidate: &str) -> (Link, Duration) {
    let start = Instant::now();
    let mut a = Link::new(start, "127.0.0.1:5000".parse().unwrap(), &[], [8; 12]).unwrap();
    let mut b = Link::new(start, "127.0.0.2:6000".parse().unwrap(), &[], [9; 12]).unwrap();
    let (first, second) = if offers {
        (&mut a, &mut b)
    } else {
        (&mut b, &mut a)
    };
    first.describe(true);
    let Some(Event::Description { sdp: offer, .. }) = first.poll_event() else {
        panic!("no offer");
    };
    second.set_remote(true, &offer);
    second.describe(false);
    let Some(Event::Description { sdp: answer, .. }) = second.poll_event() else {
        panic!("no answer");
    };
    first.set_remote(false, &answer);
    a.add_candidate(candidate);
    let mut now = start;
    while !a.is_over() {
        while a.poll_transmit().is_some() {}
        assert!(
            now - start <= GIVE_UP,
            "still not over at {:?}",
            now - start
        );
        now = a.deadline().max(now + Duration::from_millis(1));
        a.timeout(now);
    }
    (a, now - start)
}

/// A link that never opens a channel is over no later than [`GIVE_UP`] after its making, so its
/// caller says so in words (`peers-unlinked`) rather than waiting in silence (section 11.13):
/// whether it offers or answers, whether it heard nothing it can use (a browser's mDNS name alone)
/// or a candidate whose checks are never answered. What ends it is str0m's DTLS handshake timeout
/// (about 25 to 28 s, by its random retransmissions) for an end whose DTLS starts, or the bound.
#[test]
fn a_link_that_never_opens_is_over_within_the_bound() {
    for offers in [true, false] {
        for candidate in [
            "candidate:1 1 udp 2113937151 0b6e1c9a-1111.local 54400 typ host",
            "candidate:1 1 udp 2113937151 127.0.0.2 6000 typ host",
        ] {
            let (a, took) = left_alone(offers, candidate);
            eprintln!("offers={offers} heard={:?}: over after {took:?}", a.heard());
            assert!(took <= GIVE_UP, "{took:?}");
            assert!(a.opened().is_none());
            assert_eq!(a.offered(), ["127.0.0.1:5000".parse().unwrap()]);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// The loopback's translation changes a candidate line's address and nothing else, only when
    /// the address is the one translated, and back again gives the line it was.
    #[test]
    fn a_line_is_readdressed_at_its_address_alone(
        ip in any::<[u8; 4]>(), port in any::<u16>(), from in any::<[u8; 4]>(), to in any::<[u8; 4]>(),
        same in any::<bool>(),
    ) {
        let from = IpAddr::from(from);
        let to = IpAddr::from(to);
        let ip = if same { from } else { IpAddr::from(ip) };
        let line = format!("candidate:1 1 udp 2130706431 {ip} {port} typ srflx raddr {ip} rport 9");
        let out = readdressed(&line, from, to);
        if ip == from {
            prop_assert_eq!(
                out.clone(),
                format!("candidate:1 1 udp 2130706431 {to} {port} typ srflx raddr {ip} rport 9")
            );
            prop_assert_eq!(readdressed(&out, to, from), line);
        } else {
            prop_assert_eq!(out, line);
        }
    }

    /// Datagrams of any bytes, from the STUN server or anyone, never panic a link or end it.
    #[test]
    fn any_datagram_is_taken_without_harm(
        datagrams in proptest::collection::vec(
            (any::<bool>(), proptest::collection::vec(any::<u8>(), 0..200)), 0..16)
    ) {
        let now = Instant::now();
        let mut link = Link::new(
            now,
            "169.254.1.2:5000".parse().unwrap(),
            &[STUN.parse().unwrap()],
            [2; 12],
        )
        .unwrap();
        link.describe(true);
        for (from_stun, bytes) in datagrams {
            let from = if from_stun { STUN } else { "192.0.2.99:7" };
            link.receive(now, from.parse().unwrap(), &bytes);
        }
        prop_assert!(!link.is_over());
    }

    /// Any candidate line, read or not, never panics a link; what it heard is only addresses
    /// of lines that name one.
    #[test]
    fn any_candidate_line_is_taken_without_harm(line in "[ -~]{0,120}") {
        let now = Instant::now();
        let mut link =
            Link::new(now, "169.254.1.2:5000".parse().unwrap(), &[], [6; 12]).unwrap();
        link.describe(true);
        link.add_candidate(&line);
        prop_assert!(link.heard().len() <= 1);
        prop_assert!(!link.is_over());
    }
}
