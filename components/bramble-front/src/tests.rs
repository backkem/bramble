use super::*;
use proptest::prelude::*;

const SERVICE: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 250);

fn pairs(p: &[(&str, &str)]) -> Vec<(String, String)> {
    p.iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn names(n: &[&str]) -> Vec<String> {
    n.iter().map(|s| (*s).to_owned()).collect()
}

/// Runs `r`'s timers until `until` ns, collecting what it sent and noted.
fn run(r: &mut Responder, until: u64) -> (Vec<Packet>, Vec<Note>) {
    let (mut out, mut notes) = (Vec::new(), Vec::new());
    while let Some(at) = r.next_deadline().filter(|at| *at <= until) {
        let (o, n) = r.tick(at);
        out.extend(o);
        notes.extend(n);
    }
    (out, notes)
}

fn kinds(notes: &[Note]) -> Vec<&'static str> {
    notes.iter().map(|(k, _)| *k).collect()
}

fn field<'a>(note: &'a Note, key: &str) -> Option<&'a str> {
    note.1
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

#[test]
fn settings_from_config() {
    let s = Settings::from_config(pairs(&[
        ("ipv4", "10.0.0.250/24"),
        ("mac", "02:00:00:00:00:01"),
        ("app.bramble-front.relay", "10.0.0.1:80"),
        ("app.bramble-front.names", "site,noticeboard,site"),
        ("app.other.x", "y"),
    ]))
    .unwrap();
    assert_eq!(s.address, SERVICE);
    assert_eq!(s.listen, DEFAULT_LISTEN);
    assert_eq!(s.relay, "10.0.0.1:80".parse().unwrap());
    assert_eq!(s.names, names(&["site", "noticeboard"]));
    for (p, needle) in [
        (vec![("app.bramble-front.relay", "10.0.0.1:80")], "ipv4"),
        (vec![("ipv4", "10.0.0.250/24")], "relay: required"),
        (
            vec![
                ("ipv4", "10.0.0.250/24"),
                ("app.bramble-front.relay", "10.0.0.1:80"),
                ("app.bramble-front.names", "Site"),
            ],
            "not a DNS label",
        ),
        (
            vec![
                ("ipv4", "10.0.0.250/24"),
                ("app.bramble-front.relay", "10.0.0.1:80"),
                ("app.bramble-front.colour", "red"),
            ],
            "colour: not a key",
        ),
    ] {
        let err = Settings::from_config(pairs(&p)).unwrap_err();
        assert!(err.contains(needle), "{err:?} lacks {needle:?}");
    }
}

#[test]
fn a_name_is_probed_announced_and_then_answered() {
    let mut r = Responder::new(SERVICE, &names(&["noticeboard"]), 0);
    assert_eq!(r.names(), vec![("noticeboard", "noticeboard.local", false)]);
    let (out, notes) = run(&mut r, 5_000 * MS);
    assert_eq!(out.len(), 5, "three probes, two announcements");
    assert_eq!(kinds(&notes), ["front-probing", "front-named"], "{notes:?}");
    assert_eq!(field(&notes[1], "name"), Some("noticeboard.local"));
    assert_eq!(field(&notes[1], "address"), Some("10.0.0.250"));
    let probe = &out[0].message;
    assert!(
        probe.questions[0].unicast_response(),
        "the first probe asks QU"
    );
    assert_eq!(probe.authorities[0].data, RData::A(SERVICE));
    assert_eq!(r.names(), vec![("noticeboard", "noticeboard.local", true)]);
    assert_eq!(r.next_deadline(), None, "nothing more to send at rest");

    // A one-shot querier (as a netstack's resolver asks), for A and then AAAA.
    let visitor: SocketAddr = "10.0.0.101:40000".parse().unwrap();
    let mut q = Message::query(77, "noticeboard.local", rtype::A);
    q.flags = 0;
    let (out, notes) = r.on_packet(6_000 * MS, visitor, &q.encode());
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].to, Dest::Unicast(visitor));
    assert_eq!(out[0].message.id, 77);
    assert_eq!(out[0].message.questions, q.questions);
    assert_eq!(out[0].message.answers[0].data, RData::A(SERVICE));
    assert_eq!(out[0].message.answers[0].ttl, LEGACY_TTL);
    assert_eq!(field(&notes[0], "mode"), Some("legacy-unicast"));
    let mut q6 = Message::query(78, "noticeboard.local", rtype::AAAA);
    q6.flags = 0;
    let (out, _) = r.on_packet(6_000 * MS, visitor, &q6.encode());
    assert_eq!(out.len(), 1, "a one-shot AAAA is answered: no records");
    assert!(out[0].message.answers.is_empty());
    // An mDNS querier: multicast; another name: nothing.
    let peer: SocketAddr = "10.0.0.7:5353".parse().unwrap();
    let (out, _) = r.on_packet(6_000 * MS, peer, &q.encode());
    assert_eq!(out[0].to, Dest::Group);
    let other = Message::query(1, "site.local", rtype::A);
    assert!(
        r.on_packet(6_000 * MS, visitor, &other.encode())
            .0
            .is_empty()
    );
}

#[test]
fn a_name_held_on_the_lan_is_renamed_and_the_same_record_is_no_conflict() {
    let mut r = Responder::new(SERVICE, &names(&["noticeboard", "site"]), 0);
    let other: SocketAddr = "10.0.0.50:5353".parse().unwrap();
    // The same record from another front of this site: no conflict.
    let same = Message {
        flags: 0x8400,
        answers: vec![Record {
            name: "noticeboard.local".into(),
            rtype: rtype::A,
            class: CLASS_IN | MDNS_CLASS_BIT,
            ttl: TTL,
            data: RData::A(SERVICE),
        }],
        ..Message::default()
    };
    let (_, notes) = r.on_packet(MS, other, &same.encode());
    assert!(notes.is_empty(), "{notes:?}");
    // Another host defends the name with its own address while it is probed.
    let mut theirs = same.clone();
    theirs.answers[0].data = RData::A(Ipv4Addr::new(10, 0, 0, 50));
    let (_, notes) = r.on_packet(MS, other, &theirs.encode());
    assert_eq!(kinds(&notes), ["front-conflict", "front-renamed"]);
    assert_eq!(field(&notes[1], "to"), Some("noticeboard-2.local"));
    let (_, notes) = run(&mut r, 5_000 * MS);
    let named: Vec<&str> = notes
        .iter()
        .filter(|n| n.0 == "front-named")
        .filter_map(|n| field(n, "name"))
        .collect();
    assert!(named.contains(&"noticeboard-2.local"), "{named:?}");
    assert!(named.contains(&"site.local"), "{named:?}");
    assert_eq!(
        r.names(),
        vec![
            ("noticeboard", "noticeboard-2.local", true),
            ("site", "site.local", true)
        ]
    );
}

#[test]
fn two_fronts_probing_alike_both_go_on() {
    let mut r = Responder::new(SERVICE, &names(&["site"]), 0);
    let mut probe = Message::query(0, "site.local", rtype::ANY);
    probe.flags = 0;
    probe.authorities = vec![Record {
        name: "site.local".into(),
        rtype: rtype::A,
        class: CLASS_IN,
        ttl: TTL,
        data: RData::A(SERVICE),
    }];
    let (_, notes) = r.on_packet(MS, "10.0.0.250:5353".parse().unwrap(), &probe.encode());
    assert!(notes.is_empty(), "equal records: no tiebreak lost");
    // A probe with a later address wins against ours.
    probe.authorities[0].data = RData::A(Ipv4Addr::new(10, 0, 0, 251));
    let (_, notes) = r.on_packet(MS, "10.0.0.251:5353".parse().unwrap(), &probe.encode());
    assert_eq!(kinds(&notes), ["front-probe-lost"]);
}

proptest! {
    #[test]
    fn any_datagram_is_handled_without_panic(
        bytes in proptest::collection::vec(any::<u8>(), 0..300),
        port in any::<u16>(),
    ) {
        let mut r = Responder::new(SERVICE, &names(&["a", "b"]), 0);
        let from = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 9)), port);
        let _ = r.on_packet(0, from, &bytes);
        let _ = run(&mut r, 5_000 * MS);
        let _ = r.on_packet(5_000 * MS, from, &bytes);
    }

    #[test]
    fn every_valid_name_is_claimed_and_held(name in "[a-z0-9]([a-z0-9-]{0,40}[a-z0-9])?") {
        prop_assert!(is_name(&name));
        let mut r = Responder::new(SERVICE, std::slice::from_ref(&name), 0);
        let _ = run(&mut r, 5_000 * MS);
        let held = format!("{name}.local");
        prop_assert_eq!(r.names(), vec![(name.as_str(), held.as_str(), true)]);
    }
}
