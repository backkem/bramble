//! The laws of a box's wiring: two boxes that may share a LAN never share a name, a MAC or an
//! address; every key belongs to the netstack, the node or its fabric; and a part a box lacks
//! leaves no key behind.

use std::collections::BTreeSet;

use bramble_box::{Apps, Ground, Parts, Place, Reach, Wiring, component_file, images, wiring};
use proptest::prelude::*;

fn place(index: u8, host: u8) -> Place {
    Place {
        index,
        host,
        lan: "lan0".into(),
        node_port: 0,
        router_port: None,
        home_port: None,
        latency: 500_000,
        drawn: None,
        inner: bramble_box::Inner::SHARED,
    }
}

fn parts(apps: bool, home_router: bool, front: bool, discovery: bool) -> Parts {
    Parts {
        store: false,
        apps: apps.then(|| Apps {
            images: images(),
            replica_fuel: Some(4_000_000_000),
            grant: None,
        }),
        home_router,
        front: (apps && front).then(|| "lan0".to_owned()),
        site: Some("home".to_owned()),
        low_power: true,
        name: Some("shed".to_owned()),
        reach: Reach::Lan,
        discovery,
        peers: vec!["10.0.0.9:7000".to_owned()],
        out: None,
        uplink: None,
        meet: None,
    }
}

/// What a box holds on a shared LAN or network: its device names, its MACs (the router's base),
/// and its addresses.
fn held(w: &Wiring) -> BTreeSet<String> {
    let mut held: BTreeSet<String> = [&w.node, &w.segment, &w.system, &w.router]
        .into_iter()
        .chain(&w.front)
        .cloned()
        .collect();
    for key in [
        "mac",
        "ipv4",
        "ipv6",
        "port1.mac",
        "port1.ipv6",
        "app.bramble-fabric.mac",
        "app.bramble-fabric.ipv4",
        "app.bramble-node.net-transit",
    ] {
        if let Some(v) = w.config.get(key) {
            held.insert(v.split('/').next().unwrap_or(v).to_owned());
        }
    }
    held
}

/// The keys a box's config may hold beyond images.
const KEYS: [&str; 33] = [
    "mac",
    "ipv4",
    "ipv6",
    "ipv6-gateway",
    "port1.mac",
    "port1.ipv6",
    "routes",
    "app.bramble-node.listen",
    "app.bramble-node.net-transit",
    "app.bramble-node.system",
    "app.bramble-node.peers",
    "app.bramble-node.discovery",
    "app.bramble-node.http",
    "app.bramble-node.apps-store",
    "app.bramble-node.ingress",
    "app.bramble-node.name",
    "app.bramble-node.site",
    "app.bramble-node.low-power",
    "app.bramble-node.outer",
    "app.bramble-node.contact",
    "app.bramble-node.front",
    "app.bramble-fabric.router",
    "app.bramble-fabric.uplink",
    "app.bramble-fabric.segment",
    "app.bramble-fabric.system",
    "app.bramble-fabric.mac",
    "app.bramble-fabric.latency",
    "app.bramble-fabric.ipv4",
    "app.bramble-fabric.ipv4-gateway",
    "app.bramble-fabric.replica-fuel",
    "app.bramble-fabric.front",
    "app.bramble-fabric.front-uplink",
    "app.bramble-fabric.image.",
];

proptest! {
    /// Two boxes of different indexes and host numbers hold nothing in common.
    #[test]
    fn two_boxes_share_nothing(
        a in (0u8..=253, 1u8..=54),
        b in (0u8..=253, 1u8..=54),
        apps in any::<bool>(),
        home in any::<bool>(),
        front in any::<bool>(),
    ) {
        prop_assume!(a.0 != b.0 && a.1 != b.1);
        let p = parts(apps, home, front, false);
        let one = wiring(&place(a.0, a.1), &p).unwrap();
        let two = wiring(&place(b.0, b.1), &p).unwrap();
        let shared: Vec<String> = held(&one).intersection(&held(&two)).cloned().collect();
        prop_assert!(shared.is_empty(), "{:?}", shared);
    }

    /// Every key is one the netstack, the node or its fabric reads, and a part the box lacks
    /// leaves no key of it.
    #[test]
    fn keys_belong_to_their_parts(
        index in 0u8..=253,
        host in 1u8..=54,
        apps in any::<bool>(),
        home in any::<bool>(),
        front in any::<bool>(),
        discovery in any::<bool>(),
    ) {
        let w = wiring(&place(index, host), &parts(apps, home, front, discovery)).unwrap();
        for key in w.config.keys() {
            prop_assert!(
                KEYS.iter().any(|k| key == k || (k.ends_with('.') && key.starts_with(k))),
                "{}", key
            );
        }
        let has = |k: &str| w.config.contains_key(k);
        prop_assert_eq!(has("app.bramble-node.ingress"), apps);
        prop_assert_eq!(has("app.bramble-fabric.ipv4"), home);
        prop_assert_eq!(has("app.bramble-node.front"), apps && front);
        prop_assert_eq!(has("app.bramble-node.discovery"), discovery);
        prop_assert_eq!(w.front.is_some(), apps && front);
    }

    /// A component's file is in the directory it is looked up in: one plain file name.
    #[test]
    fn a_component_file_never_leaves_its_directory(name in "\\PC{0,70}") {
        if let Some(file) = component_file(&name) {
            prop_assert!(!file.contains(['/', '\\', ':']) && !file.starts_with('.'), "{}", file);
            prop_assert!(file.ends_with(".wasm"));
        }
    }
}

proptest! {
    /// A ground drawn from any bytes is one a ground may hold, its outer address in the key's
    /// shared Internet, and its text reads back as it.
    #[test]
    fn a_ground_reads_back_from_its_text(random in any::<[u8; 8]>()) {
        let g = Ground::draw(random);
        let o = g.outer.octets();
        prop_assert!(o[0] == 198 && (o[1] == 18 || o[1] == 19), "{}", g.outer);
        prop_assert_eq!(Ground::from_text(&g.text()), Ok(g));
    }

    /// Any text that is not a ground's own is refused, and one that is reads back to itself.
    #[test]
    fn a_ground_has_one_text(text in "\\PC{0,80}") {
        if let Ok(g) = Ground::from_text(&text) {
            prop_assert_eq!(g.text(), text);
        }
    }

    /// With an uplink, beside a home router or not, the router's default route is the uplink's:
    /// a home router is given only the key's shared Internet.
    #[test]
    fn with_an_uplink_the_home_router_carries_only_the_shared_internet(
        index in 0u8..=253,
        host in 1u8..=54,
        home in any::<bool>(),
        uplink in any::<bool>(),
    ) {
        let mut p = parts(false, home, false, false);
        p.uplink = uplink.then(bramble_box::Uplink::default);
        let w = wiring(&place(index, host), &p).unwrap();
        let get = |k: &str| w.config.get(k).map(String::as_str);
        prop_assert_eq!(get("app.bramble-fabric.ipv4-gateway").is_some(), home);
        prop_assert_eq!(
            get("app.bramble-fabric.ipv4-gateway-to"),
            (home && uplink).then_some(bramble_box::SHARED_INTERNET)
        );
        prop_assert_eq!(get("app.bramble-fabric.way-out.address").is_some(), uplink);
    }
}

proptest! {
    /// A STUN server (decision 0067, section 11.10) is read from any text without a panic; what
    /// is read says itself as text that reads back to it, and never holds a space, a comma or an
    /// `=`, which would reach past its setting.
    #[test]
    fn a_stun_server_reads_back_from_what_it_says(text in "(stun:)?[a-z0-9.:=, -]{0,40}") {
        if let Some(s) = bramble_box::Stun::parse(&text) {
            let said = s.to_string();
            prop_assert!(!said.contains([' ', ',', '=']), "{}", said);
            prop_assert_eq!(bramble_box::Stun::parse(&said), Some(s));
        }
    }
}

proptest! {
    /// A drawn system address (decision 0089): every group four hex digits, read back from its one
    /// text, and the box's address the prefix, the drawn groups, `1` and its index plus one.
    #[test]
    fn a_drawn_system_address_reads_back_and_is_the_boxs(random in any::<[u8; 6]>(), index in 0u8..=9) {
        let drawn = bramble_box::draw_system(random);
        prop_assert!(drawn.iter().all(|&g| g >= 0x1000));
        let text = bramble_box::system_text(drawn);
        prop_assert_eq!(bramble_box::system_from_text(&text), Some(drawn));
        let mut p = place(index, index + 1);
        p.drawn = Some(drawn);
        let w = wiring(&p, &parts(false, false, false, false)).unwrap();
        let [a, b, c] = drawn;
        let want = format!("fd62:7261:6d00:{a:x}:{b:x}:{c:x}:1:{:x}/128", u16::from(index) + 1);
        prop_assert_eq!(w.config.get("port1.ipv6"), Some(&want));
        // Read back by the standard parser as the same address: no group of it is 0.
        let parsed: std::net::Ipv6Addr = want.trim_end_matches("/128").parse().unwrap();
        prop_assert_eq!(parsed.to_string(), want.trim_end_matches("/128"));
    }

    /// Only the one text is read: anything else is none.
    #[test]
    fn a_drawn_system_address_has_one_text(text in "\\PC{0,60}") {
        if let Some(d) = bramble_box::system_from_text(&text) {
            prop_assert_eq!(bramble_box::system_text(d), text);
        }
    }
}

/// A drawn group below `1000` is refused (decision 0058: no group 0, four hex digits), and texts
/// a step from the one form are none.
#[test]
fn a_drawn_group_below_1000_is_refused_and_near_texts_are_none() {
    let mut p = place(0, 1);
    p.drawn = Some([0x1234, 0x0fff, 0xabcd]);
    assert_eq!(
        wiring(&p, &parts(false, false, false, false)).err(),
        Some(bramble_box::Refused::System(0x0fff))
    );
    for text in [
        "bramble-system 1\ndrawn=1234:abcd:ef01",
        "bramble-system 1\ndrawn=1234:abcd:ef01\n\n",
        "bramble-system 2\ndrawn=1234:abcd:ef01\n",
        "bramble-system 1\ndrawn=1234:ABCD:ef01\n",
        "bramble-system 1\ndrawn=1234:0bcd:ef01\n",
        "bramble-system 1\ndrawn=1234:abcd\n",
        "bramble-system 1\ndrawn=1234:abcd:ef01:2345\n",
        "bramble-system 1\ndrawn=123:abcd:ef01\n",
    ] {
        assert_eq!(bramble_box::system_from_text(text), None, "{text:?}");
    }
    assert_eq!(
        bramble_box::system_from_text("bramble-system 1\ndrawn=1234:abcd:ef01\n"),
        Some([0x1234, 0xabcd, 0xef01])
    );
}

/// Every IPv4 address in a wiring's config, in any value (a device's declaration unescaped).
fn ipv4s(w: &Wiring) -> Vec<std::net::Ipv4Addr> {
    w.config
        .values()
        .flat_map(|v| {
            let v = v.replace("%20", " ");
            v.split(|c: char| !(c.is_ascii_digit() || c == '.'))
                .filter_map(|t| t.parse::<std::net::Ipv4Addr>().ok())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// A home's private IPv4 ranges (RFC 1918).
fn a_homes(a: std::net::Ipv4Addr) -> bool {
    a.is_private()
}

/// A native box, every part it may have: its node, its router's LAN and gateway, its home router's
/// LAN and the box router it forwards to, its uplink, its front and its peers.
fn native(index: u8, host: u8, apps: bool, front: bool, meet: bool) -> Wiring {
    let mut p = place(index, host);
    p.inner = bramble_box::Inner::NATIVE;
    let mut parts = parts(apps, meet, front, true);
    parts.peers = vec![format!("{}:7000", p.inner.host(9))];
    parts.out = Some(bramble_box::WayOut {
        edge: Some(("bramble-http-edge-client".into(), Vec::new())),
        relay: Some("https://relay.example".into()),
        rules: Vec::new(),
        keeps_secrets: true,
        sign_in: None,
        workbench: None,
    });
    parts.uplink = Some(bramble_box::Uplink::default());
    if meet {
        parts.meet = Some(Ground::draw([index, host, 3, 4, 5, 6, 7, 8]).meet(Vec::new()));
    }
    wiring(&p, &parts).unwrap()
}

proptest! {
    /// Decision 0089: with a native place, nothing the box routes as its own inside, connected or
    /// static (its LAN, its router's and home router's addresses there, its uplink's transit, a
    /// front, a peer it dials, a gateway), is an address a home's network may hold, so a peer at
    /// one is reached through the uplink as the owner's grant says, never taken for a box inside.
    #[test]
    fn a_native_box_routes_no_address_of_a_home(
        index in 0u8..=9, host in 1u8..=54, apps: bool, front: bool, meet: bool,
    ) {
        let w = native(index, host, apps, front, meet);
        let found: Vec<_> = ipv4s(&w).into_iter().filter(|&a| a_homes(a)).collect();
        prop_assert!(found.is_empty(), "{found:?}");
    }
}

/// The law's own check: the shared ranges, which the scenarios and the page keep, are found.
#[test]
fn the_shared_ranges_are_a_homes_and_the_law_sees_them() {
    let mut p = place(0, 1);
    p.inner = bramble_box::Inner::SHARED;
    let mut parts = parts(false, true, false, false);
    parts.out = Some(bramble_box::WayOut {
        edge: Some(("bramble-http-edge-client".into(), Vec::new())),
        relay: Some("https://relay.example".into()),
        rules: Vec::new(),
        keeps_secrets: true,
        sign_in: None,
        workbench: None,
    });
    parts.uplink = Some(bramble_box::Uplink::default());
    parts.meet = Some(Ground::draw([1; 8]).meet(Vec::new()));
    let w = wiring(&p, &parts).unwrap();
    let found: Vec<_> = ipv4s(&w).into_iter().filter(|&a| a_homes(a)).collect();
    assert!(found.contains(&"10.0.0.1".parse().unwrap()), "{found:?}");
    assert!(
        found.contains(&"10.255.255.2".parse().unwrap()),
        "{found:?}"
    );
    // An inner transit that is not the first host of a /30 is refused.
    let mut bad = place(0, 1);
    bad.inner.transit = [192, 0, 2, 254];
    assert_eq!(
        wiring(&bad, &parts).err(),
        Some(bramble_box::Refused::Transit([192, 0, 2, 254]))
    );
}
