//! The laws of a box's wiring: two boxes that may share a LAN never share a name, a MAC or an
//! address; every key belongs to the netstack, the node or its fabric; and a part a box lacks
//! leaves no key behind.

use std::collections::BTreeSet;

use bramble_box::{Apps, Parts, Place, Reach, Wiring, component_file, images, wiring};
use proptest::prelude::*;

fn place(index: u8, host: u8) -> Place {
    Place {
        index,
        host,
        lan: "lan0".into(),
        node_port: 0,
        router_port: None,
        latency: 500_000,
    }
}

fn parts(apps: bool, home_router: bool, front: bool, discovery: bool) -> Parts {
    Parts {
        store: false,
        apps: apps.then(|| Apps {
            images: images(),
            replica_fuel: Some(4_000_000_000),
        }),
        home_router,
        front: (apps && front).then(|| "lan0".to_owned()),
        site: Some("home".to_owned()),
        reach: Reach::Lan,
        discovery,
        peers: vec!["10.0.0.9:7000".to_owned()],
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
const KEYS: [&str; 31] = [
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
    "app.bramble-node.site",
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
