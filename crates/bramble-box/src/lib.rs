//! What a Bramble box is made of on every host: its devices, their names and cables, and the
//! config each part gets from the box's number and its place on its LAN (decision 0057).
//!
//! ```text
//!            the box's LAN (a site's switch; on `brambled`, the box's own switch)
//!   ───────────┬──────────────────────────────┬──────────────────────────── ...
//!              │ port 0                       │ port 0 (made by the node, through bramble-fabric)
//!   node n<i> ─┤ 10.0.0.<h>, fd00:1a::<h>      router r<i>  fd00:1a::1:<h> (transit)
//!              │ port 1: fd62:7261:6d00::<i+1>  │ port 1            │ port 2: fe80::1
//!              └──────── system segment s<i> ───┼───────────────────┘
//!                                               │
//!                            app segment a<i> ──┴── replicas a<i>-<name>, made by the node
//! ```
//!
//! A host makes four things: the node device (the composed node, one config for its netstack,
//! the node and its fabric adapter, [`Wiring::config`]), its two segments (switches of
//! [`SEGMENT_PORTS`] and [`SYSTEM_PORTS`] ports) and the node's two cables ([`Wiring::cables`]).
//! The node makes the rest through `bramble-fabric` and the fabric's catalog: its router once it
//! knows its app subnet, its replicas as its app host starts them, and its front while it holds
//! its site's (decision 0030). Every name and address here is the one the scenarios, the page
//! and `brambled` give a box, so that a box is one thing whoever runs it.
//!
//! The crate does no I/O and holds no state: [`wiring`] is a function of a [`Place`] and the
//! [`Parts`] a box has. A box's addresses come from two numbers its host gives it:
//!
//! - its **index** `i` (from 0): its devices' names (`n<i>`, `a<i>`, `s<i>`, `r<i>`, `f<i>`)
//!   and the low byte `i + 1` of its MACs and its system address, unique among every box that
//!   can share a LAN or the system network;
//! - its **host number** `h` (from 1) on its LAN: its node at `10.0.0.<h>` and `fd00:1a::<h>`,
//!   its router's transit address `fd00:1a::1:<h>`. Two sites' LANs use the same ranges.
//!
//! On `brambled` both come from `--box N`: index `N - 1`, host `N`, every box on one LAN.

#![no_std]
#![deny(unsafe_code)]

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::fmt;

/// The ports of a box's app segment: its router's and its replicas'.
pub const SEGMENT_PORTS: u32 = 16;

/// The ports of a box's system segment: the node's system interface and its router's system
/// port.
pub const SYSTEM_PORTS: u32 = 2;

/// The port the node takes links on, on every address it holds.
pub const LINK_PORT: u16 = 7000;

/// The port of the node's store interface (HTTP in the shape of S3).
pub const HTTP_PORT: u16 = 8080;

/// The port of the node's layer 7 router.
pub const INGRESS_PORT: u16 = 80;

/// The prefix of the system network (`bramble_appnet::system_prefix`), in which the host gives
/// each box one address.
pub const SYSTEM_PREFIX: &str = "fd62:7261:6d00::/48";

/// The link-local address of the router's system port (`bramble_fabric::SYSTEM_LINK_LOCAL`): the
/// node's next hop to the system network.
pub const SYSTEM_LINK_LOCAL: &str = "fe80::1";

/// The highest index a box may have: `index + 1` is a MAC's last byte and a system address's
/// last group, 1 to 254.
pub const MAX_INDEX: u8 = 253;

/// The highest host number on a LAN: `10.0.0.1` to `10.0.0.99` are the boxes' (clients, a front's
/// service address and the home router take addresses above).
pub const MAX_HOST: u8 = 99;

/// The highest host number of a box whose router takes an IPv4 address on a LAN with a home
/// router (`10.0.0.<200 + h>`).
pub const MAX_HOST_ROUTED: u8 = 54;

/// The home router's address on a site's LAN: the box router's IPv4 gateway.
const HOME_ROUTER: &str = "10.0.0.254";

/// Where a box is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The box's index, from 0 to [`MAX_INDEX`]: its devices' names and the low byte of its
    /// MACs and its system address.
    pub index: u8,
    /// Its host number on its LAN, from 1 to [`MAX_HOST`].
    pub host: u8,
    /// The LAN device its node's port 0 is cabled to: a switch.
    pub lan: String,
    /// The port of `lan` its node takes.
    pub node_port: u32,
    /// The port of `lan` its router takes; `None`: the first one free when the router is made.
    pub router_port: Option<u32>,
    /// The one-way latency of every cable the box's fabric makes, in ns.
    pub latency: u64,
}

/// What a box has beyond its node, its segments and its router.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    /// Its store interface, on every address of the node at [`HTTP_PORT`]: **without
    /// authentication** (decision 0013).
    pub store: bool,
    /// Its app space: a layer 7 router, its replicas told where its store interface is, and the
    /// images it may run. Implies `store`.
    pub apps: Option<Apps>,
    /// Its LAN has a home router at `10.0.0.254`: the box's router takes `10.0.0.<200 + h>` on
    /// the LAN and that router as its IPv4 gateway, for its tunnels to other sites (decision
    /// 0019). Needs a host number of at most [`MAX_HOST_ROUTED`].
    pub home_router: bool,
    /// The box may hold its site's front (decision 0030): the device its front is cabled to
    /// (`device` or `device:port`), its site's LAN. Needs `apps`.
    pub front: Option<String>,
    /// The site label it states in its facts (decision 0026).
    pub site: Option<String>,
    /// How it is reached from other sites (decision 0019).
    pub reach: Reach,
    /// It says itself on its LAN by mDNS and hears the other boxes (decision 0054).
    pub discovery: bool,
    /// Addresses its node dials (`10.0.0.<m>:7000`), in order.
    pub peers: Vec<String>,
}

/// A box's app space: what lets it run app replicas and route visitors to them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Apps {
    /// The images it may run, `(image, value)` as `app.bramble-fabric.image.<image>` takes them:
    /// a component of the fabric's catalog and its settings. A later image of one name wins.
    pub images: Vec<(String, String)>,
    /// The fuel each replica may spend in one virtual instant; `None`: wasmnet's default.
    pub replica_fuel: Option<u64>,
}

/// How a box is reached from other sites.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reach {
    /// Not from other sites: only on its LAN.
    #[default]
    Lan,
    /// At its outer address (`203.0.113.1:6081`): it keeps an entry tunnel for newcomers.
    Outer(String),
    /// Through a reachable box of the mesh, its contact (config `contact`'s text): a newcomer at
    /// another site.
    Contact(String),
    /// Both: reachable at its outer address, as [`Reach::Outer`], and joining through a contact,
    /// as [`Reach::Contact`]: the reachable box of a place that joins a mesh founded elsewhere (decision
    /// 0062).
    Both {
        /// Its outer address.
        outer: String,
        /// Its contact's text.
        contact: String,
    },
}

/// A cable a host makes: `(device, port)` to `(device, port)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cable {
    /// The box's end.
    pub from: (String, u32),
    /// The other end.
    pub to: (String, u32),
}

/// A box, as its host makes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wiring {
    /// The node device's name, `n<i>`.
    pub node: String,
    /// The node device's config: its netstack's keys, `app.bramble-node.*` and
    /// `app.bramble-fabric.*`. A host may add keys of the node's own after it (a label).
    pub config: BTreeMap<String, String>,
    /// Its app segment, `a<i>`: a switch of [`SEGMENT_PORTS`] ports the host makes.
    pub segment: String,
    /// Its system segment, `s<i>`: a switch of [`SYSTEM_PORTS`] ports the host makes.
    pub system: String,
    /// Its router, `r<i>`: made by the node, not by the host.
    pub router: String,
    /// Its front, `f<i>`, if it may hold one: made by the node while it does.
    pub front: Option<String>,
    /// The node's two cables: port 0 to its LAN, port 1 to its system segment.
    pub cables: [Cable; 2],
}

/// Why a box cannot be wired.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refused {
    /// The index is above [`MAX_INDEX`].
    Index(u8),
    /// The host number is 0 or above [`MAX_HOST`], or above [`MAX_HOST_ROUTED`] with a home
    /// router.
    Host(u8),
    /// A front needs the app space: it relays to the layer 7 router.
    FrontWithoutApps,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::Index(i) => write!(f, "box index {i}: 0 to {MAX_INDEX}"),
            Refused::Host(h) => write!(
                f,
                "host number {h}: 1 to {MAX_HOST}, and at most {MAX_HOST_ROUTED} with a home router"
            ),
            Refused::FrontWithoutApps => f.write_str("a front needs the app space"),
        }
    }
}

impl core::error::Error for Refused {}

/// The system address the host gives the box of index `index`: the system prefix and
/// `index + 1`.
pub fn system_address(index: u8) -> String {
    format!("fd62:7261:6d00::{:x}", u16::from(index) + 1)
}

/// Box `place`, with `parts`.
pub fn wiring(place: &Place, parts: &Parts) -> Result<Wiring, Refused> {
    let i = place.index;
    let h = place.host;
    if i > MAX_INDEX {
        return Err(Refused::Index(i));
    }
    let max_host = if parts.home_router {
        MAX_HOST_ROUTED
    } else {
        MAX_HOST
    };
    if h == 0 || h > max_host {
        return Err(Refused::Host(h));
    }
    if parts.front.is_some() && parts.apps.is_none() {
        return Err(Refused::FrontWithoutApps);
    }
    let low = u16::from(i) + 1;
    let system = system_address(i);
    let transit = format!("fd00:1a::1:{h:x}");
    let (node, segment, system_segment, router) = (
        format!("n{i}"),
        format!("a{i}"),
        format!("s{i}"),
        format!("r{i}"),
    );
    let node_key = |k: &str| format!("app.bramble-node.{k}");
    let fabric_key = |k: &str| format!("app.bramble-fabric.{k}");

    let mut config = BTreeMap::new();
    let mut set = |k: String, v: String| {
        config.insert(k, v);
    };
    // The netstack: port 0 on the LAN, port 1 the system interface (decision 0019).
    set("mac".into(), format!("02:00:00:00:00:{low:02x}"));
    set("ipv4".into(), format!("10.0.0.{h}/24"));
    set("ipv6".into(), format!("fd00:1a::{h:x}/64"));
    set("ipv6-gateway".into(), transit.clone());
    set("port1.mac".into(), format!("02:00:00:00:01:{low:02x}"));
    set("port1.ipv6".into(), format!("{system}/128"));
    // The system network, and with an app space every app network too (the unique local range):
    // through the router's system port, so that the layer 7 router reaches a replica on any box
    // from the system address (decision 0026).
    let routed = if parts.apps.is_some() {
        "fd00::/8"
    } else {
        SYSTEM_PREFIX
    };
    set(
        "routes".into(),
        format!("{routed} via {SYSTEM_LINK_LOCAL} port 1"),
    );

    // The node.
    set(node_key("listen"), format!("0.0.0.0:{LINK_PORT}"));
    set(node_key("net-transit"), format!("{transit}/64"));
    set(node_key("system"), format!("[{system}]:{LINK_PORT}"));
    if !parts.peers.is_empty() {
        set(node_key("peers"), parts.peers.join(","));
    }
    if parts.discovery {
        set(node_key("discovery"), "mdns".into());
    }
    if parts.store || parts.apps.is_some() {
        set(node_key("http"), format!("[::]:{HTTP_PORT}"));
    }
    if parts.apps.is_some() {
        set(
            node_key("apps-store"),
            format!("[fd00:1a::{h:x}]:{HTTP_PORT}"),
        );
        set(node_key("ingress"), format!("0.0.0.0:{INGRESS_PORT}"));
    }
    if let Some(site) = &parts.site {
        set(node_key("site"), site.clone());
    }
    match &parts.reach {
        Reach::Lan => {}
        Reach::Outer(outer) => set(node_key("outer"), outer.clone()),
        Reach::Contact(contact) => set(node_key("contact"), contact.clone()),
        Reach::Both { outer, contact } => {
            set(node_key("outer"), outer.clone());
            set(node_key("contact"), contact.clone());
        }
    }

    // Its fabric: the router the node makes, its segments, and its replicas' images.
    set(fabric_key("router"), router.clone());
    set(
        fabric_key("uplink"),
        match place.router_port {
            Some(port) => format!("{}:{port}", place.lan),
            None => place.lan.clone(),
        },
    );
    set(fabric_key("segment"), segment.clone());
    set(fabric_key("system"), system_segment.clone());
    set(fabric_key("mac"), format!("02:00:00:02:{low:02x}:00"));
    set(fabric_key("latency"), place.latency.to_string());
    if parts.home_router {
        set(
            fabric_key("ipv4"),
            format!("10.0.0.{}/24", 200 + u16::from(h)),
        );
        set(fabric_key("ipv4-gateway"), HOME_ROUTER.into());
    }
    let mut front = None;
    if let Some(apps) = &parts.apps {
        if let Some(fuel) = apps.replica_fuel {
            set(fabric_key("replica-fuel"), fuel.to_string());
        }
        for (image, value) in &apps.images {
            set(fabric_key(&format!("image.{image}")), value.clone());
        }
        if let Some(uplink) = &parts.front {
            let name = format!("f{i}");
            set(node_key("front"), format!("10.0.0.{h}:{INGRESS_PORT}"));
            set(fabric_key("front"), name.clone());
            set(fabric_key("front-uplink"), uplink.clone());
            front = Some(name);
        }
    }

    let cables = [
        Cable {
            from: (node.clone(), 0),
            to: (place.lan.clone(), place.node_port),
        },
        Cable {
            from: (node.clone(), 1),
            to: (system_segment.clone(), 0),
        },
    ];
    Ok(Wiring {
        node,
        config,
        segment,
        system: system_segment,
        router,
        front,
        cables,
    })
}

/// The images of this tree's apps, which a box declares to run them: `pages:1`, the first app
/// (decision 0018) naming itself by its replica; `pages-nocache:1`, the same holding no object
/// in memory; and `board:1`, the noticeboard (decision 0028).
pub fn images() -> Vec<(String, String)> {
    let pages = "bramble-app-pages app.bramble-app-pages.listen=[::]:{port} \
                 app.bramble-app-pages.instance={replica}";
    Vec::from([
        ("pages:1".into(), pages.into()),
        (
            "pages-nocache:1".into(),
            format!("{pages} app.bramble-app-pages.cache-bytes=0"),
        ),
        (
            "board:1".into(),
            "bramble-app-noticeboard app.bramble-app-noticeboard.listen=[::]:{port} \
             app.bramble-app-noticeboard.instance={replica}"
                .into(),
        ),
    ])
}

/// The file in a components directory that holds the component of catalog name `name`, the
/// name an image or the fabric gives: wasmnet's `router` and `switch` are `router.wasm` and
/// `switch.wasm`; any other name `<name>` is a composed node, `node-<name>.wasm`, as
/// `cargo run -p xtask -- build` writes them. `None` for a name that is not 1 to 64 of `a`-`z`,
/// `0`-`9` and `-`, with no `-` at either end: so a name never leaves the directory.
pub fn component_file(name: &str) -> Option<String> {
    let ok = (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-');
    if !ok {
        return None;
    }
    Some(match name {
        "router" | "switch" => format!("{name}.wasm"),
        _ => format!("node-{name}.wasm"),
    })
}

/// The catalog names `config` asks for: the router's (`app.bramble-fabric.component`, or
/// `router`), the front's if the box may hold one (`front-component`, or `bramble-front`), and
/// the component of each image. In order, without repeats.
pub fn catalog(config: &BTreeMap<String, String>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut add = |name: &str| {
        if !names.iter().any(|n| n == name) {
            names.push(name.to_string());
        }
    };
    let get = |k: &str| config.get(&format!("app.bramble-fabric.{k}"));
    if get("router").is_some() {
        add(get("component").map_or("router", String::as_str));
    }
    if get("front").is_some() {
        add(get("front-component").map_or("bramble-front", String::as_str));
    }
    for (key, value) in config {
        if key.starts_with("app.bramble-fabric.image.")
            && let Some(component) = value.split(' ').next()
        {
            add(component);
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(index: u8, host: u8) -> Place {
        Place {
            index,
            host,
            lan: "sw".into(),
            node_port: 0,
            router_port: Some(1),
            latency: 1_000,
        }
    }

    #[test]
    fn names_follow_the_index() {
        let w = wiring(&place(2, 3), &Parts::default()).unwrap();
        assert_eq!(
            (&*w.node, &*w.segment, &*w.system, &*w.router),
            ("n2", "a2", "s2", "r2")
        );
        assert_eq!(w.front, None);
        assert_eq!(w.cables[0].to, ("sw".into(), 0));
        assert_eq!(w.cables[1].to, ("s2".into(), 0));
    }

    #[test]
    fn out_of_range_is_refused() {
        assert_eq!(
            wiring(&place(254, 1), &Parts::default()),
            Err(Refused::Index(254))
        );
        assert_eq!(
            wiring(&place(0, 0), &Parts::default()),
            Err(Refused::Host(0))
        );
        assert_eq!(
            wiring(&place(0, 100), &Parts::default()),
            Err(Refused::Host(100))
        );
        let routed = Parts {
            home_router: true,
            ..Parts::default()
        };
        assert_eq!(wiring(&place(0, 55), &routed), Err(Refused::Host(55)));
        assert!(wiring(&place(0, 54), &routed).is_ok());
        let front = Parts {
            front: Some("lan0".into()),
            ..Parts::default()
        };
        assert_eq!(wiring(&place(0, 1), &front), Err(Refused::FrontWithoutApps));
    }

    #[test]
    fn a_box_without_an_app_space_routes_only_the_system_network() {
        let w = wiring(&place(0, 1), &Parts::default()).unwrap();
        assert_eq!(w.config["routes"], "fd62:7261:6d00::/48 via fe80::1 port 1");
        for key in ["http", "apps-store", "ingress"] {
            assert!(!w.config.contains_key(&format!("app.bramble-node.{key}")));
        }
        assert!(!w.config.keys().any(|k| k.contains(".image.")));
    }

    #[test]
    fn component_files() {
        assert_eq!(component_file("router").as_deref(), Some("router.wasm"));
        assert_eq!(
            component_file("bramble-app-pages").as_deref(),
            Some("node-bramble-app-pages.wasm")
        );
        for bad in ["", "-a", "a-", "../x", "A", "a/b", "a.wasm", "a b"] {
            assert_eq!(component_file(bad), None, "{bad}");
        }
        assert_eq!(component_file(&"a".repeat(65)), None);
    }

    #[test]
    fn the_catalog_a_box_asks_for() {
        let parts = Parts {
            apps: Some(Apps {
                images: images(),
                replica_fuel: None,
            }),
            front: Some("lan0".into()),
            ..Parts::default()
        };
        let w = wiring(&place(0, 1), &parts).unwrap();
        assert_eq!(
            catalog(&w.config),
            [
                "router",
                "bramble-front",
                "bramble-app-noticeboard",
                "bramble-app-pages"
            ]
        );
    }
}
