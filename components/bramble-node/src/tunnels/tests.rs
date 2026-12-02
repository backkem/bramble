use super::*;
use bramble_membership::SecretKey;

fn id(n: u8) -> NodeId {
    SecretKey::from_bytes(&[n; 32]).node_id()
}

fn ops(requests: &[Request]) -> Vec<TunnelOp> {
    requests
        .iter()
        .filter_map(|r| match r {
            Request::Tunnel(op) => Some(op.clone()),
            _ => None,
        })
        .collect()
}

fn lines(requests: &[Request], kind: &str) -> Vec<String> {
    requests
        .iter()
        .filter_map(|r| match r {
            Request::Print(l) if l.starts_with(&format!("{kind} ")) => Some(l.clone()),
            _ => None,
        })
        .collect()
}

fn page(events: &[(&str, TunnelChange)]) -> TunnelPage {
    TunnelPage {
        events: events
            .iter()
            .map(|(t, c)| TunnelEvent {
                tunnel: (*t).to_owned(),
                change: c.clone(),
            })
            .collect(),
        missed: 0,
    }
}

const A: &str = "203.0.113.1:6081";
const B: &str = "203.0.113.2:6081";
const C: &str = "203.0.113.3:6081";

fn sa(text: &str) -> SocketAddr {
    text.parse().unwrap()
}

fn sys(n: u16) -> SocketAddrV6 {
    format!("[fd62:7261:6d00::{n}]:7000").parse().unwrap()
}

fn contact() -> Contact {
    Contact {
        node: id(1),
        system: sys(1),
        outer: A.parse().unwrap(),
    }
}

fn t(ms: u64) -> Time {
    Time::from_millis(ms)
}

fn given(e: &str) -> Option<Reach> {
    Reach::new(&[(Outer::Given, sa(e))])
}

fn seen(e: &str) -> Option<Reach> {
    Reach::new(&[(Outer::Reflexive, sa(e))])
}

/// The others as the map names them: `(n, reach)` for box `n`, its system address `sys(n)`.
fn remotes(others: &[(u8, Option<Reach>)]) -> BTreeMap<NodeId, Remote> {
    others
        .iter()
        .map(|(n, reach)| {
            (
                id(*n),
                Remote {
                    system: sys(u16::from(*n)),
                    reach: reach.clone(),
                },
            )
        })
        .collect()
}

#[test]
fn a_reachable_box_and_a_newcomer_want_the_two_ends_of_one_tunnel() {
    let mut a = Tunnels::new(id(1), Some(sys(1)), Some(A.parse().unwrap()), None);
    let mut b = Tunnels::new(id(2), Some(sys(2)), None, Some(contact()));
    assert!(
        !a.wants_router(),
        "a reachable box waits until it is a member"
    );
    assert!(b.wants_router(), "a newcomer needs its tunnel to join");
    assert!(
        ops(&a.router_programmed(false)).is_empty(),
        "no entry before membership"
    );
    let (Some(TunnelOp::Add(entry)), Some(TunnelOp::Add(contact))) = (
        ops(&a.router_programmed(true)).pop(),
        ops(&b.router_programmed(false)).pop(),
    ) else {
        panic!("both add their end");
    };
    assert_eq!(
        (entry.name.as_str(), contact.name.as_str()),
        (ENTRY, CONTACT)
    );
    assert_eq!(entry.id, contact.id, "the same id at both ends");
    assert_eq!(entry.id, bramble_appnet::entry_tunnel_id(&id(1)));
    assert!(entry.peers.is_empty(), "the entry tunnel waits to be found");
    assert_eq!(contact.peers, vec![A.parse::<SocketAddr>().unwrap()]);
    assert_ne!(entry.local, contact.local);
    // The entry tunnel carries the whole system prefix back, and lets in only the node's
    // link port; the contact tunnel carries the contact's system address.
    assert_eq!(
        entry.routes,
        vec![("fd62:7261:6d00::".parse().unwrap(), 48)]
    );
    assert_eq!(entry.inbound, vec![Allow::TcpTo((*sys(1).ip(), 128), 7000)]);
    assert_eq!(contact.routes, vec![(*sys(1).ip(), 128)]);
    assert!(contact.inbound.is_empty());
    assert_eq!((entry.liveness, contact.liveness), (None, None));
    // Programmed again: nothing added twice.
    assert!(ops(&a.router_programmed(true)).is_empty());
}

#[test]
fn events_are_followed_and_a_failed_contact_is_tried_again() {
    let mut b = Tunnels::new(id(2), Some(sys(2)), None, Some(contact()));
    b.router_programmed(false);
    let out = b.heard(
        t(100),
        page(&[
            (CONTACT, TunnelChange::Added),
            (CONTACT, TunnelChange::Failed),
        ]),
    );
    assert_eq!(lines(&out, "tunnel").len(), 2);
    assert_eq!(b.next_deadline(), Some(t(100 + RETRY_MS)));
    assert!(ops(&b.tick(t(100 + RETRY_MS - 1))).is_empty());
    let again = ops(&b.tick(t(100 + RETRY_MS)));
    assert!(
        matches!(&again[..], [TunnelOp::Remove(n), TunnelOp::Add(s)] if n == CONTACT && s.name == CONTACT)
    );
    assert_eq!(b.next_deadline(), None);
    b.heard(t(6_000), page(&[(CONTACT, TunnelChange::Up(sa(A)))]));
    assert_eq!(b.up(CONTACT), Some(sa(A)));
    b.heard(t(7_000), page(&[(CONTACT, TunnelChange::Down)]));
    assert_eq!(b.up(CONTACT), None);
}

#[test]
fn lost_events_ask_for_the_list_and_the_list_is_taken_as_it_is() {
    let mut a = Tunnels::new(id(1), Some(sys(1)), Some(A.parse().unwrap()), None);
    a.router_programmed(true);
    let out = a.heard(
        t(1),
        TunnelPage {
            events: Vec::new(),
            missed: 3,
        },
    );
    assert!(out.contains(&Request::ListTunnels));
    a.listed(
        t(2),
        vec![TunnelState {
            name: ENTRY.to_owned(),
            phase: TunnelPhase::Up,
            peer: Some(sa(B)),
        }],
    );
    assert_eq!(a.up(ENTRY), Some(sa(B)));
}

#[test]
fn what_a_box_publishes_is_its_given_address_and_what_others_saw() {
    let a = Tunnels::new(id(1), Some(sys(1)), Some(sa(A)), None);
    assert_eq!(a.reach(), given(A));
    let mut b = Tunnels::new(id(2), Some(sys(2)), None, Some(contact()));
    assert_eq!(b.reach(), None, "nothing seen yet");
    b.router_programmed(false);
    b.heard(t(1), page(&[(CONTACT, TunnelChange::Reflexive(sa(B)))]));
    assert_eq!(b.reach(), seen(B));
    // A box on its own LAN only publishes nothing.
    let lan = Tunnels::new(id(3), Some(sys(3)), None, None);
    assert_eq!(lan.reach(), None);
}

/// Box 2, a member that came in through box 1 (reachable), with box 3 at a third place.
fn joined() -> Tunnels {
    let mut b = Tunnels::new(id(2), Some(sys(2)), None, Some(contact()));
    b.router_programmed(false);
    b.heard(
        t(1),
        page(&[
            (CONTACT, TunnelChange::Up(sa(A))),
            (CONTACT, TunnelChange::Reflexive(sa(B))),
        ]),
    );
    b.router_programmed(true);
    b
}

#[test]
fn a_member_keeps_a_tunnel_per_member_at_another_place() {
    let mut b = joined();
    let out = b.members(true, remotes(&[(1, given(A)), (3, seen(C))]));
    let added: Vec<TunnelSpec> = ops(&out)
        .into_iter()
        .filter_map(|o| match o {
            TunnelOp::Add(s) => Some(s),
            _ => None,
        })
        .collect();
    assert_eq!(added.len(), 2, "{out:?}");
    let to1 = &added[0];
    let to3 = &added[1];
    assert_eq!(to1.name, pair_name(&id(1)));
    assert_eq!(to1.name.len(), 32);
    assert_eq!(to1.id, bramble_appnet::pair_tunnel_id(&id(2), &id(1)));
    assert_eq!(to1.peers, vec![sa(A)]);
    assert_eq!(to3.peers, vec![sa(C)]);
    assert_ne!(to1.local, to3.local);
    assert!(to1.routes.is_empty(), "routes come with the router");
    assert_eq!(to1.liveness, Some(PAIR_LIVENESS));
    assert_eq!(
        to1.inbound,
        vec![Allow::TcpTo(
            ("fd62:7261:6d00::".parse().unwrap(), 48),
            7000
        )]
    );
    // Nothing up yet: no path to either, no route.
    assert!(b.routes().is_empty());
    // The same members again: nothing to do.
    let out = b.members(true, remotes(&[(1, given(A)), (3, seen(C))]));
    assert!(ops(&out).is_empty(), "{out:?}");
    // A member behind the same router is at this place: no tunnel; and box 3 left.
    let out = b.members(
        true,
        remotes(&[(1, given(A)), (4, seen("203.0.113.2:1024"))]),
    );
    assert_eq!(
        ops(&out),
        vec![TunnelOp::Remove(pair_name(&id(3)))],
        "only box 3's goes"
    );
}

#[test]
fn the_pair_tunnel_to_the_contact_retires_the_contact_tunnel() {
    let mut b = joined();
    b.members(true, remotes(&[(1, given(A))]));
    let out = b.heard(
        t(10),
        page(&[(&pair_name(&id(1)), TunnelChange::Up(sa(A)))]),
    );
    assert!(
        ops(&out).contains(&TunnelOp::Remove(CONTACT.to_owned())),
        "{out:?}"
    );
    let path = lines(&out, "path");
    assert_eq!(path.len(), 1);
    assert!(path[0].contains("via=direct"), "{path:?}");
    assert_eq!(b.routes(), vec![(*sys(1).ip(), pair_name(&id(1)))]);
    // A failure later does not bring the contact tunnel back.
    b.heard(t(20), page(&[(&pair_name(&id(1)), TunnelChange::Failed)]));
    let out = b.tick(t(20 + RETRY_MS));
    assert!(
        ops(&out)
            .iter()
            .all(|o| !matches!(o, TunnelOp::Add(s) if s.name == CONTACT)),
        "{out:?}"
    );
}

#[test]
fn traffic_goes_direct_or_through_the_relay_and_back() {
    let mut b = joined();
    b.members(true, remotes(&[(1, given(A)), (3, seen(C))]));
    let to1 = pair_name(&id(1));
    let to3 = pair_name(&id(3));
    b.heard(t(10), page(&[(&to1, TunnelChange::Up(sa(A)))]));
    // Box 3's tunnel is not up: through box 1, the relay.
    assert_eq!(
        b.routes(),
        vec![(*sys(1).ip(), to1.clone()), (*sys(3).ip(), to1.clone())]
    );
    // It comes up: direct.
    let out = b.heard(t(20), page(&[(&to3, TunnelChange::Up(sa(C)))]));
    assert!(lines(&out, "path")[0].contains("via=direct"));
    assert_eq!(b.routes()[1], (*sys(3).ip(), to3.clone()));
    // The direct path goes silent: through the relay again, at once.
    let out = b.heard(t(30), page(&[(&to3, TunnelChange::Down)]));
    let path = lines(&out, "path");
    assert!(path[0].contains("via=relay"), "{path:?}");
    assert_eq!(b.routes()[1], (*sys(3).ip(), to1.clone()));
    // It fails, is tried again after RETRY_MS (it was up before), and comes back.
    b.heard(t(2_030), page(&[(&to3, TunnelChange::Failed)]));
    assert_eq!(b.next_deadline(), Some(t(2_030 + RETRY_MS)));
    let again = ops(&b.tick(t(2_030 + RETRY_MS)));
    assert!(
        matches!(&again[..], [TunnelOp::Remove(n), TunnelOp::Add(s)] if *n == to3 && s.name == to3 && s.peers == vec![sa(C)]),
        "{again:?}"
    );
    b.heard(t(7_100), page(&[(&to3, TunnelChange::Up(sa(C)))]));
    assert_eq!(b.routes()[1], (*sys(3).ip(), to3));
    // Without the relay's tunnel either, box 3 has no path at all.
    b.heard(t(8_000), page(&[(&pair_name(&id(3)), TunnelChange::Down)]));
    let out = b.heard(t(8_000), page(&[(&to1, TunnelChange::Down)]));
    assert!(lines(&out, "path").iter().any(|l| l.contains("via=none")));
    assert!(b.routes().is_empty());
}

/// Decision 0026: app traffic takes the members' paths, and is let in by the pair tunnels; a
/// member behind the same router is at this place, one whose place is unknown is not.
#[test]
fn app_traffic_takes_the_paths_and_places_are_told_apart() {
    let mut b = joined();
    let apps: (Ipv6Addr, u8) = ("fd11:2233:4400::".parse().unwrap(), 48);
    b.set_apps(Some(apps));
    let others = remotes(&[
        (1, given(A)),
        (3, seen(C)),
        (4, seen("203.0.113.2:1024")),
        (5, None),
    ]);
    b.know(others.clone());
    assert!(b.same_place(&id(4)), "behind the same router");
    assert!(!b.same_place(&id(1)) && !b.same_place(&id(3)));
    assert!(
        !b.same_place(&id(5)),
        "a place not known yet is not this one"
    );
    let out = b.members(true, others);
    let to1 = ops(&out)
        .into_iter()
        .find_map(|o| match o {
            TunnelOp::Add(s) if s.name == pair_name(&id(1)) => Some(s),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        to1.inbound,
        vec![
            Allow::TcpTo(("fd62:7261:6d00::".parse().unwrap(), 48), 7000),
            Allow::AnyTo(apps)
        ]
    );
    assert!(b.ways().is_empty(), "nothing up yet");
    b.heard(
        t(10),
        page(&[(&pair_name(&id(1)), TunnelChange::Up(sa(A)))]),
    );
    assert_eq!(
        b.ways(),
        vec![(id(1), pair_name(&id(1))), (id(3), pair_name(&id(1)))],
        "box 3 through the relay"
    );
    // A box not between sites has every member at its place.
    let lan = Tunnels::new(id(6), None, None, None);
    assert!(lan.same_place(&id(1)));
}

/// A newcomer whose contact turns out to be behind its own home router (it joined through a
/// hairpin) retires the contact tunnel at once: no pair tunnel to it will ever come up.
#[test]
fn a_contact_at_this_place_retires_the_contact_tunnel() {
    let mut b = joined();
    assert_eq!(b.contact_route(), Some(*sys(1).ip()));
    let out = b.members(true, remotes(&[(1, given("203.0.113.2:7777"))]));
    assert!(
        ops(&out).contains(&TunnelOp::Remove(CONTACT.to_owned())),
        "{out:?}"
    );
    assert!(b.same_place(&id(1)));
    assert_eq!(b.contact_route(), None);
    assert!(b.routes().is_empty() && b.ways().is_empty());
}

#[test]
fn a_pair_that_never_comes_up_is_tried_less_and_less_often() {
    let mut b = joined();
    b.members(true, remotes(&[(1, given(A)), (3, seen(C))]));
    let to3 = pair_name(&id(3));
    let mut at = 0;
    let mut waits = Vec::new();
    for _ in 0..6 {
        b.heard(t(at), page(&[(&to3, TunnelChange::Failed)]));
        let due = b.next_deadline().unwrap().as_millis();
        waits.push(due - at);
        b.tick(t(due));
        at = due + 2_000;
    }
    assert_eq!(waits, vec![5_000, 10_000, 20_000, 40_000, 60_000, 60_000]);
}

#[test]
fn a_reachable_box_waits_for_a_member_that_said_nothing_and_new_places_are_given() {
    let mut a = Tunnels::new(id(1), Some(sys(1)), Some(sa(A)), None);
    a.router_programmed(true);
    let out = a.members(true, remotes(&[(2, None)]));
    let Some(TunnelOp::Add(to2)) = ops(&out).pop() else {
        panic!("{out:?}");
    };
    assert!(to2.peers.is_empty(), "it waits to be checked");
    // Box 2 publishes where it was seen: the tunnel is given that place.
    let out = a.members(true, remotes(&[(2, seen(B))]));
    assert_eq!(ops(&out), vec![TunnelOp::Peer(to2.name.clone(), sa(B))]);
    // A member whose link port is new changes the rules in place, under the same name.
    let mut others = remotes(&[(2, seen(B))]);
    others.insert(
        id(3),
        Remote {
            system: "[fd62:7261:6d00::3]:7100".parse().unwrap(),
            reach: seen(C),
        },
    );
    let out = a.members(true, others);
    let changed: Vec<TunnelSpec> = ops(&out)
        .into_iter()
        .filter_map(|o| match o {
            TunnelOp::Add(s) if s.name == to2.name => Some(s),
            _ => None,
        })
        .collect();
    assert_eq!(changed.len(), 1, "{out:?}");
    assert_eq!(changed[0].inbound.len(), 2);
    assert_eq!(changed[0].peers, to2.peers, "the same tunnel");
    // A box neither reachable nor told anything by a member makes no tunnel to it.
    let mut b = joined();
    let out = b.members(true, remotes(&[(3, None)]));
    assert!(ops(&out).is_empty());
    // Nor does a box that is not between sites at all.
    let mut lan = Tunnels::new(id(4), Some(sys(4)), None, None);
    lan.router_programmed(true);
    assert!(ops(&lan.members(true, remotes(&[(1, given(A))]))).is_empty());
}

#[test]
fn pair_names_are_router_names() {
    for n in 1..=50u8 {
        let name = pair_name(&id(n));
        assert_eq!(name.len(), 32);
        assert!(name.starts_with("p-"));
        assert!(
            name.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        );
    }
}
