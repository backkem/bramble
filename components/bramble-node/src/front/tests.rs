use super::*;
use bramble_appnet::front_ranking;
use bramble_facts::Site;
use bramble_keys::SecretKey;
use bramble_state::Change;

fn id(n: u8) -> NodeId {
    SecretKey::from_bytes(&[n; 32]).node_id()
}

fn mesh() -> MeshId {
    MeshId::from_bytes([7; 32])
}

/// The entry the map holds once `writer` wrote `value` under `key`.
fn entry(key: Vec<u8>, value: Vec<u8>, writer: NodeId) -> Entry {
    let zero = bramble_state::Time::from_millis(0);
    let (mut replica, _) = bramble_state::Replica::boot(
        bramble_state::Config::default(),
        writer,
        Vec::<(Vec<u8>, Vec<u8>)>::new(),
        zero,
    )
    .unwrap();
    replica.handle(zero, bramble_state::Input::Members(vec![writer]));
    replica.handle(
        zero,
        bramble_state::Input::Write {
            changes: vec![Change::put(key.clone(), value)],
            wall: bramble_state::Wall::NONE,
        },
    );
    replica.entries().find(|e| e.key() == key).unwrap().clone()
}

fn facts(n: u8, site: &str, front: bool) -> Entry {
    let mut f = Facts::new().with_site(Site::new(site).unwrap());
    if front {
        f = f.with_front();
    }
    entry(bramble_facts::key(&id(n)), f.encode(), id(n))
}

fn address(site: &str) -> Entry {
    let a = ServiceAddress::new("10.0.0.250".parse().unwrap(), 24).unwrap();
    entry(front_key(site.as_bytes()).unwrap(), a.encode(), id(1))
}

fn deployment(app: &str, lan: Option<&str>) -> Deployment {
    let annotations = lan
        .map(|l| format!(r#""annotations":{{"bramble/lan-name":"{l}"}},"#))
        .unwrap_or_default();
    let text = format!(
        r#"{{"apiVersion":"apps/v1","kind":"Deployment","metadata":{{{annotations}"name":"{app}"}},
        "spec":{{"selector":{{"matchLabels":{{"a":"b"}}}},"template":{{"metadata":{{"labels":{{"a":"b"}}}},
        "spec":{{"containers":[{{"name":"c","image":"i:1","ports":[{{"containerPort":8080}}]}}]}}}}}}}}"#
    );
    Deployment::parse(text.as_bytes()).unwrap()
}

/// Boxes 1, 2 and 3 at `home`, all may hold its front; box 4 at `cabin`.
fn world(me: u8) -> Fronts {
    let mut f = Fronts::new(
        id(me),
        Some("10.0.0.1:80".parse().unwrap()),
        Some(if me == 4 { "cabin" } else { "home" }),
    );
    for e in [
        facts(1, "home", true),
        facts(2, "home", true),
        facts(3, "home", true),
        facts(4, "cabin", true),
        address("home"),
    ] {
        assert!(f.entry(&e));
    }
    f.desired("board", Some(&deployment("board", Some("noticeboard"))));
    f.desired("site", Some(&deployment("site", None)));
    f
}

fn members() -> BTreeSet<NodeId> {
    (1..=4).map(id).collect()
}

fn health(down: &[u8]) -> BTreeMap<NodeId, Health> {
    (1..=4)
        .map(|n| {
            let h = if down.contains(&n) {
                Health::Suspect
            } else {
                Health::Up
            };
            (id(n), h)
        })
        .collect()
}

/// Every box in its first incarnation.
fn incarnations() -> BTreeMap<NodeId, u64> {
    (1..=4).map(|n| (id(n), 1)).collect()
}

/// Decides, and then carries out the claim write it asks for as the app network does, the map
/// taking it at once. The claim write's line is added to what is returned.
fn decide(f: &mut Fronts, ms: u64, h: &BTreeMap<NodeId, Health>) -> Vec<Request> {
    decide_in(f, ms, h, &incarnations())
}

/// [`decide`], with these incarnations.
fn decide_in(
    f: &mut Fronts,
    ms: u64,
    h: &BTreeMap<NodeId, Health>,
    i: &BTreeMap<NodeId, u64>,
) -> Vec<Request> {
    let m = members();
    let view = View {
        now_ms: ms,
        mesh: Some(&mesh()),
        member: true,
        members: &m,
        health: h,
        incarnations: i,
    };
    let mut out = f.decide(&view);
    if let Some((_, value)) = f.claim_write(&view) {
        let word = if value.is_some() { "claim" } else { "unclaim" };
        out.push(Request::Print(format!("test-{word}")));
        f.claim_written(value, true);
    }
    out
}

/// Box `n`'s claim in incarnation 1 as the map holds it, at version counter `counter`.
fn claim(n: u8, counter: u8) -> Entry {
    let zero = bramble_state::Time::from_millis(0);
    let (mut replica, _) = bramble_state::Replica::boot(
        bramble_state::Config::default(),
        id(n),
        Vec::<(Vec<u8>, Vec<u8>)>::new(),
        zero,
    )
    .unwrap();
    replica.handle(zero, bramble_state::Input::Members(vec![id(n)]));
    let key = claim_key(&id(n));
    for _ in 0..counter {
        replica.handle(
            zero,
            bramble_state::Input::Write {
                changes: vec![Change::put(key.clone(), FrontClaim::new(1).encode())],
                wall: bramble_state::Wall::NONE,
            },
        );
    }
    let e = replica.entries().find(|e| e.key() == key).unwrap().clone();
    assert_eq!(e.version().counter(), u64::from(counter));
    e
}

fn printed(out: &[Request], kind: &str) -> bool {
    out.iter()
        .any(|r| matches!(r, Request::Print(l) if l.starts_with(kind)))
}

fn asked(out: &[Request]) -> Option<Option<FrontPlan>> {
    out.iter().find_map(|r| match r {
        Request::Front(p) => Some(p.clone()),
        _ => None,
    })
}

/// Home's ranking, first first.
fn home_ranking() -> Vec<u8> {
    let candidates: Vec<Candidate> = (1..=3)
        .map(|n| Candidate {
            node: id(n),
            reserve: false,
            up: true,
            claim: None,
        })
        .collect();
    front_ranking(mesh().as_bytes(), b"home", &candidates)
        .iter()
        .map(|c| (1..=3).find(|n| id(*n) == c.node).unwrap())
        .collect()
}

#[test]
fn the_first_box_up_holds_the_front_with_every_apps_lan_name() {
    let first = home_ranking()[0];
    let mut f = world(first);
    // The others were heard at 0: no claim of theirs came within CLAIM_WAIT_MS.
    assert_eq!(asked(&decide(&mut f, 0, &health(&[]))), Some(None));
    assert_eq!(f.next_deadline(), Some(CLAIM_WAIT_MS));
    let out = decide(&mut f, CLAIM_WAIT_MS, &health(&[]));
    assert!(printed(&out, "test-claim"), "it claims what it takes");
    let plan = asked(&out)
        .flatten()
        .expect("the first box takes the front");
    assert_eq!(plan.address, "10.0.0.250".parse::<Ipv4Addr>().unwrap());
    assert_eq!(plan.length, 24);
    assert_eq!(plan.mac, front_mac(mesh().as_bytes(), b"home"));
    assert_eq!(plan.names, ["noticeboard", "site"]);
    // Asked once: the same view asks nothing more.
    assert_eq!(asked(&decide(&mut f, 2_100, &health(&[]))), None);
    // The others hold nothing; their first ask removes what an earlier boot left.
    for other in &home_ranking()[1..] {
        let mut g = world(*other);
        assert_eq!(asked(&decide(&mut g, 0, &health(&[]))), Some(None));
    }
}

#[test]
fn the_next_box_takes_it_when_the_holder_is_suspect_and_keeps_it() {
    let r = home_ranking();
    let mut next = world(r[1]);
    assert_eq!(asked(&decide(&mut next, 0, &health(&[]))), Some(None));
    // The holder's claim, as the map holds it.
    assert!(next.entry(&claim(r[0], 1)));
    let out = decide(&mut next, 9_000, &health(&[r[0]]));
    assert!(asked(&out).flatten().is_some(), "the second box takes it");
    assert!(printed(&out, "test-claim"));
    // The first comes back, in a new incarnation (its old claim is dead): the second keeps it.
    let mut again = incarnations();
    again.insert(id(r[0]), 2);
    for ms in [20_000, 20_000 + CLAIM_WAIT_MS, 30_000] {
        let out = decide_in(&mut next, ms, &health(&[]), &again);
        assert_eq!(asked(&out), None, "at {ms} ms");
        assert!(!printed(&out, "front-release"));
    }
    // And the first, back, does not take it: the second's claim is live.
    let mut first = world(r[0]);
    assert!(first.entry(&claim(r[0], 1)));
    assert!(first.entry(&claim(r[1], 4)));
    for ms in [0, CLAIM_WAIT_MS, 10_000] {
        let out = decide_in(&mut first, ms, &health(&[]), &again);
        assert!(asked(&out).is_none_or(|a| a.is_none()), "at {ms} ms");
    }
}

#[test]
fn a_box_back_before_the_holders_claim_reached_it_waits_for_the_claim() {
    let r = home_ranking();
    let mut first = world(r[0]);
    // Heard everyone at 1 s; the holder's claim comes by repair at 2.5 s.
    decide(&mut first, 1_000, &health(&[]));
    let out = decide(&mut first, 2_000, &health(&[]));
    assert!(asked(&out).is_none_or(|a| a.is_none()));
    assert_eq!(first.next_deadline(), Some(1_000 + CLAIM_WAIT_MS));
    assert!(first.entry(&claim(r[1], 2)));
    let out = decide(&mut first, 3_000, &health(&[]));
    assert!(asked(&out).is_none_or(|a| a.is_none()));
    assert!(printed(&out, "front-holder"), "{out:?}");
}

#[test]
fn two_holders_settle_on_the_older_claim() {
    let r = home_ranking();
    // The second box took the front while it could not hear the first (a cable out).
    let mut second = world(r[1]);
    assert!(second.entry(&claim(r[0], 2)));
    decide(&mut second, 0, &health(&[]));
    let alone = health(&[r[0], r[2]]);
    let out = decide(&mut second, 9_000, &alone);
    assert!(asked(&out).flatten().is_some());
    assert!(second.entry(&claim(r[1], 7)));
    // The cable back: it hears the first, whose claim is older, and lets go at once.
    let out = decide(&mut second, 20_000, &health(&[]));
    assert_eq!(asked(&out), Some(None));
    assert!(printed(&out, "front-release"));
    assert!(printed(&out, "test-unclaim"));
    // The first, which kept the front all along, keeps it.
    let mut first = world(r[0]);
    assert!(first.entry(&claim(r[0], 2)));
    decide(&mut first, 0, &health(&[]));
    assert!(
        asked(&decide(&mut first, CLAIM_WAIT_MS, &health(&[])))
            .flatten()
            .is_some()
    );
    assert!(first.entry(&claim(r[1], 7)));
    assert_eq!(asked(&decide(&mut first, 20_000, &health(&[]))), None);
}

#[test]
fn a_box_in_reserve_hands_the_front_back() {
    let r = home_ranking();
    // The last of home's boxes states the low power label.
    let phone = r[2];
    let low = Facts::new()
        .with_site(Site::new("home").unwrap())
        .with_front()
        .with_low_power();
    let low = entry(bramble_facts::key(&id(phone)), low.encode(), id(phone));
    let mut p = world(phone);
    assert!(p.entry(&low));
    // The two other home boxes off: the phone takes the front and claims it.
    let off = health(&[r[0], r[1]]);
    decide(&mut p, 0, &off);
    let out = decide(&mut p, SETTLE_MS, &off);
    assert!(asked(&out).flatten().is_some());
    assert!(p.entry(&claim(phone, 1)));
    // A box that is not in reserve is up again: the phone lets go at once, claim and all.
    let back = health(&[r[1]]);
    let out = decide(&mut p, 30_000, &back);
    assert_eq!(asked(&out), Some(None));
    assert!(printed(&out, "test-unclaim"));
    // And that box, just back, takes it without waiting for the phone's claim (once settled:
    // it has not heard the third box, which is off).
    let mut b = world(r[0]);
    assert!(b.entry(&low));
    assert!(b.entry(&claim(phone, 1)));
    assert_eq!(asked(&decide(&mut b, 30_000, &back)), Some(None));
    assert_eq!(b.next_deadline(), Some(30_000 + SETTLE_MS));
    let out = decide(&mut b, 30_000 + SETTLE_MS, &back);
    assert!(asked(&out).flatten().is_some(), "{out:?}");
}

#[test]
fn a_box_that_just_joined_waits_to_hear_the_others_before_it_takes_the_front() {
    let first = home_ranking()[0];
    let mut f = world(first);
    // Just booted: every other member is `down` until heard.
    let unheard: BTreeMap<NodeId, Health> = (1..=4)
        .filter(|n| *n != first)
        .map(|n| (id(n), Health::Down))
        .collect();
    assert_eq!(asked(&decide(&mut f, 1_000, &unheard)), Some(None));
    assert_eq!(f.next_deadline(), Some(1_000 + SETTLE_MS));
    // Hearing every other box of its site ends the settle time; it then waits CLAIM_WAIT_MS for
    // their claims.
    assert_eq!(asked(&decide(&mut f, 2_000, &health(&[]))), None);
    let out = decide(&mut f, 2_000 + CLAIM_WAIT_MS, &health(&[]));
    assert!(asked(&out).flatten().is_some());
    // Without hearing them, the settle time ends it.
    let mut g = world(first);
    decide(&mut g, 1_000, &unheard);
    assert_eq!(asked(&decide(&mut g, 5_999, &unheard)), None);
    assert!(asked(&decide(&mut g, 6_000, &unheard)).flatten().is_some());
    assert_eq!(g.next_deadline(), None);
}

#[test]
fn a_site_without_an_address_or_a_box_that_may_not_has_no_front() {
    // The cabin has no service address.
    let mut cabin = world(4);
    assert_eq!(asked(&decide(&mut cabin, 9_000, &health(&[]))), Some(None));
    // A box whose config does not let it hold a front never asks for one.
    let mut plain = Fronts::new(id(1), None, Some("home"));
    for e in [
        facts(1, "home", false),
        facts(2, "home", true),
        address("home"),
    ] {
        plain.entry(&e);
    }
    let out = decide(&mut plain, 9_000, &health(&[]));
    assert_eq!(asked(&out), None);
    assert!(
        out.iter()
            .any(|r| matches!(r, Request::Print(l) if l.contains(&id(2).to_string())))
    );
}

#[test]
fn a_renamed_name_still_reaches_its_app() {
    let first = home_ranking()[0];
    let mut f = world(first);
    decide(&mut f, 0, &health(&[]));
    decide(&mut f, CLAIM_WAIT_MS, &health(&[]));
    assert_eq!(f.app_of_lan_name("noticeboard").as_deref(), Some("board"));
    assert_eq!(f.app_of_lan_name("site").as_deref(), Some("site"));
    assert_eq!(
        f.app_of_lan_name("board"),
        None,
        "the app's name is not its LAN name"
    );
    let out = f.named("noticeboard".into(), "noticeboard-2.local".into());
    assert_eq!(out.len(), 1);
    assert_eq!(f.app_of_lan_name("noticeboard-2").as_deref(), Some("board"));
    assert_eq!(
        f.held_by_app().get("board").map(String::as_str),
        Some("noticeboard-2.local")
    );
    assert!(
        f.status()
            .iter()
            .any(|(k, v)| *k == "names" && v.contains("board:noticeboard-2.local"))
    );
}

#[test]
fn the_owners_command_writes_a_service_address() {
    let (key, value) = Fronts::set_command(&["front-set", "home", "10.0.0.250/24"]).unwrap();
    assert_eq!(key, b"front/home");
    assert_eq!(value, Some(vec![1, 10, 0, 0, 250, 24]));
    let (key, value) = Fronts::set_command(&["front-delete", "-"]).unwrap();
    assert_eq!((key.as_slice(), value), (&b"front/"[..], None));
    for bad in [
        &["front-set", "home"][..],
        &["front-set", "Home", "10.0.0.250/24"],
        &["front-set", "home", "10.0.0.255/24"],
        &["front-set", "home", "10.0.0.250"],
        &["front-delete", "home", "x"],
    ] {
        assert!(Fronts::set_command(bad).is_err(), "{bad:?}");
    }
}
