//! The box's fabric as the node asks things of it: `bramble:node/fabric`, served over wasmnet's
//! interface for in-world controllers, `wasmnet:infra`.
//!
//! The node decides the box's routes (decision 0015) and which app replicas it runs (decisions
//! 0016 and 0017); this component turns what it decided into devices of the fabric.
//!
//! **The router** (`program-router`): wasmnet's public router, a device of two ports, port 0 on
//! the link between boxes and port 1 on the box's app segment, with static routes. Its spec
//! (`wasmnet:infra`'s `apply`) holds its ports and their addresses and no routes, so it is the
//! same spec for every table: applying it creates the router the first time and is a no-op
//! after. The routes change in place, by the router's own command `routes-replace` with the
//! whole static table, sent through `devices.control` after the `apply` (decision 0019): the
//! router keeps its neighbours, its links and their captures, and the frames in flight. Only a
//! new address on one of its ports recreates it.
//!
//! **Replicas** (`start-replica`, `stop-replica`, `replicas`): each a device of its own,
//! `<segment>-<name>`, cabled to the box's app segment, labelled `bramble=replica` and
//! `bramble-segment=<segment>`. Its **image** is a name this component resolves from the
//! images its embedder declares in its config (below): a component of the fabric's catalog and
//! the settings it starts with. Nothing is fetched: a box runs only images its embedder put in
//! its catalog. The replica's config is, in order: the image's settings, with `{replica}` (the
//! device's name), `{port}` (the first port the template lists) and `{address}` (its address)
//! replaced; then the template's environment, each entry a config key and its value, later ones
//! winning (wasmnet's devices take their settings from `wasi:config`; they get no environment
//! variables and no arguments, so a template with arguments is refused); then `mac`, `ipv6` and
//! `ipv6-gateway`, which the environment may not set. Its MAC is `02:42` and the low 32 bits of
//! its address, unique on its segment. Its output goes to the journal (`stdio: journal`).
//!
//! # Config (keys under `app.bramble-fabric.`)
//!
//! | key | value | default |
//! |---|---|---|
//! | `router` | the router device's name | none: `program-router` fails |
//! | `uplink` | the device its port 0 is cabled to (`device` or `device:port`): the link between boxes | **required** with `router` |
//! | `segment` | the device its port 1 and every replica are cabled to: the box's app segment | **required** with `router` |
//! | `mac` | the router's base MAC; port `n` has the base plus `n` | `02:52:00:00:00:00`, wasmnet's |
//! | `latency` | each cable's one-way latency, in ns | `500000` |
//! | `component` | the router's name in the fabric's catalog | `router` |
//! | `ipv4` | port 0's IPv4 address and length (`10.0.0.201/24`), from which its tunnels' outer packets leave | none |
//! | `ipv4-gateway` | the IPv4 router on the uplink (the home router): the router's IPv4 default route; needs `ipv4` | none |
//! | `system` | the device the router's port 2, its **system port**, is cabled to: the node's interface on the system network (decision 0019). The port has the link-local address `fe80::1`, and the node's system address is routed on it | none: no system port |
//! | `image.<image>` | an image: `<catalog name> <key>=<value> ...`, its component and settings, separated by spaces | none: a box runs no image its config does not name |
//! | `replica-fuel` | the fuel each replica may spend in one virtual instant (wasmnet's `fuel_per_instant`) | wasmnet's default |
//!
//! | `front` | the name of the box's front device, which it creates while the node holds its site's front (decision 0030) | none: `set-front` fails |
//! | `front-uplink` | the device the front's port 0 is cabled to (`device` or `device:port`; without a port, the first free one): the site's LAN | **required** with `front` |
//! | `front-component` | the front's name in the fabric's catalog | `bramble-front` |
//!
//! The router it makes carries the label `bramble=box-router`.
//!
//! **The front** (`set-front`, `front-events`; decision 0030): a device of its own, labelled
//! `bramble=front`, cabled to the site's LAN. Its config is the service address (`ipv4`), the
//! front's MAC (`mac`), and `app.bramble-front.relay` and `app.bramble-front.names`; its spec
//! changes only when one of them does, and a changed spec recreates it (the netstack takes no
//! new address while it runs). Its events `front-named` are followed as the router's tunnel
//! events are.
//!
//! **Tunnels** (`add-tunnel`, `remove-tunnel`, `add-tunnel-peer`, `tunnel-events`, `tunnels`;
//! decision 0019): ports of the router, made and changed by its commands through
//! `devices.control` ([`tunnel`]). Their events are followed with `wasmnet:infra`'s
//! `changes.wait-any` and `events.read`, filtered to [`tunnel::EVENT_KINDS`], so a follower wakes
//! in the instant the router journals one, and never polls. The router's spec does not hold
//! them, so it is recreated only for a new address on a port; then the tunnels this component
//! added are added to it again. A tunnel added again with other inbound rules has its rules
//! changed in place (`allow-remove`, `allow-add`). The node's routes over tunnels (a direct
//! tunnel's or a relay's, decision 0025) come with the router, after the tunnels' own, in the
//! same `routes-replace`, so a route moves from one tunnel to another in one command.

#![deny(unsafe_code)]

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, Ipv6Addr};

use wasmnet_det_cbor::build;

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;
pub mod tunnel;

/// The prefix of this component's keys in the box's config.
pub const PREFIX: &str = "app.bramble-fabric.";

/// The router's link-local address on its system port: the node's next hop to the system
/// network.
pub const SYSTEM_LINK_LOCAL: &str = "fe80::1";

/// The label every router this component makes carries.
pub const LABEL: (&str, &str) = ("bramble", "box-router");

/// The label every replica this component makes carries.
pub const REPLICA_LABEL: (&str, &str) = ("bramble", "replica");

/// The label that names a replica's segment, so that a box lists only its own.
pub const SEGMENT_LABEL: &str = "bramble-segment";

/// The most images a box's config declares.
pub const MAX_IMAGES: usize = 64;

/// Config keys a replica's environment may not set: the fabric sets them.
const RESERVED: [&str; 5] = ["mac", "ipv4", "ipv6", "ipv6-gateway", "ports"];

/// An image: a component of the fabric's catalog and the settings it starts with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// Its name in the fabric's catalog.
    pub component: String,
    /// Its settings, in order, before placeholders are replaced.
    pub config: Vec<(String, String)>,
}

/// A replica as the node asks for it (`bramble:node/fabric`, `replica`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replica {
    /// Its name on the box.
    pub name: String,
    /// The image it runs.
    pub image: String,
    /// Its address, with the subnet's length.
    pub address: Prefix,
    /// Its gateway.
    pub gateway: Ipv6Addr,
    /// The first port it listens on.
    pub port: u16,
    /// Its environment.
    pub env: Vec<(String, String)>,
    /// Its arguments.
    pub args: Vec<String>,
}

/// An address and a prefix length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefix {
    /// The address.
    pub address: Ipv6Addr,
    /// The length.
    pub length: u8,
}

impl std::fmt::Display for Prefix {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.address, self.length)
    }
}

/// The box's router as the node wants it (`bramble:node/fabric`, `router`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Router {
    /// Port 0's address on the link between boxes, with that link's prefix length.
    pub transit: Prefix,
    /// Port 1's address on the box's app segment, with the subnet's length; none while the box
    /// does not know its subnet.
    pub segment: Option<Prefix>,
    /// `(destination, via)`: packets for `destination` go to the neighbour `via`.
    pub routes: Vec<(Prefix, Ipv6Addr)>,
    /// The node's system address, reached on the router's system port (port 2), if the box has
    /// one and its wiring a system port.
    pub system: Option<Ipv6Addr>,
    /// `(destination, tunnel)`: packets for `destination` go over the tunnel of that name, which
    /// this component added (decision 0025: a direct tunnel or a relay's).
    pub tunnel_routes: Vec<(Prefix, String)>,
}

/// Where the router goes on the fabric: this component's config.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wiring {
    /// The router device's name.
    pub router: String,
    /// The far end of its port 0.
    pub uplink: String,
    /// The far end of its port 1.
    pub segment: String,
    /// Its base MAC.
    pub mac: String,
    /// Each cable's one-way latency, in ns.
    pub latency: u64,
    /// Its catalog name.
    pub component: String,
    /// Port 0's IPv4 address and length, if it has one.
    pub ipv4: Option<(Ipv4Addr, u8)>,
    /// Its IPv4 default route's next hop, if it has one.
    pub ipv4_gateway: Option<Ipv4Addr>,
    /// The far end of its port 2, the system port, if it has one: the node's system interface.
    pub system: Option<String>,
    /// The images replicas may run, by name.
    pub images: BTreeMap<String, Image>,
    /// The fuel each replica may spend in one virtual instant, if not wasmnet's default.
    pub replica_fuel: Option<u64>,
    /// Where the box's front goes, if its embedder gave it a place for one.
    pub front: Option<FrontWiring>,
}

/// Where the box's front goes on the fabric (decision 0030).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontWiring {
    /// The front device's name.
    pub device: String,
    /// The far end of its port 0: the site's LAN.
    pub uplink: String,
    /// Its catalog name.
    pub component: String,
}

/// The box's front as the node wants it (`bramble:node/fabric`, `front`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Front {
    /// The service address.
    pub address: Ipv4Addr,
    /// The LAN's prefix length.
    pub length: u8,
    /// The front's MAC.
    pub mac: [u8; 6],
    /// Where it passes each connection.
    pub relay: std::net::SocketAddr,
    /// The LAN names it answers.
    pub names: Vec<String>,
}

/// The label every front this component makes carries.
pub const FRONT_LABEL: (&str, &str) = ("bramble", "front");

/// The event of a front that says it holds a name.
pub const FRONT_NAMED: &str = "front-named";

/// A LAN name the front holds, from one of its `front-named` events: `(asked, held)`.
pub fn front_named(fields: &[(String, String)]) -> Option<(String, String)> {
    let get = |key: &str| {
        fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    };
    Some((get("asked")?, get("name")?))
}

impl Wiring {
    /// The front's device spec for `wasmnet:infra`'s `apply`: deterministic CBOR. Fails if the
    /// wiring has no place for a front, or a name is not a DNS label.
    pub fn front_spec(&self, front: &Front) -> Result<Vec<u8>, String> {
        let wiring = self
            .front
            .as_ref()
            .ok_or_else(|| format!("this box has no front (config {PREFIX}front)"))?;
        if !(1..=32).contains(&front.length) {
            return Err(format!("a prefix length of {}", front.length));
        }
        for name in &front.names {
            let ok = !name.is_empty()
                && name.len() <= 63
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !name.starts_with('-')
                && !name.ends_with('-');
            if !ok {
                return Err(format!("{name:?} is not a LAN name"));
            }
        }
        let m = front.mac;
        let mac = format!(
            "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            m[0], m[1], m[2], m[3], m[4], m[5]
        );
        let mut config: Vec<(&str, Vec<u8>)> = vec![
            (
                "app.bramble-front.relay",
                build::text(&front.relay.to_string()),
            ),
            (
                "ipv4",
                build::text(&format!("{}/{}", front.address, front.length)),
            ),
            ("mac", build::text(&mac)),
        ];
        if !front.names.is_empty() {
            config.insert(
                0,
                (
                    "app.bramble-front.names",
                    build::text(&front.names.join(",")),
                ),
            );
        }
        let cable = build::map(&[
            ("port", build::uint(0)),
            ("to", build::text(&wiring.uplink)),
            ("latency", build::uint(self.latency)),
        ]);
        let mut spec = vec![
            ("component", build::text(&wiring.component)),
            ("config", build::map(&config)),
        ];
        if let Some(fuel) = self.replica_fuel {
            spec.push(("fuel_per_instant", build::uint(fuel)));
        }
        spec.push(("wire", build::array(&[cable])));
        Ok(build::map(&spec))
    }

    /// The wiring from a box's whole config; `Ok(None)` if it names no router.
    pub fn from_config(pairs: Vec<(String, String)>) -> Result<Option<Wiring>, String> {
        let mut keys: BTreeMap<String, String> = pairs
            .into_iter()
            .filter_map(|(k, v)| k.strip_prefix(PREFIX).map(|k| (k.to_owned(), v)))
            .collect();
        let mut images = BTreeMap::new();
        let named: Vec<String> = keys
            .keys()
            .filter(|k| k.starts_with("image."))
            .cloned()
            .collect();
        for key in named {
            let value = keys.remove(&key).unwrap_or_default();
            let name = key.strip_prefix("image.").unwrap_or_default();
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_graphic()) {
                return Err(format!("config {PREFIX}{key}: not an image name"));
            }
            if images.len() == MAX_IMAGES {
                return Err(format!("config {PREFIX}{key}: at most {MAX_IMAGES} images"));
            }
            images.insert(name.to_owned(), image(&key, &value)?);
        }
        let Some(router) = keys.remove("router") else {
            return match keys.into_keys().next() {
                Some(key) => Err(format!("config {PREFIX}{key}: set without `router`")),
                None => Ok(None),
            };
        };
        let mut required = |key: &str| {
            keys.remove(key)
                .ok_or_else(|| format!("config {PREFIX}{key}: required with `router`"))
        };
        let uplink = required("uplink")?;
        let segment = required("segment")?;
        let mac = keys
            .remove("mac")
            .unwrap_or_else(|| "02:52:00:00:00:00".to_owned());
        if !is_mac(&mac) {
            return Err(format!(
                "config {PREFIX}mac={mac:?}: expected a MAC like 02:52:00:00:00:00"
            ));
        }
        let latency = match keys.remove("latency") {
            None => 500_000,
            Some(v) => v
                .parse()
                .map_err(|_| format!("config {PREFIX}latency={v:?}: expected ns"))?,
        };
        let component = keys
            .remove("component")
            .unwrap_or_else(|| "router".to_owned());
        let ipv4 = match keys.remove("ipv4") {
            None => None,
            Some(v) => Some(
                v.split_once('/')
                    .and_then(|(a, l)| {
                        let a: Ipv4Addr = a.parse().ok()?;
                        let l: u8 = l.parse().ok().filter(|l| (1..=32).contains(l))?;
                        (!a.is_unspecified() && !a.is_multicast() && !a.is_broadcast())
                            .then_some((a, l))
                    })
                    .ok_or_else(|| {
                        format!("config {PREFIX}ipv4={v:?}: expected an address and a length, like 10.0.0.201/24")
                    })?,
            ),
        };
        let ipv4_gateway = match keys.remove("ipv4-gateway") {
            None => None,
            Some(v) => {
                let gw: Ipv4Addr = v
                    .parse()
                    .ok()
                    .filter(|a: &Ipv4Addr| !a.is_unspecified() && !a.is_multicast())
                    .ok_or_else(|| {
                        format!("config {PREFIX}ipv4-gateway={v:?}: expected an IPv4 address")
                    })?;
                if ipv4.is_none() {
                    return Err(format!("config {PREFIX}ipv4-gateway={v:?}: set `ipv4` too"));
                }
                Some(gw)
            }
        };
        let system = keys.remove("system");
        let replica_fuel = match keys.remove("replica-fuel") {
            None => None,
            Some(v) => Some(v.parse::<u64>().ok().filter(|f| *f > 0).ok_or_else(|| {
                format!("config {PREFIX}replica-fuel={v:?}: expected fuel above 0")
            })?),
        };
        let front = match keys.remove("front") {
            None => None,
            Some(device) => {
                let uplink = keys
                    .remove("front-uplink")
                    .ok_or_else(|| format!("config {PREFIX}front-uplink: required with `front`"))?;
                let component = keys
                    .remove("front-component")
                    .unwrap_or_else(|| "bramble-front".to_owned());
                for (key, name) in [("front", &device), ("front-uplink", &uplink)] {
                    if name.split(':').next().unwrap_or_default().is_empty()
                        || name.contains(char::is_whitespace)
                    {
                        return Err(format!(
                            "config {PREFIX}{key}={name:?}: expected a device name"
                        ));
                    }
                }
                Some(FrontWiring {
                    device,
                    uplink,
                    component,
                })
            }
        };
        if let Some(key) = keys.into_keys().next() {
            return Err(format!("config {PREFIX}{key}: not a key of bramble-fabric"));
        }
        let none = String::new();
        for (key, name) in [
            ("router", &router),
            ("uplink", &uplink),
            ("segment", &segment),
            ("system", system.as_ref().unwrap_or(&none)),
        ] {
            if key == "system" && system.is_none() {
                continue;
            }
            let device = name.split(':').next().unwrap_or_default();
            if device.is_empty() || name.contains(char::is_whitespace) {
                return Err(format!(
                    "config {PREFIX}{key}={name:?}: expected a device name"
                ));
            }
        }
        Ok(Some(Wiring {
            router,
            uplink,
            segment,
            mac,
            latency,
            component,
            ipv4,
            ipv4_gateway,
            system,
            images,
            replica_fuel,
            front,
        }))
    }

    /// The segment's device name (without a port).
    fn segment_device(&self) -> &str {
        self.segment.split(':').next().unwrap_or_default()
    }

    /// The device name of the replica `name`: `<segment>-<name>`.
    pub fn replica_device(&self, name: &str) -> String {
        format!("{}-{name}", self.segment_device())
    }

    /// The replica's name, if `device` is one of this box's replicas' device names.
    pub fn replica_name<'a>(&self, device: &'a str) -> Option<&'a str> {
        device
            .strip_prefix(self.segment_device())?
            .strip_prefix('-')
            .filter(|n| !n.is_empty())
    }

    /// The labels of this box's replicas, sorted by key, as `wasmnet:infra` wants them.
    pub fn replica_labels(&self) -> Vec<(String, String)> {
        vec![
            (REPLICA_LABEL.0.to_owned(), REPLICA_LABEL.1.to_owned()),
            (SEGMENT_LABEL.to_owned(), self.segment_device().to_owned()),
        ]
    }

    /// The device spec of `replica` for `wasmnet:infra`'s `apply`: deterministic CBOR. Fails,
    /// saying why, if its image is not declared, it has arguments, or its environment sets a
    /// key the fabric sets.
    pub fn replica_spec(&self, replica: &Replica) -> Result<Vec<u8>, String> {
        let image = self.images.get(&replica.image).ok_or_else(|| {
            format!(
                "no image {:?} on this box (its images: {})",
                replica.image,
                self.images.keys().cloned().collect::<Vec<_>>().join(", ")
            )
        })?;
        if !replica.args.is_empty() {
            return Err(
                "a replica with arguments: wasmnet's devices take settings, not arguments"
                    .to_owned(),
            );
        }
        let device = self.replica_device(&replica.name);
        let fill = |v: &str| {
            v.replace("{replica}", &device)
                .replace("{port}", &replica.port.to_string())
                .replace("{address}", &replica.address.address.to_string())
        };
        let mut config: BTreeMap<String, String> = image
            .config
            .iter()
            .map(|(k, v)| (k.clone(), fill(v)))
            .collect();
        for (key, value) in &replica.env {
            if RESERVED.contains(&key.as_str()) {
                return Err(format!("the environment sets {key}, which the fabric sets"));
            }
            config.insert(key.clone(), value.clone());
        }
        let host = replica.address.address.to_bits() as u32;
        let h = host.to_be_bytes();
        config.insert(
            "mac".to_owned(),
            format!("02:42:{:02x}:{:02x}:{:02x}:{:02x}", h[0], h[1], h[2], h[3]),
        );
        config.insert("ipv6".to_owned(), replica.address.to_string());
        config.insert("ipv6-gateway".to_owned(), replica.gateway.to_string());
        let config: Vec<(&str, Vec<u8>)> = config
            .iter()
            .map(|(k, v)| (k.as_str(), build::text(v)))
            .collect();
        let cable = build::map(&[
            ("port", build::uint(0)),
            ("to", build::text(&self.segment)),
            ("latency", build::uint(self.latency)),
        ]);
        let mut spec = vec![
            ("component", build::text(&image.component)),
            ("config", build::map(&config)),
        ];
        if let Some(fuel) = self.replica_fuel {
            spec.push(("fuel_per_instant", build::uint(fuel)));
        }
        spec.push(("stdio", build::text("journal")));
        spec.push(("wire", build::array(&[cable])));
        Ok(build::map(&spec))
    }

    /// The router's device spec for `wasmnet:infra`'s `apply`: deterministic CBOR of its ports
    /// and their addresses, and no routes, so the same ports always give the same bytes and a
    /// new table is no change of the spec (the routes change by [`Wiring::routes_command`]).
    pub fn spec(&self, router: &Router) -> Vec<u8> {
        let mut config: Vec<(&str, Vec<u8>)> = vec![
            (
                "ports",
                build::text(if self.system.is_some() { "3" } else { "2" }),
            ),
            ("mac", build::text(&self.mac)),
            ("port0.ipv6", build::text(&router.transit.to_string())),
            ("trace.route-lookup", build::text("none")),
            ("trace.ttl-decrement", build::text("none")),
        ];
        if let Some(segment) = router.segment {
            config.push(("port1.ipv6", build::text(&segment.to_string())));
        }
        if let Some((address, length)) = self.ipv4 {
            config.push(("port0.ipv4", build::text(&format!("{address}/{length}"))));
        }
        if self.system.is_some() {
            config.push(("port2.ipv6-link-local", build::text(SYSTEM_LINK_LOCAL)));
        }
        let cable = |port: u64, to: &str| {
            build::map(&[
                ("port", build::uint(port)),
                ("to", build::text(to)),
                ("latency", build::uint(self.latency)),
            ])
        };
        let mut cables = vec![cable(0, &self.uplink), cable(1, &self.segment)];
        if let Some(system) = &self.system {
            cables.push(cable(2, system));
        }
        build::map(&[
            ("component", build::text(&self.component)),
            ("config", build::map(&config)),
            ("wire", build::array(&cables)),
        ])
    }

    /// The router command that makes its static routes `router`'s: `routes-replace` and the
    /// whole table, as `(command, argument)` for `devices.control`. In order: the IPv4 default
    /// route of the wiring if it has one; the node's routes; the node's system address on the
    /// system port, if both are there; `tunnels`, each `(destination, tunnel)` over a tunnel
    /// of the router (the routes the tunnels were added with); and the router's own routes over
    /// tunnels. An empty table removes every static route.
    pub fn routes_command(
        &self,
        router: &Router,
        tunnels: &[(Prefix, String)],
    ) -> (&'static str, String) {
        let mut items: Vec<String> = Vec::new();
        if let Some(gateway) = self.ipv4_gateway {
            items.push(format!("default via {gateway}"));
        }
        for (destination, via) in &router.routes {
            items.push(format!("{destination} via {via}"));
        }
        if let (Some(address), Some(_)) = (router.system, &self.system) {
            items.push(format!("{address}/128 port 2"));
        }
        for (destination, tunnel) in tunnels.iter().chain(&router.tunnel_routes) {
            items.push(format!("{destination} tunnel {tunnel}"));
        }
        ("routes-replace", items.join(","))
    }
}

/// An image from its config value: `<catalog name> <key>=<value> ...`.
fn image(key: &str, value: &str) -> Result<Image, String> {
    let mut words = value.split(' ').filter(|w| !w.is_empty());
    let component = words
        .next()
        .ok_or_else(|| {
            format!("config {PREFIX}{key}: expected `<catalog name> <key>=<value> ...`")
        })?
        .to_owned();
    let mut config = Vec::new();
    for word in words {
        let (k, v) = word
            .split_once('=')
            .filter(|(k, _)| !k.is_empty())
            .ok_or_else(|| format!("config {PREFIX}{key}: {word:?} is not <key>=<value>"))?;
        if RESERVED.contains(&k) {
            return Err(format!("config {PREFIX}{key}: {k} is the fabric's to set"));
        }
        config.push((k.to_owned(), v.to_owned()));
    }
    Ok(Image { component, config })
}

fn is_mac(text: &str) -> bool {
    let parts: Vec<&str> = text.split(':').collect();
    parts.len() == 6
        && parts
            .iter()
            .all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasmnet_det_cbor::{Value, decode};

    fn pairs(p: &[(&str, &str)]) -> Vec<(String, String)> {
        p.iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn wiring() -> Wiring {
        Wiring::from_config(pairs(&[
            ("ipv6", "fd00:1a::1/64"),
            ("app.bramble-fabric.router", "r0"),
            ("app.bramble-fabric.uplink", "lan"),
            ("app.bramble-fabric.segment", "a0"),
            ("app.bramble-fabric.mac", "02:00:00:02:01:00"),
        ]))
        .unwrap()
        .unwrap()
    }

    fn router(routes: usize) -> Router {
        let p = |a: &str, length| Prefix {
            address: a.parse().unwrap(),
            length,
        };
        Router {
            transit: p("fd00:1a::1:1", 64),
            segment: Some(p("fd44:4174:2d57:3046:d057:82f5:0:1", 96)),
            routes: (0..routes)
                .map(|i| {
                    (
                        p(&format!("fd44:4174:2d57:{i}::"), 96),
                        format!("fd00:1a::1:{}", i + 2).parse().unwrap(),
                    )
                })
                .collect(),
            system: None,
            tunnel_routes: Vec::new(),
        }
    }

    #[test]
    fn no_router_no_wiring_and_errors_name_the_key() {
        assert_eq!(Wiring::from_config(pairs(&[("ipv6", "x")])), Ok(None));
        for (p, needle) in [
            (
                vec![("app.bramble-fabric.uplink", "lan")],
                "without `router`",
            ),
            (
                vec![("app.bramble-fabric.router", "r0")],
                "uplink: required",
            ),
            (
                vec![
                    ("app.bramble-fabric.router", "r0"),
                    ("app.bramble-fabric.uplink", "lan"),
                    ("app.bramble-fabric.segment", "a0"),
                    ("app.bramble-fabric.mac", "02:00"),
                ],
                "mac=",
            ),
            (
                vec![
                    ("app.bramble-fabric.router", "r0"),
                    ("app.bramble-fabric.uplink", "lan"),
                    ("app.bramble-fabric.segment", "a0"),
                    ("app.bramble-fabric.colour", "red"),
                ],
                "colour: not a key",
            ),
            (
                vec![
                    ("app.bramble-fabric.router", "r0"),
                    ("app.bramble-fabric.uplink", "lan"),
                    ("app.bramble-fabric.segment", "a0"),
                    ("app.bramble-fabric.ipv4", "10.0.0.201"),
                ],
                "ipv4=",
            ),
            (
                vec![
                    ("app.bramble-fabric.router", "r0"),
                    ("app.bramble-fabric.uplink", "lan"),
                    ("app.bramble-fabric.segment", "a0"),
                    ("app.bramble-fabric.ipv4-gateway", "10.0.0.254"),
                ],
                "set `ipv4` too",
            ),
        ] {
            let err = Wiring::from_config(pairs(&p)).unwrap_err();
            assert!(err.contains(needle), "{err:?} lacks {needle:?}");
        }
    }

    #[test]
    fn the_spec_is_the_routers_ports_and_cables_and_routes_go_by_command() {
        let spec = wiring().spec(&router(2));
        let v = decode(&spec).expect("deterministic CBOR");
        assert_eq!(v.get("component").and_then(Value::as_text), Some("router"));
        let config = v.get("config").unwrap();
        let get = |k: &str| config.get(k).and_then(Value::as_text);
        assert_eq!(get("ports"), Some("2"));
        assert_eq!(get("mac"), Some("02:00:00:02:01:00"));
        assert_eq!(get("port0.ipv6"), Some("fd00:1a::1:1/64"));
        assert_eq!(
            get("port1.ipv6"),
            Some("fd44:4174:2d57:3046:d057:82f5:0:1/96")
        );
        assert_eq!(get("routes"), None, "routes go by command");
        assert_eq!(get("port0.ipv4"), None);
        assert_eq!(
            wiring().routes_command(&router(2), &[]),
            (
                "routes-replace",
                "fd44:4174:2d57::/96 via fd00:1a::1:2,fd44:4174:2d57:1::/96 via fd00:1a::1:3"
                    .to_owned()
            )
        );
        assert_eq!(
            wiring().routes_command(&router(0), &[]).1,
            "",
            "no routes: every static route goes"
        );
        let Some(Value::Array(cables)) = v.get("wire") else {
            panic!("no cables")
        };
        assert_eq!(cables.len(), 2);
        assert_eq!(cables[0].get("to").and_then(Value::as_text), Some("lan"));
        assert_eq!(cables[1].get("port").and_then(Value::as_uint), Some(1));
        assert_eq!(
            cables[1].get("latency").and_then(Value::as_uint),
            Some(500_000)
        );
    }

    #[test]
    fn a_router_for_tunnels_has_ipv4_and_its_default_route_and_may_lack_a_segment() {
        let w = Wiring::from_config(pairs(&[
            ("app.bramble-fabric.router", "r1"),
            ("app.bramble-fabric.uplink", "lan1"),
            ("app.bramble-fabric.segment", "a1"),
            ("app.bramble-fabric.ipv4", "10.0.0.201/24"),
            ("app.bramble-fabric.ipv4-gateway", "10.0.0.254"),
        ]))
        .unwrap()
        .unwrap();
        let mut r = router(1);
        r.segment = None;
        let v = decode(&w.spec(&r)).unwrap();
        let config = v.get("config").unwrap();
        let get = |k: &str| config.get(k).and_then(Value::as_text);
        assert_eq!(get("port0.ipv4"), Some("10.0.0.201/24"));
        assert_eq!(get("port1.ipv6"), None, "no subnet yet: port 1 unaddressed");
        assert_eq!(get("ports"), Some("2"), "still cabled to its segment");
        assert_eq!(
            w.routes_command(&r, &[]).1,
            "default via 10.0.0.254,fd44:4174:2d57::/96 via fd00:1a::1:2"
        );
        r.routes.clear();
        assert_eq!(w.routes_command(&r, &[]).1, "default via 10.0.0.254");
        // The subnet arriving is a new spec: the router is recreated once.
        assert_ne!(w.spec(&r), w.spec(&router(0)));
    }

    #[test]
    fn a_system_port_carries_the_nodes_system_address_and_tunnels_carry_their_routes() {
        let w = Wiring::from_config(pairs(&[
            ("app.bramble-fabric.router", "r1"),
            ("app.bramble-fabric.uplink", "lan1"),
            ("app.bramble-fabric.segment", "a1"),
            ("app.bramble-fabric.system", "s1"),
        ]))
        .unwrap()
        .unwrap();
        let mut r = router(0);
        r.system = Some("fd62:7261:6d00::2".parse().unwrap());
        let v = decode(&w.spec(&r)).unwrap();
        let config = v.get("config").unwrap();
        let get = |k: &str| config.get(k).and_then(Value::as_text);
        assert_eq!(get("ports"), Some("3"));
        assert_eq!(get("port2.ipv6-link-local"), Some(SYSTEM_LINK_LOCAL));
        let Some(Value::Array(cables)) = v.get("wire") else {
            panic!("no cables")
        };
        assert_eq!(cables[2].get("to").and_then(Value::as_text), Some("s1"));
        assert_eq!(cables[2].get("port").and_then(Value::as_uint), Some(2));
        let tunnels = [(
            Prefix {
                address: "fd62:7261:6d00::".parse().unwrap(),
                length: 48,
            },
            "entry".to_owned(),
        )];
        assert_eq!(
            w.routes_command(&r, &tunnels).1,
            "fd62:7261:6d00::2/128 port 2,fd62:7261:6d00::/48 tunnel entry"
        );
        // The node's routes over tunnels come last: a direct tunnel's and a relay's.
        let host = |a: &str| Prefix {
            address: a.parse().unwrap(),
            length: 128,
        };
        r.tunnel_routes = vec![
            (host("fd62:7261:6d00::1"), "p-a".to_owned()),
            (host("fd62:7261:6d00::3"), "p-a".to_owned()),
        ];
        assert_eq!(
            w.routes_command(&r, &tunnels).1,
            "fd62:7261:6d00::2/128 port 2,fd62:7261:6d00::/48 tunnel entry,\
             fd62:7261:6d00::1/128 tunnel p-a,fd62:7261:6d00::3/128 tunnel p-a"
        );
        r.tunnel_routes.clear();
        // A system address without a system port is not routed; the system address does not
        // change the spec, so it never recreates the router.
        let bare = wiring();
        assert_eq!(bare.routes_command(&r, &[]).1, "");
        let mut other = r.clone();
        other.system = None;
        assert_eq!(w.spec(&r), w.spec(&other));
    }

    fn replica(image: &str) -> Replica {
        Replica {
            name: "web-2-0".to_owned(),
            image: image.to_owned(),
            address: Prefix {
                address: "fd44:4174:2d57:3046:d057:82f5:1:5".parse().unwrap(),
                length: 96,
            },
            gateway: "fd44:4174:2d57:3046:d057:82f5:0:1".parse().unwrap(),
            port: 8080,
            env: vec![("app.http-server.version".to_owned(), "9".to_owned())],
            args: vec![],
        }
    }

    #[test]
    fn a_replica_is_its_image_its_environment_and_its_address() {
        let w = Wiring::from_config(pairs(&[
            ("app.bramble-fabric.router", "r0"),
            ("app.bramble-fabric.uplink", "lan"),
            ("app.bramble-fabric.segment", "a0"),
            (
                "app.bramble-fabric.image.pages:1",
                "http-server app.http-server.listen=[::]:{port} app.http-server.instance={replica} app.http-server.version=1",
            ),
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(w.replica_device("web-2-0"), "a0-web-2-0");
        assert_eq!(w.replica_name("a0-web-2-0"), Some("web-2-0"));
        assert_eq!(w.replica_name("a1-web-2-0"), None);
        assert_eq!(w.replica_name("a0-"), None);
        let v = decode(&w.replica_spec(&replica("pages:1")).unwrap()).unwrap();
        assert_eq!(
            v.get("component").and_then(Value::as_text),
            Some("http-server")
        );
        assert_eq!(v.get("stdio").and_then(Value::as_text), Some("journal"));
        let config = v.get("config").unwrap();
        let get = |k: &str| config.get(k).and_then(Value::as_text);
        assert_eq!(get("app.http-server.listen"), Some("[::]:8080"));
        assert_eq!(get("app.http-server.instance"), Some("a0-web-2-0"));
        assert_eq!(
            get("app.http-server.version"),
            Some("9"),
            "the environment wins"
        );
        assert_eq!(get("ipv6"), Some("fd44:4174:2d57:3046:d057:82f5:1:5/96"));
        assert_eq!(
            get("ipv6-gateway"),
            Some("fd44:4174:2d57:3046:d057:82f5:0:1")
        );
        assert_eq!(get("mac"), Some("02:42:00:01:00:05"));
        let Some(Value::Array(cables)) = v.get("wire") else {
            panic!("no cable")
        };
        assert_eq!(cables[0].get("to").and_then(Value::as_text), Some("a0"));
        assert!(v.get("fuel_per_instant").is_none(), "wasmnet's default");
        let mut fueled = w.clone();
        fueled.replica_fuel = Some(4_000_000_000);
        let v = decode(&fueled.replica_spec(&replica("pages:1")).unwrap()).unwrap();
        assert!(v.get("fuel_per_instant").is_some());
        // Refused: an image not declared, arguments, a key the fabric sets.
        assert!(
            w.replica_spec(&replica("nope"))
                .unwrap_err()
                .contains("no image")
        );
        let mut r = replica("pages:1");
        r.args = vec!["-v".to_owned()];
        assert!(w.replica_spec(&r).unwrap_err().contains("arguments"));
        let mut r = replica("pages:1");
        r.env = vec![("ipv6".to_owned(), "fd00::1/64".to_owned())];
        assert!(w.replica_spec(&r).unwrap_err().contains("ipv6"));
        // A malformed image is named in the error.
        let err = Wiring::from_config(pairs(&[
            ("app.bramble-fabric.router", "r0"),
            ("app.bramble-fabric.uplink", "lan"),
            ("app.bramble-fabric.segment", "a0"),
            ("app.bramble-fabric.image.x", "http-server listen"),
        ]))
        .unwrap_err();
        assert!(err.contains("image.x"), "{err}");
    }

    #[test]
    fn a_front_is_its_address_its_mac_its_relay_and_its_names() {
        let w = Wiring::from_config(pairs(&[
            ("app.bramble-fabric.router", "r0"),
            ("app.bramble-fabric.uplink", "lan0:1"),
            ("app.bramble-fabric.segment", "a0"),
            ("app.bramble-fabric.front", "f0"),
            ("app.bramble-fabric.front-uplink", "lan0"),
        ]))
        .unwrap()
        .unwrap();
        let front = Front {
            address: "10.0.0.250".parse().unwrap(),
            length: 24,
            mac: [0x02, 0xce, 0x0c, 0x1f, 0x90, 0x9b],
            relay: "10.0.0.1:80".parse().unwrap(),
            names: vec!["noticeboard".to_owned(), "site".to_owned()],
        };
        let v = decode(&w.front_spec(&front).unwrap()).unwrap();
        assert_eq!(
            v.get("component").and_then(Value::as_text),
            Some("bramble-front")
        );
        let config = v.get("config").unwrap();
        let get = |k: &str| config.get(k).and_then(Value::as_text);
        assert_eq!(get("ipv4"), Some("10.0.0.250/24"));
        assert_eq!(get("mac"), Some("02:ce:0c:1f:90:9b"));
        assert_eq!(get("app.bramble-front.relay"), Some("10.0.0.1:80"));
        assert_eq!(get("app.bramble-front.names"), Some("noticeboard,site"));
        let Some(Value::Array(cables)) = v.get("wire") else {
            panic!("no cable")
        };
        assert_eq!(cables[0].get("to").and_then(Value::as_text), Some("lan0"));
        // The same front is the same spec; other names are another.
        assert_eq!(w.front_spec(&front), w.front_spec(&front.clone()));
        let mut fewer = front.clone();
        fewer.names.pop();
        assert_ne!(w.front_spec(&fewer), w.front_spec(&front));
        // No names: no key. A name that is not a label, or no place for a front: refused.
        fewer.names.clear();
        let v = decode(&w.front_spec(&fewer).unwrap()).unwrap();
        assert!(
            v.get("config")
                .unwrap()
                .get("app.bramble-front.names")
                .is_none()
        );
        let mut bad = front.clone();
        bad.names = vec!["Site".to_owned()];
        assert!(w.front_spec(&bad).is_err());
        assert!(
            wiring()
                .front_spec(&front)
                .unwrap_err()
                .contains("no front")
        );
        // A front without its uplink is refused.
        let err = Wiring::from_config(pairs(&[
            ("app.bramble-fabric.router", "r0"),
            ("app.bramble-fabric.uplink", "lan0:1"),
            ("app.bramble-fabric.segment", "a0"),
            ("app.bramble-fabric.front", "f0"),
        ]))
        .unwrap_err();
        assert!(err.contains("front-uplink"), "{err}");
        let named = vec![
            ("asked".to_owned(), "board".to_owned()),
            ("name".to_owned(), "board-2.local".to_owned()),
        ];
        assert_eq!(
            front_named(&named),
            Some(("board".to_owned(), "board-2.local".to_owned()))
        );
    }

    #[test]
    fn a_new_table_is_the_same_spec_and_a_new_address_is_not() {
        assert_eq!(wiring().spec(&router(3)), wiring().spec(&router(2)));
        assert_eq!(wiring().spec(&router(3)), wiring().spec(&router(0)));
        let mut moved = router(3);
        moved.transit.address = "fd00:1a::1:9".parse().unwrap();
        assert_ne!(wiring().spec(&moved), wiring().spec(&router(3)));
    }
}
