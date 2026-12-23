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
//! the settings it starts with. An image may also be an **image reference** (`sha256:<64 hex>`,
//! decision 0070): an image the node read from the store, checked and handed over
//! (`supply-image`), which wasmnet keeps until `release-image`; such a replica's config is its
//! environment only, with no settings of the box's and no placeholders. The fabric fetches
//! nothing itself. The replica's config is, in order: the image's settings, with `{replica}` (the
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
//! | `ipv4-gateway` | the IPv4 router on the uplink (the home router): the router's IPv4 default route, or its route to `ipv4-gateway-to`; needs `ipv4` | none |
//! | `ipv4-gateway-to` | the destinations reached through `ipv4-gateway`, a prefix (`198.18.0.0/15`, the key's shared Internet): with a way out, the home router carries only these and the uplink the rest (decision 0067, section 11.9) | every destination: the default route |
//! | `system` | the device the router's port 2, its **system port**, is cabled to: the node's interface on the system network (decision 0019). The port has the link-local address `fe80::1`, and the node's system address is routed on it | none: no system port |
//! | `image.<image>` | an image: `<catalog name> <key>=<value> ...`, its component and settings, separated by spaces | none: a box runs no image its config does not name |
//! | `replica-fuel` | the fuel each replica may spend in one virtual instant (wasmnet's `fuel_per_instant`) | wasmnet's default |
//!
//! | `front` | the name of the box's front device, which it creates while the node holds its site's front (decision 0030) | none: `set-front` fails |
//! | `front-uplink` | the device the front's port 0 is cabled to (`device` or `device:port`; without a port, the first free one): the site's LAN | **required** with `front` |
//! | `front-component` | the front's name in the fabric's catalog | `bramble-front` |
//! | `device.<role>` | a device of the box's own that the node starts by role (`start-device`; decision 0067: `edge`, the HTTP edge device; `meeting` and `home`, the place's meeting device and home router): `<device name> <catalog name> <key>=<value> ...`, its whole config, its address and MAC among them. A value's `%XX` is the byte `XX` (a space is `%20`). Two kinds of word are the fabric's, not config: `@<port>=<device>[:<port>]`, a cable from that port (port 0's goes to the system segment unless one is given), and `@disk=<name>`, a disk of the device's own (wasmnet's `disk.specs`), which its host fills (decision 0067, section 11.6); needs `system` | none: `start-device` fails |
//!
//! | `way-out.address` | the router's IPv4 address on the system segment: the box's way out to the host's sockets (decision 0067, section 12.2a; [`WayOut`]); the router is then `router-uplink` (`component`) with its uplink behind port 3; needs `system`; beside `ipv4-gateway` only with `ipv4-gateway-to` | none: no way out |
//! | `way-out.devices` | the addresses on the system segment routed to and from the way out, comma-separated | none |
//! | `way-out.allow` | the uplink's egress rules, comma-separated (`<any\|tcp\|udp\|dns> [from <prefix>] [to <prefix>] [dport <p>]`), added by its commands when the router is made | none: nothing goes out |
//! | `way-out.loopback` | the inside address that stands for the host's own loopback (`uplink.host-loopback`) | none |
//! | `way-out.forwards` | the ways in through the uplink (`uplink.forwards`), comma-separated: `tcp <host address>:<port> to <address on the system segment>:<port>`, each such address routed on the system port as a device's is (decision 0092) | none: nothing comes in |
//! | `way-out.stun-address` | the address the uplink's STUN answers name (`uplink.stun-address`): the loopback's inside address, for a box whose grant reaches its own machine alone | the uplink's choice |
//! | `way-out.transit` | the router's IPv4 address on its uplink's port, port 3, the first of a `/30` whose second is the uplink's: the default route's next hop and the name service (decision 0089: a box whose peers are machines of a home takes one in no home's range) | `10.255.255.1` ([`UPLINK_PORT_ADDRESS`]) |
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

use std::collections::{BTreeMap, BTreeSet};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4};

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

/// Whether `image` is an image reference (`sha256:` and anything, decision 0070), which the
/// fabric hands to wasmnet as it is: wasmnet refuses one that is not 64 lower-case hex digits.
pub fn is_reference(image: &str) -> bool {
    image.starts_with("sha256:")
}

/// The digest the fabric asks wasmnet to release to learn whether this box may supply images
/// (`may-supply`): one nobody holds, so the release changes nothing and journals nothing. It
/// stands in for a question wasmnet does not have (`docs/wasmnet-needs.md`).
pub const PROBE_DIGEST: &str =
    "sha256:0000000000000000000000000000000000000000000000000000000000000000";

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
    /// Its IPv4 gateway on port 0, if it has one: the next hop of its default route, or of its
    /// route to [`Wiring::ipv4_gateway_to`].
    pub ipv4_gateway: Option<Ipv4Addr>,
    /// The destinations reached through [`Wiring::ipv4_gateway`], if not every one: an address
    /// and a length, canonical.
    pub ipv4_gateway_to: Option<(Ipv4Addr, u8)>,
    /// The far end of its port 2, the system port, if it has one: the node's system interface.
    pub system: Option<String>,
    /// The images replicas may run, by name.
    pub images: BTreeMap<String, Image>,
    /// The fuel each replica may spend in one virtual instant, if not wasmnet's default.
    pub replica_fuel: Option<u64>,
    /// Where the box's front goes, if its embedder gave it a place for one.
    pub front: Option<FrontWiring>,
    /// The box's own devices on its system segment, by role, as its embedder declared them.
    pub devices: BTreeMap<String, SystemDevice>,
    /// The router's way out to the host's sockets, if its host gives the box one.
    pub way_out: Option<WayOut>,
}

/// The router's way out (decision 0067, section 12.2a): its uplink behind port 3, and the
/// devices of the box's own on its system segment that may reach it.
///
/// The router is then wasmnet's `router-uplink` image: port 3 is the uplink's
/// ([`UPLINK_PORT_ADDRESS`], the uplink at [`UPLINK_ADDRESS`], the IPv4 default route), and the
/// system port takes [`WayOut::address`] as a `/32` with a route to each of
/// [`WayOut::devices`] alone, so the node's own address on the segment is routed only when a way in leads to it
/// ([`WayOut::forwards`]). Ports 0
/// and 1 forward IPv6 only (`any to ::/0`): nothing from the LAN or the app segment reaches the
/// system segment's IPv4 range through the router. The egress rules start empty in the spec and
/// are added by the uplink's commands (`uplink-allow-add`) when the router is made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WayOut {
    /// The router's address on the system segment: the devices' IPv4 gateway.
    pub address: Ipv4Addr,
    /// The devices on the system segment routed to and from the way out.
    pub devices: Vec<Ipv4Addr>,
    /// The uplink's egress rules (wasmnet's syntax), each added by a command.
    pub allow: Vec<String>,
    /// The inside address that stands for the host's own loopback (`uplink.host-loopback`), if
    /// the host lets the box reach services on its machine.
    pub loopback: Option<Ipv4Addr>,
    /// The address the uplink's STUN answers name (`uplink.stun-address`), if not the uplink's own
    /// choice: the loopback's inside address, for a box whose grant reaches its machine alone.
    pub stun_address: Option<Ipv4Addr>,
    /// The router's address on port 3, the first of a `/30`; the uplink is the second.
    pub transit: Ipv4Addr,
    /// The ways in: a host address the uplink listens on, and where on the system segment each
    /// connection accepted there is opened (decision 0092).
    pub forwards: Vec<(SocketAddr, SocketAddrV4)>,
}

/// The router's address on its uplink's port, port 3, and the port's length.
pub const UPLINK_PORT_ADDRESS: &str = "10.255.255.1/30";

/// The uplink's address: the next hop of the IPv4 default route, and the name service.
pub const UPLINK_ADDRESS: &str = "10.255.255.2";

/// The most connections the ways in hold at once, of the uplink's 256 flows: any program of the
/// machine can open one, and what is left is the way out's.
pub const MAX_FORWARDED: u32 = 64;

/// The router's address on port 3 by default ([`UPLINK_PORT_ADDRESS`]'s).
pub const TRANSIT: Ipv4Addr = Ipv4Addr::new(10, 255, 255, 1);

impl WayOut {
    /// The addresses on the system segment the ways in lead to, each once.
    fn forwarded(&self) -> impl Iterator<Item = Ipv4Addr> {
        let to: BTreeSet<Ipv4Addr> = self.forwards.iter().map(|(_, to)| *to.ip()).collect();
        to.into_iter()
    }

    /// The uplink's address: the second of the transit `/30`, the default route's next hop.
    pub fn uplink(&self) -> Ipv4Addr {
        Ipv4Addr::from(u32::from(self.transit).wrapping_add(1))
    }
}

/// The rule that lets a port with it forward IPv6 only (wasmnet's router: a rule with a prefix
/// matches only that prefix's family).
const IPV6_ONLY: &str = "any to ::/0";

/// A device of the box's own on its system segment (decision 0067: `edge`, the HTTP edge
/// device), as the embedder declared it: everything about it is the embedder's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemDevice {
    /// Its device name.
    pub device: String,
    /// Its catalog name.
    pub component: String,
    /// Its whole config, in order: its address and MAC among them.
    pub config: Vec<(String, String)>,
    /// Its cables, `port` to `device` or `device:port`; port 0's is the system segment's
    /// unless one is named here.
    pub cables: BTreeMap<u32, String>,
    /// The names of its own disks.
    pub disks: Vec<String>,
}

/// The label every system device this component makes carries.
pub const DEVICE_LABEL: (&str, &str) = ("bramble", "system-device");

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
        let mut devices = BTreeMap::new();
        let declared: Vec<String> = keys
            .keys()
            .filter(|k| k.starts_with("device."))
            .cloned()
            .collect();
        for key in declared {
            let value = keys.remove(&key).unwrap_or_default();
            let role = key.strip_prefix("device.").unwrap_or_default();
            if role.is_empty() || !role.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') {
                return Err(format!("config {PREFIX}{key}: not a role"));
            }
            devices.insert(role.to_owned(), system_device(&key, &value)?);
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
        let ipv4_gateway_to = match keys.remove("ipv4-gateway-to") {
            None => None,
            Some(v) => {
                let to = v
                    .split_once('/')
                    .and_then(|(a, l)| {
                        let a: Ipv4Addr = a.parse().ok()?;
                        let l: u8 = l.parse().ok().filter(|l| (1..=32).contains(l))?;
                        let mask = u32::MAX.checked_shl(32 - u32::from(l)).unwrap_or(0);
                        (u32::from(a) & !mask == 0).then_some((a, l))
                    })
                    .ok_or_else(|| {
                        format!("config {PREFIX}ipv4-gateway-to={v:?}: expected a prefix, like 198.18.0.0/15")
                    })?;
                if ipv4_gateway.is_none() {
                    return Err(format!(
                        "config {PREFIX}ipv4-gateway-to={v:?}: set `ipv4-gateway` too"
                    ));
                }
                Some(to)
            }
        };
        let system = keys.remove("system");
        if system.is_none() && !devices.is_empty() {
            return Err(format!(
                "config {PREFIX}device.*: a device of the box's own needs `system`, its segment"
            ));
        }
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
        let way_out = way_out(&mut keys)?;
        if way_out.is_some() && system.is_none() {
            return Err(format!("config {PREFIX}way-out.*: needs `system`"));
        }
        if way_out.is_some() && ipv4_gateway.is_some() && ipv4_gateway_to.is_none() {
            return Err(format!(
                "config {PREFIX}way-out.*: the uplink is the IPv4 default route; beside `ipv4-gateway` only with `ipv4-gateway-to`"
            ));
        }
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
            ipv4_gateway_to,
            system,
            images,
            replica_fuel,
            front,
            devices,
            way_out,
        }))
    }

    /// The uplink's commands that add its egress rules: `(command, argument)` for
    /// `devices.control`, each answered `added` or `unchanged`. Empty without a way out.
    pub fn uplink_commands(&self) -> Vec<(&'static str, String)> {
        self.way_out
            .iter()
            .flat_map(|w| w.allow.iter())
            .map(|rule| ("uplink-allow-add", rule.clone()))
            .collect()
    }

    /// The device name and the spec for `wasmnet:infra`'s `apply` of the box's device of `role`:
    /// its component and config as declared, its port 0 cabled to the system segment. Fails if
    /// the embedder declared no device of that role.
    pub fn device_spec(&self, role: &str) -> Result<(String, Vec<u8>), String> {
        let d = self.devices.get(role).ok_or_else(|| {
            format!("this box has no device {role:?} (config {PREFIX}device.{role})")
        })?;
        let system = self
            .system
            .as_ref()
            .ok_or_else(|| format!("this box has no system segment (config {PREFIX}system)"))?;
        let system = system.split(':').next().unwrap_or_default();
        let config: Vec<(&str, Vec<u8>)> = d
            .config
            .iter()
            .map(|(k, v)| (k.as_str(), build::text(v)))
            .collect();
        let cable = |port: u32, to: &str| {
            build::map(&[
                ("port", build::uint(u64::from(port))),
                ("to", build::text(to)),
                ("latency", build::uint(self.latency)),
            ])
        };
        let mut wire = Vec::new();
        if !d.cables.contains_key(&0) {
            wire.push(cable(0, system));
        }
        wire.extend(d.cables.iter().map(|(port, to)| cable(*port, to)));
        let mut spec = vec![
            ("component", build::text(&d.component)),
            ("config", build::map(&config)),
        ];
        if !d.disks.is_empty() {
            // wasmnet's disk extension's own key: the disks the device has, empty until its
            // host fills them.
            let disks: Vec<Vec<u8>> = d
                .disks
                .iter()
                .map(|name| build::map(&[("name", build::text(name))]))
                .collect();
            spec.push(("disk.specs", build::array(&disks)));
        }
        if let Some(fuel) = self.replica_fuel {
            spec.push(("fuel_per_instant", build::uint(fuel)));
        }
        spec.push(("stdio", build::text("journal")));
        spec.push(("wire", build::array(&wire)));
        Ok((d.device.clone(), build::map(&spec)))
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
    /// key the fabric sets. An image reference (`sha256:<64 hex>`, decision 0070) is the spec's
    /// component as it is, an image this box supplied, and its settings are the environment
    /// only: no catalog settings, so no placeholders.
    pub fn replica_spec(&self, replica: &Replica) -> Result<Vec<u8>, String> {
        let by_reference;
        let image = if is_reference(&replica.image) {
            by_reference = Image {
                component: replica.image.clone(),
                config: Vec::new(),
            };
            &by_reference
        } else {
            self.images.get(&replica.image).ok_or_else(|| {
                format!(
                    "no image {:?} on this box (its images: {})",
                    replica.image,
                    self.images.keys().cloned().collect::<Vec<_>>().join(", ")
                )
            })?
        };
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
        let ports = match (&self.system, &self.way_out) {
            (Some(_), Some(_)) => "4",
            (Some(_), None) => "3",
            _ => "2",
        };
        let mut config: Vec<(&str, Vec<u8>)> = vec![
            ("ports", build::text(ports)),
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
        if let Some(w) = &self.way_out {
            config.push(("port0.allow", build::text(IPV6_ONLY)));
            config.push(("port1.allow", build::text(IPV6_ONLY)));
            config.push(("port2.ipv4", build::text(&format!("{}/32", w.address))));
            config.push(("port3.ipv4", build::text(&format!("{}/30", w.transit))));
            config.push(("port3.uplink", build::text("component")));
            if let Some(inside) = w.loopback {
                config.push(("uplink.host-loopback", build::text(&inside.to_string())));
            }
            if let Some(named) = w.stun_address {
                config.push(("uplink.stun-address", build::text(&named.to_string())));
            }
            if !w.forwards.is_empty() {
                // The uplink checks at its start that the router reaches each: so these routes,
                // which every table keeps, are in the config too.
                let routes: Vec<String> =
                    w.forwarded().map(|to| format!("{to}/32 port 2")).collect();
                let forwards: Vec<String> = w
                    .forwards
                    .iter()
                    .map(|(listen, to)| format!("tcp {listen} to {to}"))
                    .collect();
                config.push(("routes", build::text(&routes.join(","))));
                config.push(("uplink.forwards", build::text(&forwards.join(","))));
                config.push((
                    "uplink.max-forwarded",
                    build::text(&MAX_FORWARDED.to_string()),
                ));
            }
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
    /// route of the wiring if it has one (with [`Wiring::ipv4_gateway_to`], its route there
    /// instead); the way out's default route and its devices; the node's routes; the node's
    /// system address on the system port, if both are there; `tunnels`, each `(destination,
    /// tunnel)` over a tunnel of the router (the routes the tunnels were added with); and the
    /// router's own routes over tunnels. An empty table removes every static route.
    pub fn routes_command(
        &self,
        router: &Router,
        tunnels: &[(Prefix, String)],
    ) -> (&'static str, String) {
        let mut items: Vec<String> = Vec::new();
        match (self.ipv4_gateway, self.ipv4_gateway_to) {
            (Some(gateway), None) => items.push(format!("default via {gateway}")),
            (Some(gateway), Some((to, length))) => {
                items.push(format!("{to}/{length} via {gateway}"));
            }
            (None, _) => {}
        }
        if let Some(w) = &self.way_out {
            items.push(format!("default via {}", w.uplink()));
            for device in w.devices.iter().copied().chain(w.forwarded()) {
                items.push(format!("{device}/32 port 2"));
            }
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

/// The most egress rules a way out declares: the uplink's own bound.
const MAX_RULES: usize = 256;

/// The way out from the keys `way-out.*`, taken out of `keys`; `None` without `way-out.address`.
fn way_out(keys: &mut BTreeMap<String, String>) -> Result<Option<WayOut>, String> {
    let v4 = |key: &str, text: &str| -> Result<Ipv4Addr, String> {
        text.trim()
            .parse::<Ipv4Addr>()
            .ok()
            .filter(|a| !a.is_unspecified() && !a.is_multicast() && !a.is_broadcast())
            .ok_or_else(|| format!("config {PREFIX}{key}={text:?}: expected an IPv4 address"))
    };
    let address = keys.remove("way-out.address");
    let devices = keys.remove("way-out.devices");
    let allow = keys.remove("way-out.allow");
    let loopback = keys.remove("way-out.loopback");
    let stun_address = keys.remove("way-out.stun-address");
    let transit = keys.remove("way-out.transit");
    let forwards = keys.remove("way-out.forwards");
    let Some(address) = address else {
        return match (devices, allow, loopback, stun_address, transit, forwards) {
            (None, None, None, None, None, None) => Ok(None),
            _ => Err(format!(
                "config {PREFIX}way-out.*: set without `way-out.address`"
            )),
        };
    };
    let address = v4("way-out.address", &address)?;
    let devices = devices
        .iter()
        .flat_map(|d| d.split(','))
        .filter(|d| !d.trim().is_empty())
        .map(|d| v4("way-out.devices", d))
        .collect::<Result<Vec<_>, _>>()?;
    let allow: Vec<String> = allow
        .iter()
        .flat_map(|a| a.split(','))
        .map(|r| r.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|r| !r.is_empty())
        .collect();
    if allow.len() > MAX_RULES {
        return Err(format!(
            "config {PREFIX}way-out.allow: at most {MAX_RULES} rules"
        ));
    }
    if let Some(r) = allow
        .iter()
        .find(|r| !r.bytes().all(|b| b.is_ascii_graphic() || b == b' '))
    {
        return Err(format!("config {PREFIX}way-out.allow: {r:?} is not a rule"));
    }
    let loopback = loopback.map(|l| v4("way-out.loopback", &l)).transpose()?;
    let stun_address = stun_address
        .map(|s| v4("way-out.stun-address", &s))
        .transpose()?;
    let transit = match transit {
        None => TRANSIT,
        Some(t) => {
            let t = v4("way-out.transit", &t)?;
            if u32::from(t) % 4 != 1 {
                return Err(format!(
                    "config {PREFIX}way-out.transit={t}: the first address of a /30"
                ));
            }
            t
        }
    };
    let forwards = forwards
        .iter()
        .flat_map(|f| f.split(','))
        .filter(|f| !f.trim().is_empty())
        .map(|f| {
            forward(f).ok_or_else(|| {
                format!(
                    "config {PREFIX}way-out.forwards: {f:?}: expected `tcp <host address>:<port> to <address on the system segment>:<port>`"
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(WayOut {
        address,
        devices,
        allow,
        loopback,
        stun_address,
        transit,
        forwards,
    }))
}

/// One way in: `tcp <listen> to <inside>`, inside in the IPv4 link-local range, a port each (the
/// listener's may be 0: the host's pick).
fn forward(text: &str) -> Option<(SocketAddr, SocketAddrV4)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let ["tcp", listen, "to", to] = words[..] else {
        return None;
    };
    let to: SocketAddrV4 = to.parse().ok()?;
    (to.ip().is_link_local() && to.port() != 0).then_some((listen.parse().ok()?, to))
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

/// A device of the box's own from its declaration: `<device name> <catalog name> <key>=<value>
/// ...`. Unlike an image's, its settings may set any key: they are the embedder's.
fn system_device(key: &str, value: &str) -> Result<SystemDevice, String> {
    let mut words = value.split(' ').filter(|w| !w.is_empty());
    let shape =
        || format!("config {PREFIX}{key}: expected `<device> <catalog name> <key>=<value> ...`");
    let device = words.next().ok_or_else(shape)?.to_owned();
    let component = words.next().ok_or_else(shape)?.to_owned();
    if device.contains(':') || component.contains('=') {
        return Err(shape());
    }
    let mut config = Vec::new();
    let mut cables = BTreeMap::new();
    let mut disks: Vec<String> = Vec::new();
    for word in words {
        let (k, v) = word
            .split_once('=')
            .filter(|(k, _)| !k.is_empty())
            .ok_or_else(|| format!("config {PREFIX}{key}: {word:?} is not <key>=<value>"))?;
        let v = unescape(v).ok_or_else(|| format!("config {PREFIX}{key}: {word:?}: a bad %XX"))?;
        let Some(fabric) = k.strip_prefix('@') else {
            config.push((k.to_owned(), v));
            continue;
        };
        if fabric == "disk" {
            if v.is_empty() || disks.contains(&v) {
                return Err(format!(
                    "config {PREFIX}{key}: {word:?}: a disk's name, once"
                ));
            }
            disks.push(v);
            continue;
        }
        let port: u32 = fabric
            .parse()
            .ok()
            .filter(|p: &u32| p.to_string() == fabric)
            .ok_or_else(|| format!("config {PREFIX}{key}: {word:?}: `@<port>` or `@disk`"))?;
        if v.is_empty() || v.starts_with(':') || cables.insert(port, v).is_some() {
            return Err(format!(
                "config {PREFIX}{key}: {word:?}: one cable a port, to a device"
            ));
        }
    }
    Ok(SystemDevice {
        device,
        component,
        config,
        cables,
        disks,
    })
}

/// `text` with each `%XX` made the byte `XX`; `None` if one is not two hex digits or the bytes
/// are not UTF-8.
fn unescape(text: &str) -> Option<String> {
    if !text.contains('%') {
        return Some(text.to_owned());
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'%' {
            let hex = text.get(i.checked_add(1)?..i.checked_add(3)?)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i = i.checked_add(3)?;
        } else {
            out.push(b);
            i = i.checked_add(1)?;
        }
    }
    String::from_utf8(out).ok()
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
    fn a_way_out_is_an_uplink_port_its_routes_and_rules_by_command() {
        let config = |extra: &[(&str, &str)]| {
            let mut p = pairs(&[
                ("app.bramble-fabric.router", "r0"),
                ("app.bramble-fabric.uplink", "lan"),
                ("app.bramble-fabric.segment", "a0"),
                ("app.bramble-fabric.system", "s0"),
                ("app.bramble-fabric.component", "router-uplink"),
            ]);
            p.extend(pairs(extra));
            Wiring::from_config(p)
        };
        let w = config(&[
            ("app.bramble-fabric.way-out.address", "169.254.1.254"),
            (
                "app.bramble-fabric.way-out.devices",
                "169.254.1.2,169.254.1.3",
            ),
            (
                "app.bramble-fabric.way-out.allow",
                "dns from 169.254.1.3/32, tcp  from 169.254.1.3/32",
            ),
        ])
        .unwrap()
        .unwrap();
        let v = decode(&w.spec(&router(0))).unwrap();
        assert_eq!(
            v.get("component").and_then(Value::as_text),
            Some("router-uplink")
        );
        let c = v.get("config").unwrap();
        let get = |k: &str| c.get(k).and_then(Value::as_text);
        assert_eq!(get("ports"), Some("4"));
        assert_eq!(get("port2.ipv4"), Some("169.254.1.254/32"));
        assert_eq!(get("port3.ipv4"), Some(UPLINK_PORT_ADDRESS));
        assert_eq!(get("port3.uplink"), Some("component"));
        assert_eq!(get("port0.allow"), Some(IPV6_ONLY));
        assert_eq!(get("port1.allow"), Some(IPV6_ONLY));
        assert_eq!(get("uplink.allow"), None, "rules go by command");
        assert_eq!(get("uplink.host-loopback"), None);
        // Three cables still: the uplink's port is cabled to nothing.
        let Some(Value::Array(cables)) = v.get("wire") else {
            panic!("no cables")
        };
        assert_eq!(cables.len(), 3);
        assert_eq!(
            w.routes_command(&router(0), &[]).1,
            "default via 10.255.255.2,169.254.1.2/32 port 2,169.254.1.3/32 port 2"
        );
        assert_eq!(
            w.uplink_commands(),
            [
                ("uplink-allow-add", "dns from 169.254.1.3/32".to_owned()),
                ("uplink-allow-add", "tcp from 169.254.1.3/32".to_owned()),
            ]
        );
        let lo = config(&[
            ("app.bramble-fabric.way-out.address", "169.254.1.254"),
            ("app.bramble-fabric.way-out.loopback", "198.51.100.1"),
        ])
        .unwrap()
        .unwrap();
        let v = decode(&lo.spec(&router(0))).unwrap();
        let c = v.get("config").unwrap();
        assert_eq!(
            c.get("uplink.host-loopback").and_then(Value::as_text),
            Some("198.51.100.1")
        );
        assert!(lo.uplink_commands().is_empty(), "no rule: nothing goes out");
        // Refused: rules without an address, a way out beside a home router's default route.
        assert!(config(&[("app.bramble-fabric.way-out.allow", "tcp")]).is_err());
        assert!(
            config(&[
                ("app.bramble-fabric.way-out.address", "169.254.1.254"),
                ("app.bramble-fabric.ipv4", "10.0.0.201/24"),
                ("app.bramble-fabric.ipv4-gateway", "10.0.0.254"),
            ])
            .is_err()
        );
        assert!(config(&[("app.bramble-fabric.way-out.address", "nowhere")]).is_err());
        // A way in from the machine's loopback (decision 0092): the uplink's listener, and the
        // address it leads to routed from the start and in every table.
        let open = config(&[
            ("app.bramble-fabric.way-out.address", "169.254.1.254"),
            (
                "app.bramble-fabric.way-out.forwards",
                "tcp 127.0.0.1:47080 to 169.254.1.1:81,tcp [::1]:47080 to 169.254.1.1:81",
            ),
        ])
        .unwrap()
        .unwrap();
        let spec = decode(&open.spec(&router(0))).unwrap();
        let c = spec.get("config").unwrap();
        let get = |k: &str| c.get(k).and_then(Value::as_text);
        assert_eq!(
            get("uplink.forwards"),
            Some("tcp 127.0.0.1:47080 to 169.254.1.1:81,tcp [::1]:47080 to 169.254.1.1:81")
        );
        assert_eq!(get("uplink.max-forwarded"), Some("64"));
        assert_eq!(get("routes"), Some("169.254.1.1/32 port 2"));
        assert_eq!(
            open.routes_command(&router(0), &[]).1,
            "default via 10.255.255.2,169.254.1.1/32 port 2"
        );
        for bad in [
            "udp 127.0.0.1:1 to 169.254.1.1:81",
            "tcp 127.0.0.1:1 to 10.0.0.1:81",
            "tcp 127.0.0.1:1",
        ] {
            assert!(
                config(&[
                    ("app.bramble-fabric.way-out.address", "169.254.1.254"),
                    ("app.bramble-fabric.way-out.forwards", bad),
                ])
                .is_err(),
                "{bad}"
            );
        }
        // A transit of its own (decision 0089): port 3 and the default route move with it.
        let moved = config(&[
            ("app.bramble-fabric.way-out.address", "169.254.1.254"),
            ("app.bramble-fabric.way-out.transit", "192.0.2.253"),
        ])
        .unwrap()
        .unwrap();
        let v = decode(&moved.spec(&router(0))).unwrap();
        let c = v.get("config").unwrap();
        assert_eq!(
            c.get("port3.ipv4").and_then(Value::as_text),
            Some("192.0.2.253/30")
        );
        assert_eq!(
            moved.routes_command(&router(0), &[]).1,
            "default via 192.0.2.254"
        );
        for bad in ["192.0.2.252", "192.0.2.254", "nowhere"] {
            assert!(
                config(&[
                    ("app.bramble-fabric.way-out.address", "169.254.1.254"),
                    ("app.bramble-fabric.way-out.transit", bad),
                ])
                .is_err(),
                "{bad}"
            );
        }
        assert!(config(&[("app.bramble-fabric.way-out.transit", "192.0.2.253")]).is_err());
        // No way out: the spec is the plain router's, as before.
        assert_eq!(wiring().uplink_commands(), Vec::new());
    }

    #[test]
    fn beside_a_way_out_a_home_router_carries_only_its_prefix() {
        let config = |extra: &[(&str, &str)]| {
            let mut p = pairs(&[
                ("app.bramble-fabric.router", "r0"),
                ("app.bramble-fabric.uplink", "lan"),
                ("app.bramble-fabric.segment", "a0"),
                ("app.bramble-fabric.system", "s0"),
                ("app.bramble-fabric.ipv4", "10.0.0.201/24"),
                ("app.bramble-fabric.ipv4-gateway", "10.0.0.254"),
            ]);
            p.extend(pairs(extra));
            Wiring::from_config(p)
        };
        let both = config(&[
            ("app.bramble-fabric.ipv4-gateway-to", "198.18.0.0/15"),
            ("app.bramble-fabric.way-out.address", "169.254.1.254"),
            ("app.bramble-fabric.way-out.devices", "169.254.1.2"),
            ("app.bramble-fabric.way-out.stun-address", "198.51.100.1"),
            ("app.bramble-fabric.way-out.loopback", "198.51.100.1"),
        ])
        .unwrap()
        .unwrap();
        // The host's loopback is outside the prefix: the default route, the uplink's, takes it.
        assert_eq!(
            both.routes_command(&router(0), &[]).1,
            "198.18.0.0/15 via 10.0.0.254,default via 10.255.255.2,169.254.1.2/32 port 2"
        );
        let c = decode(&both.spec(&router(0))).unwrap();
        let c = c.get("config").unwrap();
        assert_eq!(
            c.get("port0.ipv4").and_then(Value::as_text),
            Some("10.0.0.201/24")
        );
        assert_eq!(
            c.get("uplink.stun-address").and_then(Value::as_text),
            Some("198.51.100.1")
        );
        // Without devices, the two routes alone.
        let plain = config(&[
            ("app.bramble-fabric.ipv4-gateway-to", "198.18.0.0/15"),
            ("app.bramble-fabric.way-out.address", "169.254.1.254"),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(
            plain.routes_command(&router(0), &[]).1,
            "198.18.0.0/15 via 10.0.0.254,default via 10.255.255.2"
        );
        // Without a way out the prefix alone is the gateway's.
        let alone = config(&[("app.bramble-fabric.ipv4-gateway-to", "198.18.0.0/15")])
            .unwrap()
            .unwrap();
        assert_eq!(
            alone.routes_command(&router(0), &[]).1,
            "198.18.0.0/15 via 10.0.0.254"
        );
        // Refused: host bits set, no length, not a prefix.
        for bad in ["198.18.0.1/15", "198.18.0.0", "nowhere/8", "10.0.0.0/33"] {
            assert!(
                config(&[("app.bramble-fabric.ipv4-gateway-to", bad)]).is_err(),
                "{bad}"
            );
        }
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
        // An image reference (decision 0070): the component as named, the environment only.
        let reference = format!("sha256:{}", "ab".repeat(32));
        let v = decode(&w.replica_spec(&replica(&reference)).unwrap()).unwrap();
        assert_eq!(
            v.get("component").and_then(Value::as_text),
            Some(reference.as_str())
        );
        let config = v.get("config").unwrap();
        let get = |k: &str| config.get(k).and_then(Value::as_text);
        assert_eq!(get("app.http-server.version"), Some("9"));
        assert_eq!(get("app.http-server.listen"), None, "no catalog settings");
        assert_eq!(get("ipv6"), Some("fd44:4174:2d57:3046:d057:82f5:1:5/96"));
        let mut r = replica(&reference);
        r.env = vec![("mac".to_owned(), "02:00:00:00:00:01".to_owned())];
        assert!(w.replica_spec(&r).unwrap_err().contains("mac"));
        assert!(is_reference(PROBE_DIGEST));
        assert_eq!(PROBE_DIGEST.len(), 71);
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
    fn a_device_of_the_box_is_the_embedders_on_the_system_segment() {
        let base = [
            ("app.bramble-fabric.router", "r0"),
            ("app.bramble-fabric.uplink", "lan0"),
            ("app.bramble-fabric.segment", "a0"),
        ];
        let mut with = base.to_vec();
        with.push(("app.bramble-fabric.system", "s0"));
        with.push((
            "app.bramble-fabric.device.edge",
            "x0 bramble-http-edge mac=02:00:00:03:01:03 ipv4=169.254.1.3/24 app.bramble-http-edge.listen=0.0.0.0:3128",
        ));
        let w = Wiring::from_config(pairs(&with)).unwrap().unwrap();
        let (device, spec) = w.device_spec("edge").unwrap();
        assert_eq!(device, "x0");
        let v = decode(&spec).expect("deterministic CBOR");
        assert_eq!(
            v.get("component").and_then(Value::as_text),
            Some("bramble-http-edge")
        );
        let config = v.get("config").unwrap();
        let get = |k: &str| config.get(k).and_then(Value::as_text);
        assert_eq!(get("ipv4"), Some("169.254.1.3/24"));
        assert_eq!(get("mac"), Some("02:00:00:03:01:03"));
        assert_eq!(get("app.bramble-http-edge.listen"), Some("0.0.0.0:3128"));
        let Some(Value::Array(cables)) = v.get("wire") else {
            panic!("a cable");
        };
        assert_eq!(cables[0].get("to").and_then(Value::as_text), Some("s0"));
        assert!(w.device_spec("meeting").unwrap_err().contains("no device"));
        // A device needs the system segment, and a declaration of its shape.
        let mut without = base.to_vec();
        without.push(("app.bramble-fabric.device.edge", "x0 bramble-http-edge"));
        assert!(Wiring::from_config(pairs(&without)).is_err());
        let mut bad = with.clone();
        bad.push(("app.bramble-fabric.device.Edge", "x0 c"));
        assert!(Wiring::from_config(pairs(&bad)).is_err());
        let mut short = base.to_vec();
        short.push(("app.bramble-fabric.system", "s0"));
        short.push(("app.bramble-fabric.device.edge", "x0"));
        assert!(Wiring::from_config(pairs(&short)).is_err());
    }

    #[test]
    fn a_device_declares_its_cables_and_disks_and_escapes_its_spaces() {
        let config = [
            ("app.bramble-fabric.router", "r0"),
            ("app.bramble-fabric.uplink", "lan0"),
            ("app.bramble-fabric.segment", "a0"),
            ("app.bramble-fabric.system", "s0"),
            (
                "app.bramble-fabric.device.meeting",
                "m0 bramble-meeting mac=02:00:00:03:01:02 @disk=meeting",
            ),
            (
                "app.bramble-fabric.device.home",
                "h0 router ports=2 nat.forwards=udp%206081%20to%2010.0.0.201:6081%20port%201 \
                 @1=m0:1 @0=lan0",
            ),
        ];
        let w = Wiring::from_config(pairs(&config)).unwrap().unwrap();
        let (device, spec) = w.device_spec("meeting").unwrap();
        assert_eq!(device, "m0");
        let v = decode(&spec).unwrap();
        let Some(Value::Array(disks)) = v.get("disk.specs") else {
            panic!("its disk");
        };
        assert_eq!(
            disks[0].get("name").and_then(Value::as_text),
            Some("meeting")
        );
        let Some(Value::Array(cables)) = v.get("wire") else {
            panic!("its cable");
        };
        assert_eq!(cables.len(), 1);
        assert_eq!(cables[0].get("to").and_then(Value::as_text), Some("s0"));
        assert!(v.get("config").unwrap().get("@disk").is_none());

        let (device, spec) = w.device_spec("home").unwrap();
        assert_eq!(device, "h0");
        let v = decode(&spec).unwrap();
        assert!(v.get("disk.specs").is_none());
        assert_eq!(
            v.get("config")
                .and_then(|c| c.get("nat.forwards"))
                .and_then(Value::as_text),
            Some("udp 6081 to 10.0.0.201:6081 port 1")
        );
        let Some(Value::Array(cables)) = v.get("wire") else {
            panic!("its cables");
        };
        let ends: Vec<(u64, &str)> = cables
            .iter()
            .map(|c| {
                (
                    c.get("port").and_then(Value::as_uint).unwrap(),
                    c.get("to").and_then(Value::as_text).unwrap(),
                )
            })
            .collect();
        assert_eq!(ends, [(0, "lan0"), (1, "m0:1")]);

        // What is refused: a port twice, a port that is not a number, a cable to nothing, a
        // disk twice, a bad escape.
        for bad in [
            "h0 router @1=a @1=b",
            "h0 router @01=a",
            "h0 router @x=a",
            "h0 router @1=",
            "h0 router @1=:2",
            "m0 c @disk=d @disk=d",
            "m0 c @disk=",
            "m0 c a=%2",
            "m0 c a=%zz",
            "m0 c a=%ff",
        ] {
            let mut with = config[..4].to_vec();
            with.push(("app.bramble-fabric.device.home", bad));
            assert!(Wiring::from_config(pairs(&with)).is_err(), "{bad}");
        }
    }

    proptest::proptest! {
        #[test]
        fn an_escaped_value_comes_back_whole(text in "\\PC{0,40}") {
            let mut escaped = String::new();
            for b in text.bytes() {
                if b == b' ' || b == b'%' || !b.is_ascii() {
                    escaped.push_str(&format!("%{b:02X}"));
                } else {
                    escaped.push(char::from(b));
                }
            }
            proptest::prop_assert_eq!(unescape(&escaped), Some(text));
        }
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
