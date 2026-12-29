//! What a Bramble box is made of on every host: its devices, their names and cables, and the
//! config each part gets from the box's number and its place on its LAN (decision 0057).
//!
//! ```text
//!            the box's LAN (a site's switch; on `brambled`, the box's own switch)
//!   ───────────┬──────────────────────────────┬──────────────────────────── ...
//!              │ port 0                       │ port 0 (made by the node, through bramble-fabric)
//!   node n<i> ─┤ <lan>.<h>, fd00:1a::<h>       router r<i>  fd00:1a::1:<h> (transit)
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
//! - its **index** `i` (from 0): its devices' names (`n<i>`, `a<i>`, `s<i>`, `r<i>`, `f<i>`, `x<i>`,
//!   `m<i>`, `h<i>`, `i<i>`)
//!   and the low byte `i + 1` of its MACs and its system address, unique among every box that
//!   can share a LAN or the system network;
//! - its **host number** `h` (from 1) on its LAN: its node at `<lan>.<h>` and `fd00:1a::<h>`,
//!   its router's transit address `fd00:1a::1:<h>`. Two sites' LANs use the same ranges: the
//!   place's [`Inner`] ranges, `10.0.0.0/24` in the scenarios and the page, `203.0.113.0/24` on a
//!   native host, whose boxes' peers are machines of a home (decision 0089).
//!
//! On `brambled` both come from `--box N`: index `N - 1`, host `N`, every box on one LAN.

#![no_std]
#![deny(unsafe_code)]

extern crate alloc;

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::fmt;

/// The ports of a box's app segment: its router's and its replicas'.
pub const SEGMENT_PORTS: u32 = 16;

/// The ports of a box's system segment: the node's system interface, its router's system port,
/// and the box's own devices (decision 0067: the HTTP edge device, the meeting device), with
/// room to spare.
pub const SYSTEM_PORTS: u32 = 8;

/// The system segment's own IPv4 range (decision 0067): link-local (RFC 3927), which no router
/// forwards and the box's router does not carry, but for the machine's own browser to
/// [`BROWSER_PORT`] ([`Uplink::browser`]), so that only the box's own devices on the segment
/// reach what else listens there.
pub const SEGMENT_RANGE: &str = "169.254.1.0/24";

/// The node's address on its system segment, in [`SEGMENT_RANGE`]: where the layer 7 router's
/// out side listens.
pub const NODE_ON_SEGMENT: &str = "169.254.1.1";

/// The meeting device's address on the system segment.
pub const MEETING_ON_SEGMENT: &str = "169.254.1.2";

/// The HTTP edge device's address on the system segment.
pub const EDGE_ON_SEGMENT: &str = "169.254.1.3";

/// The sign-in device's address on the system segment (decision 0091).
pub const SIGN_IN_ON_SEGMENT: &str = "169.254.1.5";

/// The port the sign-in device takes its two callers on: the edge, for a lease, and the node, for
/// a sign-in.
pub const SIGN_IN_PORT: u16 = 8080;

/// The workbench's address on the system segment (decision 0096).
pub const WORKBENCH_ON_SEGMENT: &str = "169.254.1.6";

/// The workbench's IPv6 link-local address on the system segment: said, not derived from its MAC,
/// so that its node knows every address it can come from.
pub const WORKBENCH_LINK_LOCAL: &str = "fe80::6";

/// The port the workbench serves its page on, to its node alone.
pub const WORKBENCH_PORT: u16 = 80;

/// The workbench's catalog name: the component its owner names (`brambled --workbench`), which
/// is no file of the components directory.
pub const WORKBENCH: &str = "workbench";

/// The most devices a box holds beside its workbench ([`Beside`]).
pub const MAX_BESIDE: usize = 8;

/// The last byte of the first of their addresses on the system segment, 169.254.1.16, and of its
/// MAC and link-local address; the next has the next.
const BESIDE_FIRST: u8 = 16;

/// The port of the layer 7 router's out side, and of the HTTP edge device: the forward proxy's
/// customary port.
pub const OUT_PORT: u16 = 3128;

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

/// The IPv4 ranges a box routes as its own, inside it (decision 0089): its LAN, a `/24` where its
/// node is `<lan>.<h>`, its router `<lan>.<200 + h>` and its home router `<lan>.254`; and its
/// router's transit to its uplink, a `/30` whose first address is the router's and second the
/// uplink's. A datagram to an address in either never leaves the box, so where a box's peers are
/// real machines (a host on a home's network, on a phone), neither may be a range a home uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inner {
    /// The LAN's first three octets.
    pub lan: [u8; 3],
    /// The router's address on its uplink's port: the first of the transit `/30`.
    pub transit: [u8; 4],
}

impl Inner {
    /// Where one host makes every box of a mesh on networks of its own (the scenarios, the page):
    /// `10.0.0.0/24` and the uplink at `10.255.255.2` ([`UPLINK_ADDRESS`]), as ever.
    pub const SHARED: Inner = Inner {
        lan: [10, 0, 0],
        transit: [10, 255, 255, 1],
    };
    /// Where a box's peers are machines of a home (`brambled`, the phone): `203.0.113.0/24` and
    /// the uplink at `192.0.2.254`, ranges for documentation (RFC 5737) that no machine has, apart
    /// from [`HOST_LOOPBACK`] and the home routers' [`SHARED_INTERNET`].
    pub const NATIVE: Inner = Inner {
        lan: [203, 0, 113],
        transit: [192, 0, 2, 253],
    };

    /// The address of host `h` on the LAN.
    pub fn host(&self, h: u16) -> String {
        let [a, b, c] = self.lan;
        format!("{a}.{b}.{c}.{h}")
    }

    /// The home router's address on the LAN: the box router's IPv4 gateway.
    pub fn home_router(&self) -> String {
        self.host(254)
    }

    /// The uplink's address: the next hop of the router's IPv4 default route, the name service
    /// and the STUN server of the box's devices.
    pub fn uplink(&self) -> String {
        let [a, b, c, d] = self.transit;
        format!("{a}.{b}.{c}.{}", d.wrapping_add(1))
    }

    /// The router's address on its uplink's port.
    pub fn router_transit(&self) -> String {
        let [a, b, c, d] = self.transit;
        format!("{a}.{b}.{c}.{d}")
    }
}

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
    /// The port of `lan` its home router takes when the node starts one ([`Meet`]); `None`: the
    /// first one free when the home router is made. A host that names `router_port` names this
    /// too: the node starts the home router at its boot, before it makes its router, so a home
    /// router left to the first free port takes the router's (decision 0067, section 11.9).
    pub home_port: Option<u32>,
    /// The one-way latency of every cable the box's fabric makes, in ns.
    pub latency: u64,
    /// The drawn part of its system address (decision 0058): three groups after the system prefix,
    /// each from `1000` to `ffff`, then `1:<index + 1>` ([`drawn_system_address`]), so that the
    /// boxes of one mesh at many places have addresses of their own. `None`: `::<index + 1>`
    /// ([`system_address`]), which holds only where one host makes all of a mesh's boxes.
    pub drawn: Option<[u16; 3]>,
    /// The IPv4 ranges it routes as its own inside ([`Inner`]): [`Inner::SHARED`] where one host
    /// makes every box on networks of its own, [`Inner::NATIVE`] where its peers are a home's
    /// machines (decision 0089).
    pub inner: Inner,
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
    /// It states in its facts that it is short of power (decision 0031): placement takes it after the
    /// boxes that state nothing.
    pub low_power: bool,
    /// The name it gives itself for people, a `bramble_name::Name`'s text, which its node checks
    /// (decision 0093). `None`: the one its facts already hold.
    pub name: Option<String>,
    /// How it is reached from other sites (decision 0019).
    pub reach: Reach,
    /// It says itself on its LAN by mDNS and hears the other boxes (decision 0054).
    pub discovery: bool,
    /// Addresses its node dials (`10.0.0.<m>:7000`), in order.
    pub peers: Vec<String>,
    /// Its layer 7 way out (decision 0067): the out side on the system segment, and what it may
    /// carry and through what.
    pub out: Option<WayOut>,
    /// Its layer 4 way out (decision 0067, section 12.2a): its router is wasmnet's
    /// `router-uplink`, whose uplink carries flows to the host's own sockets. Only a host that
    /// grants the router its sockets gives a box one (`brambled --way-out`).
    pub uplink: Option<Uplink>,
    /// It meets for its place: its node starts the place's meeting device and home router.
    pub meet: Option<Meet>,
}

/// A box's layer 4 way out: its router's uplink (decision 0067, section 12.2a).
///
/// The router takes [`ROUTER_ON_SEGMENT`] on the system segment, as a `/32`, and routes only the
/// meeting device and the HTTP edge device there, so the node's own address on the segment is
/// routed only for the machine's browser ([`Uplink::browser`]); the router's LAN and app ports forward IPv6 only. The uplink's egress rules are
/// [`UPLINK_RULES`] and nothing more: the edge device may ask the uplink's name service and open
/// TCP, the meeting device may send UDP. The edge device, when the box has one, takes the router
/// as its IPv4 gateway and the uplink as its name service; so does the meeting device, for its
/// UDP. Beside a home router (a box that meets) the uplink stays the default route, and the home
/// router carries only the key's shared Internet ([`SHARED_INTERNET`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Uplink {
    /// The host lets the box reach services on its own machine: flows to [`HOST_LOOPBACK`] go to
    /// the host's `127.0.0.1` (the host's grant must allow the loopback too).
    pub host_loopback: bool,
    /// The box's peers on this machine reach it at the loopback: the host grants the loopback and
    /// none of the machine's own networks (a LAN), whose address the uplink would otherwise name
    /// and the grant would refuse (decision 0067, section 11.13). The uplink's STUN answers then
    /// name [`HOST_LOOPBACK`], which the meeting device's peers offer as `127.0.0.1`. Needs
    /// `host_loopback`.
    pub peers_at_loopback: bool,
    /// A STUN server the meeting device asks besides the uplink (`brambled --stun`, decision
    /// 0067, section 11.10), through the uplink as an ordinary UDP flow: the address it sees is
    /// the one the home's router gives the uplink's host socket, where the box's peers reach it.
    /// A server by name is looked up through the uplink's name service, and only then is the
    /// meeting device given the name service ([`MEETING_NAMES_RULE`]). One on the machine's
    /// loopback needs `host_loopback`.
    pub stun: Option<Stun>,
    /// The port of the machine's loopback, `127.0.0.1` and `::1`, that leads to the box's layer 7
    /// router, for the machine's own browser (decision 0092; `brambled --localhost`). Not 0: each of
    /// the two addresses would be given a port of its own. The host's grant must let the router
    /// listen at both. Needs `apps`.
    pub browser: Option<u16>,
}

/// A STUN server of a box (decision 0067, section 11.10): an IPv4 address and a port, or a name
/// and a port. IPv4 only: the meeting device's peers are IPv4.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stun {
    /// At an address as the machine names it; the machine's loopback (`127.0.0.1`) is reached at
    /// [`HOST_LOOPBACK`] from inside.
    At(core::net::SocketAddrV4),
    /// A name (letters, digits, `-` and `.`), and a port.
    Named(String, u16),
}

impl Stun {
    /// `<IPv4 address>:<port>` or `<name>:<port>`, the port not 0, optionally as a STUN URL
    /// (`stun:` before it, as the page's settings write it); anything else is `None`.
    pub fn parse(text: &str) -> Option<Stun> {
        let text = text.strip_prefix("stun:").unwrap_or(text);
        let (host, port) = text.rsplit_once(':')?;
        let port: u16 = port.parse().ok().filter(|p| *p != 0)?;
        if let Ok(ip) = host.parse::<core::net::Ipv4Addr>() {
            return Some(Stun::At(core::net::SocketAddrV4::new(ip, port)));
        }
        let named = !host.is_empty()
            && host.len() <= 253
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
            && host.bytes().any(|b| b.is_ascii_alphabetic());
        named.then(|| Stun::Named(host.to_owned(), port))
    }

    /// The server as the meeting device names it, from inside the box.
    fn inside(&self) -> String {
        match self {
            Stun::At(a) if a.ip().is_loopback() => format!("{HOST_LOOPBACK}:{}", a.port()),
            other => other.to_string(),
        }
    }
}

impl fmt::Display for Stun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Stun::At(a) => write!(f, "{a}"),
            Stun::Named(name, port) => write!(f, "{name}:{port}"),
        }
    }
}

/// The uplink's egress rule a box writes when its STUN server is a name: the meeting device may
/// ask the uplink's name service (and nothing more than [`UPLINK_RULES`] otherwise).
pub const MEETING_NAMES_RULE: &str = "dns from 169.254.1.2/32";

/// The uplink's egress rule a box with a workbench writes (decision 0096): it looks names up
/// itself, for its connections are asked about by address.
pub const WORKBENCH_NAMES_RULE: &str = "dns from 169.254.1.6/32";

/// The UDP port of the uplink's STUN answers, at [`Inner::uplink`]: the meeting device's STUN
/// server on a box with an uplink.
pub const UPLINK_STUN_PORT: u16 = 3478;

/// The port of the layer 7 router's listener, at [`NODE_ON_SEGMENT`], that [`Uplink::browser`] leads
/// to: apart from the LAN's ([`INGRESS_PORT`]), so that the node knows which a visitor came through.
pub const BROWSER_PORT: u16 = 81;

/// The router's address on the system segment when the box has an [`Uplink`]: the IPv4 gateway of
/// the box's own devices there.
pub const ROUTER_ON_SEGMENT: &str = "169.254.1.254";

/// The uplink's address in [`Inner::SHARED`] (wasmnet's `router-uplink` behind router port 3,
/// `10.255.255.1/30`): the next hop of the router's IPv4 default route, and the name service of
/// the box's devices. A place's own is [`Inner::uplink`].
pub const UPLINK_ADDRESS: &str = "10.255.255.2";

/// The inside address that stands for the host's own loopback, when the host lets the box reach
/// it ([`Uplink::host_loopback`]): from a documentation range (TEST-NET-2, RFC 5737), which is
/// routed nowhere, and outside the key's shared Internet ([`SHARED_INTERNET`]), so that the router
/// reaches it by its default route, the uplink's, and no place's outer address can be it
/// (decision 0067, section 11.9).
pub const HOST_LOOPBACK: &str = "198.51.100.1";

/// The uplink's egress rules (wasmnet's syntax), the only ones a box writes: the HTTP edge
/// device asks names and opens TCP; the meeting device sends UDP (its peers and STUN).
pub const UPLINK_RULES: [&str; 3] = [
    "dns from 169.254.1.3/32",
    "tcp from 169.254.1.3/32",
    "udp from 169.254.1.2/32",
];

/// A box's layer 7 way out (decision 0067, section 13.4): the node's out side listens on
/// [`NODE_ON_SEGMENT`]:[`OUT_PORT`] for the box's own devices.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WayOut {
    /// The box's HTTP edge device, `x<i>` at [`EDGE_ON_SEGMENT`]: its catalog name and its
    /// settings beyond its address, MAC and listening address. `None`: the box has no way out,
    /// and its node answers every allowed request `502`.
    pub edge: Option<(String, Vec<(String, String)>)>,
    /// The meeting device's relay, its base URL (`https://relay.example`): the out side's one
    /// rule, the meeting device at [`MEETING_ON_SEGMENT`] to that relay. `None`: no rule.
    pub relay: Option<String>,
    /// The owner's out rules (decisions 0074, 0075 and 0078), each the whole text of one, in the
    /// lowest version that can say it (`out-rule 1 ...`, `out-rule 2 ...` with a wait or a body,
    /// `out-rule 3 ...` with a lease), held to after the relay's, in this order: the node's
    /// `out-rule.<n>`.
    pub rules: Vec<String>,
    /// The host keeps the box's secrets and leases (decisions 0074 and 0078): the edge device
    /// declares the disks [`SECRETS_DISK`] and [`LEASES_DISK`] and serves the node alone
    /// ([`NODE_ON_SEGMENT`]). A tab keeps neither.
    pub keeps_secrets: bool,
    /// The box's sign-in device, if its owner asked for one (`brambled --sign-in`).
    pub sign_in: Option<SignIn>,
    /// The box's workbench, if its owner brought one (`brambled --workbench`).
    pub workbench: Option<Workbench>,
}

/// The box's workbench (decision 0096), `w<i>` at [`WORKBENCH_ON_SEGMENT`]: a device its owner
/// brings to work at, whose component ([`WORKBENCH`]) and files the host serves from the directory
/// the owner names. The node starts it at its boot. It reaches the Internet and nothing of the
/// networks the machine is on, by tunnels that last ([`WORKBENCH_NAMES_RULE`] looks names up); it
/// serves one page, which the machine's own browser opens
/// at `http://workbench.localhost:<port>/`, once it was given what [`Workbench::key`] makes; and it keeps what lasts on its own disk,
/// [`WORKBENCH_DISK`]. Needs a way out with an HTTP edge device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Workbench {
    /// What its page is opened by (decision 0127): 64 hexadecimal digits, which the host keeps for the box's owner alone.
    pub key: String,
    /// An app's box: the app hands out what the key makes, and whoever is refused is sent there and to no command.
    pub of_an_app: bool,
    /// The networks the machine is on, each an address of it and the prefix's length
    /// (`192.168.1.7/24`), if the host knows them: the Internet is what is on none of them.
    pub networks: Option<Vec<String>>,
    /// Its settings beyond its addresses and its way out: `app.bramble-workbench.roots` for roots
    /// it trusts beside its image's, `app.bramble-workbench.zone` for the machine's time zone.
    pub settings: Vec<(String, String)>,
    /// The devices beside it, at most [`MAX_BESIDE`], each with a name of its own.
    pub beside: Vec<Beside>,
    /// The port its owner's browser opens the box's pages at, if it is not the one the uplink listens on (a
    /// port forwarded from another machine): what the workbench is told of its apps' addresses.
    pub opened_at: Option<u16>,
    /// Started shut (decision 0096, section 7): it may connect to nothing until its owner opens it.
    pub shut: bool,
    /// The host makes its code, and that of the devices beside it, ready while the box runs (decision 0119, section 5):
    /// the node starts each when its host types `making <catalog name> ready`, not at its boot.
    pub made_beside: bool,
}

/// A device beside the workbench (decision 0096, section 5), `b<i>-<name>`: a machine its owner
/// brings for the workbench to use, whose component ([`Beside::component`]) and files the host serves
/// from the directory the owner names. Its node starts it at its boot, and connects the workbench to
/// its one port, as the service `beside-<name>` of scope `system`, while the access core says yes. Its
/// cable on the system segment is kept apart from every other but the node's
/// ([`Wiring::system_blocks`]); it has no gateway and no name service, and what it asks its node is
/// asked of the core, which lets it nothing. What lasts of it is on its own disk
/// ([`Beside::disk`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beside {
    /// Its name: lower case letters and `-`, a letter first, at most 24.
    pub name: String,
    /// The port of its service.
    pub port: u16,
}

impl Beside {
    /// Refuses a name or a port no such device may have.
    pub fn check(&self) -> Result<(), Refused> {
        match self.refused() {
            Some(why) => Err(Refused::Beside(self.name.clone(), why)),
            None => Ok(()),
        }
    }

    fn refused(&self) -> Option<&'static str> {
        let name = self.name.as_str();
        if !(1..=24).contains(&name.len())
            || !name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
            || !name.starts_with(|c: char| c.is_ascii_lowercase())
        {
            return Some("its name is 1 to 24 lower case letters and `-`, a letter first");
        }
        (self.port == 0).then_some("its port is 1 to 65535")
    }

    /// Its catalog name, which is no file of the components directory.
    pub fn component(&self) -> String {
        format!("{BESIDE}{}", self.name)
    }

    /// Its own disk, a directory of the box's: what lasts of it; never the node's.
    pub fn disk(&self) -> String {
        format!("{BESIDE}{}", self.name)
    }

    /// Its files, as its owner brought them: read by it and written by nobody; no directory of the
    /// box's; never the node's.
    pub fn files(&self) -> String {
        format!("{BESIDE}{}{BESIDE_FILES}", self.name)
    }
}

/// What the names of the disks and components of the devices beside the workbench begin with
/// ([`Beside::disk`]).
pub const BESIDE: &str = "beside-";

/// What the names of the disks their owner brought end with ([`Beside::files`]).
pub const BESIDE_FILES: &str = ".files";

/// The box's sign-in device (decision 0091), `i<i>` at [`SIGN_IN_ON_SEGMENT`], which the node
/// starts through its fabric once it has read the device's image from the store by its hash, and
/// whose one out rule, a tunnel to [`SignIn::host`], the node writes itself. It keeps its sign-in on
/// its own disk, [`SIGN_IN_DISK`]. Needs a way out with an HTTP edge device that keeps secrets:
/// the edge asks it for the lease.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignIn {
    /// The device's image by reference, `sha256:<hex>`: one object of the store, which the owner
    /// put there.
    pub image: String,
    /// The host and port of its one tunnel, which its owner names (`brambled --sign-in-host`):
    /// none is assumed. The device is told it too (`app.bramble-sign-in.host`).
    pub host: String,
    /// Its settings beyond its addresses, its proxy and its host: `app.bramble-sign-in.roots` for
    /// roots it trusts beside its image's.
    pub settings: Vec<(String, String)>,
}

/// The place's two outsides (decision 0067, section 12.2), which the node that meets starts
/// through its fabric at its boot: its **meeting device** `m<i>` (port 0 at
/// [`MEETING_ON_SEGMENT`] on the system segment, port 1 the place's side of every link) and its
/// **home router** `h<i>` (wasmnet's router: port 0 at `10.0.0.254` on the box's LAN, port 1
/// cabled to the meeting device's port 1 with the place's outer address on the key's shared
/// Internet, translating, [`TUNNEL_PORT`] forwarded to the box's router). Needs a way out with a
/// relay and a home router, and a reach without an outer address of its own: the box is
/// reachable at the home router's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meet {
    /// The meeting image's catalog name (`bramble-meeting`) and its settings beyond its address,
    /// MAC, relay, node and proxy.
    pub image: (String, Vec<(String, String)>),
    /// The place's outer address on the key's shared Internet, in `198.18.0.0/15`, which the
    /// embedder draws: a tab at each start (section 4), a box once ([`Ground`]).
    pub outer: String,
    /// The home router's MAC, drawn likewise.
    pub mac: String,
}

/// The UDP port of every box router's tunnels: what a home router forwards to it.
pub const TUNNEL_PORT: u16 = 6081;

/// The meeting device's own disk, which holds its signaller root; never the node's. Its host
/// fills it ([`MEETING_ROOT_KEY`]).
pub const MEETING_DISK: &str = "meeting";

/// The key of the signaller root's text on [`MEETING_DISK`].
pub const MEETING_ROOT_KEY: &str = "signaller-root";

/// The HTTP edge device's own disk, which holds the box's secrets, a key per secret's name
/// (decision 0074); never the node's.
pub const SECRETS_DISK: &str = "secrets";

/// The sign-in device's own disk, which holds its tool's files (decision 0091, section 5); never
/// the node's.
pub const SIGN_IN_DISK: &str = "sign-in";

/// The workbench's own disk, which holds its home (decision 0096): what lasts of it; never the
/// node's.
pub const WORKBENCH_DISK: &str = "workbench";

/// The workbench's files, as its owner brought them (its root filesystem, its page's parts, its
/// start): read by it and written by nobody; no directory of the box's; never the node's.
pub const WORKBENCH_FILES: &str = "workbench-files";

/// The HTTP edge device's own disk of leases, a key per lease's name, its value the lease's text
/// (decision 0078); never the node's.
pub const LEASES_DISK: &str = "leases";

/// The shared Internet of an owner's places (decision 0058): every outer address of a place
/// that meets is in it.
pub const SHARED_INTERNET: &str = "198.18.0.0/15";

/// The meeting image a host with sockets runs (decision 0067): the meeting with its peer
/// connections linked in (`bramble-peers`, `compositions/bramble-meeting-box.wac`). The page runs
/// `bramble-meeting`, whose peers the browser serves.
pub const MEETING_IMAGE: &str = "bramble-meeting-box";

/// What makes a place that meets another place than any other of its key's (decision 0067,
/// section 11.9): its home router's **outer address** on the key's shared Internet and its
/// **MAC** there, drawn once from the host's random bytes ([`Ground::draw`]) and kept by the host
/// as [`Ground::text`]. A tab's ground is drawn at each start (`web/src/ground.ts`); a box keeps
/// its own, so that its contact and its neighbours' caches stay right across a restart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ground {
    /// The outer address: in [`SHARED_INTERNET`], neither its first nor its last address.
    pub outer: core::net::Ipv4Addr,
    /// The home router's base MAC: locally administered, unicast (`02` first), its last byte 0
    /// (its ports add their number).
    pub mac: [u8; 6],
}

/// The first line of a ground's text: its format and version.
pub const GROUND_HEADER: &str = "bramble-ground 1";

/// Why a ground's text is not one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum GroundError {
    /// Not the three lines of [`Ground::text`], in their order and form.
    Form,
    /// The outer address is not one [`Ground`] allows.
    Outer,
    /// The MAC is not one [`Ground`] allows.
    Mac,
}

impl fmt::Display for GroundError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            GroundError::Form => "not a ground: `bramble-ground 1`, `outer=<address>`, `mac=<MAC>`",
            GroundError::Outer => "an outer address outside 198.18.0.0/15, or one kept apart",
            GroundError::Mac => "a MAC that is not 02:xx:xx:xx:xx:00",
        })
    }
}

impl core::error::Error for GroundError {}

/// The shared Internet's first address and its size.
const SHARED_BASE: u32 = 0xc612_0000;
const SHARED_SIZE: u32 = 1 << 17;

impl Ground {
    /// The ground of eight random bytes: the outer address from the first four (uniform over
    /// the allowed ones but for a bias below 2^-14), the MAC's four middle bytes the last four.
    pub fn draw(random: [u8; 8]) -> Ground {
        let [a, b, c, d, e, f, g, h] = random;
        // The allowed hosts are 1 ..= SIZE - 2: not the first (the network), not the last.
        let n = u32::from_be_bytes([a, b, c, d]) % (SHARED_SIZE - 2) + 1;
        Ground {
            outer: core::net::Ipv4Addr::from(SHARED_BASE + n),
            mac: [0x02, e, f, g, h, 0],
        }
    }

    /// Whether the outer address and the MAC are ones a ground may hold.
    fn check(&self) -> Result<(), GroundError> {
        let n = u32::from(self.outer).wrapping_sub(SHARED_BASE);
        if !(1..SHARED_SIZE - 1).contains(&n) {
            return Err(GroundError::Outer);
        }
        if self.mac[0] != 0x02 || self.mac[5] != 0 {
            return Err(GroundError::Mac);
        }
        Ok(())
    }

    /// The MAC as text, `02:xx:xx:xx:xx:00`.
    pub fn mac_text(&self) -> String {
        let m = self.mac;
        format!(
            "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            m[0], m[1], m[2], m[3], m[4], m[5]
        )
    }

    /// Its text: [`GROUND_HEADER`], `outer=<address>` and `mac=<MAC>`, each line ended by a line
    /// feed. One text per ground.
    pub fn text(&self) -> String {
        format!(
            "{GROUND_HEADER}\nouter={}\nmac={}\n",
            self.outer,
            self.mac_text()
        )
    }

    /// The ground of `text`, which must be [`Ground::text`] of it exactly: anything else is
    /// refused, saying why.
    pub fn from_text(text: &str) -> Result<Ground, GroundError> {
        let mut lines = text.split('\n');
        let (Some(GROUND_HEADER), Some(outer), Some(mac), Some(""), None) = (
            lines.next(),
            lines.next(),
            lines.next(),
            lines.next(),
            lines.next(),
        ) else {
            return Err(GroundError::Form);
        };
        let outer: core::net::Ipv4Addr = outer
            .strip_prefix("outer=")
            .and_then(|o| o.parse().ok())
            .ok_or(GroundError::Outer)?;
        let mac = mac.strip_prefix("mac=").ok_or(GroundError::Form)?;
        let mut bytes = [0u8; 6];
        let mut parts = mac.split(':');
        for b in &mut bytes {
            let part = parts.next().ok_or(GroundError::Mac)?;
            if part.len() != 2 || !part.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
                return Err(GroundError::Mac);
            }
            *b = u8::from_str_radix(part, 16).map_err(|_| GroundError::Mac)?;
        }
        if parts.next().is_some() {
            return Err(GroundError::Mac);
        }
        let ground = Ground { outer, mac: bytes };
        ground.check()?;
        // One text per ground: the address as it is written back.
        if ground.text() != text {
            return Err(GroundError::Form);
        }
        Ok(ground)
    }

    /// The box's [`Meet`] on this ground, its meeting image [`MEETING_IMAGE`] with `settings`.
    pub fn meet(&self, settings: Vec<(String, String)>) -> Meet {
        Meet {
            image: (MEETING_IMAGE.to_owned(), settings),
            outer: self.outer.to_string(),
            mac: self.mac_text(),
        }
    }
}

/// The MAC of the box's own device number `n` (2: the meeting device, 3: the edge device, 5: the
/// sign-in device, 6: the workbench) on the system segment of the box of index `index`.
pub fn device_mac(index: u8, n: u8) -> String {
    format!("02:00:00:03:{:02x}:{n:02x}", u16::from(index) + 1)
}

/// A box's app space: what lets it run app replicas and route visitors to them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Apps {
    /// The images it may run, `(image, value)` as `app.bramble-fabric.image.<image>` takes them:
    /// a component of the fabric's catalog and its settings. A later image of one name wins.
    pub images: Vec<(String, String)>,
    /// The fuel each replica may spend in one virtual instant; `None`: wasmnet's default.
    pub replica_fuel: Option<u64>,
    /// The owner's app grant, its whole text (`app-grant 1 app=... prefix=...`, decision 0077, a
    /// shortcut): the node's `app-grant`. `None`: desired state is the owner's alone.
    pub grant: Option<String>,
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
    /// Its system segment, `s<i>`: a switch of [`Wiring::system_ports`] ports the host makes.
    pub system: String,
    /// The system segment's ports: [`SYSTEM_PORTS`], and one for each device beside the workbench.
    pub system_ports: u32,
    /// The pairs of the system segment's ports that exchange no frame, as the switch's `blocks`
    /// takes them: each device beside the workbench with every port but the node's. The same for each,
    /// and no rule about who may do what: that is the access core's, which the node asks. `None`
    /// without such a device.
    pub system_blocks: Option<String>,
    /// Its router, `r<i>`: made by the node, not by the host.
    pub router: String,
    /// Its front, `f<i>`, if it may hold one: made by the node while it does.
    pub front: Option<String>,
    /// Its HTTP edge device, `x<i>`, if it has a way out: started by the node at its boot.
    pub edge: Option<String>,
    /// Its meeting device `m<i>` and its home router `h<i>`, if it meets for its place: started
    /// by the node at its boot.
    pub meet: Option<(String, String)>,
    /// Its workbench, `w<i>`, if its owner brought one: started by the node at its boot.
    pub workbench: Option<String>,
    /// The devices beside it, `b<i>-<name>`, started by the node at its boot.
    pub beside: Vec<String>,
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
    /// A box that meets needs what [`Meet`] says.
    Meet(&'static str),
    /// A sign-in device needs an HTTP edge device that keeps secrets: the edge asks it.
    SignInWithoutEdge,
    /// A workbench needs an HTTP edge device: its tunnels are opened there.
    WorkbenchWithoutEdge,
    /// A device beside the workbench whose name or port is none, or one too many: its name, and why.
    Beside(String, &'static str),
    /// A port for the machine's browser needs the app space: it leads to the layer 7 router.
    BrowserWithoutApps,
    /// A drawn group of the system address is below `1000` (decision 0058: four hex digits, never 0).
    System(u16),
    /// The inner transit's first address is not the first host of a `/30` ([`Inner`]).
    Transit([u8; 4]),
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
            Refused::Meet(why) => write!(f, "a box that meets needs {why}"),
            Refused::SignInWithoutEdge => {
                f.write_str("a sign-in device needs a way out whose edge keeps secrets")
            }
            Refused::WorkbenchWithoutEdge => f.write_str("a workbench needs a way out"),
            Refused::Beside(name, why) => {
                write!(f, "the device {name:?} beside the workbench: {why}")
            }
            Refused::BrowserWithoutApps => {
                f.write_str("a port for the machine's browser needs the app space")
            }
            Refused::System(g) => write!(f, "system address group {g:x}: 1000 to ffff"),
            Refused::Transit([a, b, c, d]) => {
                write!(f, "inner transit {a}.{b}.{c}.{d}: the first host of a /30")
            }
        }
    }
}

impl core::error::Error for Refused {}

/// The system address the host gives the box of index `index`: the system prefix and
/// `index + 1`.
pub fn system_address(index: u8) -> String {
    format!("fd62:7261:6d00::{:x}", u16::from(index) + 1)
}

/// The system address of the box of index `index` whose host drew `drawn`: the system prefix, the
/// three drawn groups, `1` and `index + 1`, as the page draws a tab's (decision 0058).
pub fn drawn_system_address(drawn: [u16; 3], index: u8) -> String {
    let [a, b, c] = drawn;
    format!(
        "fd62:7261:6d00:{a:x}:{b:x}:{c:x}:1:{:x}",
        u16::from(index) + 1
    )
}

/// The drawn part of a system address from six random bytes the caller gives (sans-IO): each pair
/// of bytes, big-endian, as `1000 + w mod f000`, the page's form (`web/src/ground.ts`), so never a
/// group of fewer than four hex digits. Drawn once, when a host makes a new box, and kept.
pub fn draw_system(random: [u8; 6]) -> [u16; 3] {
    let [a, b, c, d, e, f] = random;
    [[a, b], [c, d], [e, f]].map(|w| 0x1000 + u16::from_be_bytes(w) % 0xf000)
}

/// The first line of a drawn system address's text: its format and version.
pub const SYSTEM_HEADER: &str = "bramble-system 1";

/// The text a host keeps the drawn part of its box's system address in: [`SYSTEM_HEADER`], then
/// `drawn=<a>:<b>:<c>`, each group four lowercase hex digits, one line each.
pub fn system_text(drawn: [u16; 3]) -> String {
    let [a, b, c] = drawn;
    format!("{SYSTEM_HEADER}\ndrawn={a:04x}:{b:04x}:{c:04x}\n")
}

/// The drawn part read back from [`system_text`]'s form, and only from it: `None` for anything
/// else (another header, a group of other digits, one below `1000`, a line more or less).
pub fn system_from_text(text: &str) -> Option<[u16; 3]> {
    let rest = text.strip_prefix(SYSTEM_HEADER)?.strip_prefix("\ndrawn=")?;
    let groups = rest.strip_suffix('\n')?;
    let mut out = [0u16; 3];
    let mut parts = groups.split(':');
    for slot in &mut out {
        let g = parts.next()?;
        if g.len() != 4 || !g.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        *slot = u16::from_str_radix(g, 16).ok().filter(|&v| v >= 0x1000)?;
    }
    parts.next().is_none().then_some(out)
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
    let relay = parts.out.as_ref().and_then(|o| o.relay.as_ref());
    if parts.meet.is_some() {
        if relay.is_none() {
            return Err(Refused::Meet("a way out with a relay"));
        }
        if !parts.home_router {
            return Err(Refused::Meet("a home router"));
        }
        if matches!(parts.reach, Reach::Outer(_) | Reach::Both { .. }) {
            return Err(Refused::Meet("no outer address but its home router's"));
        }
    }
    let inner = place.inner;
    if inner.transit[3] % 4 != 1 {
        return Err(Refused::Transit(inner.transit));
    }
    let low = u16::from(i) + 1;
    let system = match place.drawn {
        Some(drawn) => {
            if let Some(&g) = drawn.iter().find(|&&g| g < 0x1000) {
                return Err(Refused::System(g));
            }
            drawn_system_address(drawn, i)
        }
        None => system_address(i),
    };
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
    set("ipv4".into(), format!("{}/24", inner.host(u16::from(h))));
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
    if parts.low_power {
        set(node_key("low-power"), "yes".into());
    }
    if let Some(name) = &parts.name {
        set(node_key("name"), name.clone());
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
            format!("{}/24", inner.host(200 + u16::from(h))),
        );
        set(fabric_key("ipv4-gateway"), inner.home_router());
        // With an uplink the router's default route is the uplink's: the home router carries
        // only the key's shared Internet, where the place's other places are (decision 0067,
        // section 11.9).
        if parts.uplink.is_some() {
            set(fabric_key("ipv4-gateway-to"), SHARED_INTERNET.into());
        }
    }
    let mut front = None;
    if let Some(apps) = &parts.apps {
        if let Some(fuel) = apps.replica_fuel {
            set(fabric_key("replica-fuel"), fuel.to_string());
        }
        if let Some(grant) = &apps.grant {
            set(node_key("app-grant"), grant.clone());
        }
        for (image, value) in &apps.images {
            set(fabric_key(&format!("image.{image}")), value.clone());
        }
        if let Some(uplink) = &parts.front {
            let name = format!("f{i}");
            set(
                node_key("front"),
                format!("{}:{INGRESS_PORT}", inner.host(u16::from(h))),
            );
            set(fabric_key("front"), name.clone());
            set(fabric_key("front-uplink"), uplink.clone());
            front = Some(name);
        }
    }

    // The layer 7 way out (decision 0067): the out side on the system segment's own range.
    let mut edge = None;
    let mut workbench = None;
    let (mut beside, mut system_ports, mut system_blocks) = (Vec::new(), SYSTEM_PORTS, None);
    if let Some(out) = &parts.out {
        set("port1.ipv4".into(), format!("{NODE_ON_SEGMENT}/24"));
        set(
            node_key("http-out"),
            format!("{NODE_ON_SEGMENT}:{OUT_PORT}"),
        );
        if let Some(relay) = &out.relay {
            set(node_key("meeting"), format!("{MEETING_ON_SEGMENT} {relay}"));
        }
        for (n, rule) in out.rules.iter().enumerate() {
            set(node_key(&format!("out-rule.{}", n + 1)), rule.clone());
        }
        if let Some((component, settings)) = &out.edge {
            let name = format!("x{i}");
            set(
                node_key("http-edge"),
                format!("{EDGE_ON_SEGMENT}:{OUT_PORT}"),
            );
            let mut value = format!(
                "{name} {component} mac={} ipv4={EDGE_ON_SEGMENT}/24 \
                 app.bramble-http-edge.listen={EDGE_ON_SEGMENT}:{OUT_PORT}",
                device_mac(i, 3)
            );
            if out.keeps_secrets {
                value.push_str(&format!(
                    " @disk={SECRETS_DISK} @disk={LEASES_DISK} \
                     app.bramble-http-edge.node={NODE_ON_SEGMENT}"
                ));
            }
            if parts.uplink.is_some() {
                value.push_str(&format!(
                    " ipv4-gateway={ROUTER_ON_SEGMENT} dns={}",
                    inner.uplink()
                ));
            }
            push_settings(&mut value, settings);
            set(fabric_key("device.edge"), value);
            edge = Some(name);
        }
        // The sign-in device (decision 0091): its image by reference, which the node reads from the
        // store before it starts it, and its tunnel's host, for the rule the node writes itself.
        if let Some(s) = &out.sign_in {
            if out.edge.is_none() || !out.keeps_secrets {
                return Err(Refused::SignInWithoutEdge);
            }
            set(node_key("sign-in"), format!("{} {}", s.image, s.host));
            let mut value = format!(
                "i{i} {} mac={} ipv4={SIGN_IN_ON_SEGMENT}/24 \
                 app.bramble-sign-in.listen={SIGN_IN_ON_SEGMENT}:{SIGN_IN_PORT} \
                 app.bramble-sign-in.lease-from={EDGE_ON_SEGMENT} \
                 app.bramble-sign-in.sign-in-from={NODE_ON_SEGMENT} \
                 app.bramble-sign-in.proxy=http://{NODE_ON_SEGMENT}:{OUT_PORT} \
                 app.bramble-sign-in.host={} @disk={SIGN_IN_DISK}",
                s.image,
                device_mac(i, 5),
                s.host
            );
            push_settings(&mut value, &s.settings);
            set(fabric_key("device.sign-in"), value);
        }
        // The workbench (decision 0096): what it may reach is its node's to ask the access core
        // about; the device is told its node's out side, where every connection of it goes. The
        // router carries its lookups of names and nothing more.
        if let Some(w) = &out.workbench {
            if out.edge.is_none() {
                return Err(Refused::WorkbenchWithoutEdge);
            }
            let name = format!("w{i}");
            set(
                node_key("workbench"),
                if w.shut { "shut" } else { "on" }.into(),
            );
            set(node_key("workbench-key"), w.key.clone());
            if w.of_an_app {
                set(node_key("workbench-opener"), "app".into());
            }
            if w.made_beside {
                set(node_key("making"), "host".into());
            }
            if let Some(networks) = &w.networks {
                set(node_key("networks"), networks.join(","));
            }
            let mut value = format!(
                "{name} {WORKBENCH} mac={} ipv4={WORKBENCH_ON_SEGMENT}/24 \
                 ipv6-link-local={WORKBENCH_LINK_LOCAL} \
                 app.bramble-workbench.listen={WORKBENCH_ON_SEGMENT}:{WORKBENCH_PORT} \
                 app.bramble-workbench.store={NODE_ON_SEGMENT}:{HTTP_PORT} \
                 app.bramble.out={NODE_ON_SEGMENT}:{OUT_PORT} \
                 @disk={WORKBENCH_DISK} @disk={WORKBENCH_FILES}",
                device_mac(i, 6)
            );
            if parts.uplink.is_some() {
                value.push_str(&format!(
                    " ipv4-gateway={ROUTER_ON_SEGMENT} dns={}",
                    inner.uplink()
                ));
            }
            push_settings(&mut value, &w.settings);
            // The devices beside it: known to the node by name, service and addresses, and to the
            // workbench by name.
            if w.beside.len() > MAX_BESIDE {
                let name = w.beside.last().map(|b| b.name.clone());
                return Err(Refused::Beside(name.unwrap_or_default(), "8 at most"));
            }
            // The node itself is `box` to it: its store, for what is deployed from here (decision 0104).
            let (mut services, mut blocks) = (Vec::new(), Vec::new());
            let mut hosts = Vec::from([format!("{NODE_ON_SEGMENT} box")]);
            for (b, at) in w.beside.iter().zip(BESIDE_FIRST..) {
                b.check()?;
                let device = format!("b{i}-{}", b.name);
                if beside.contains(&device) {
                    return Err(Refused::Beside(b.name.clone(), "two of one name"));
                }
                let (ip, link_local) = (format!("169.254.1.{at}"), format!("fe80::{at:x}"));
                services.push(format!("{} {ip}:{} {link_local}", b.name, b.port));
                hosts.push(format!("{ip} {}", b.name));
                blocks.extend((1..system_ports).map(|p| format!("{p} {system_ports}")));
                set(
                    fabric_key(&format!("device.{}", b.component())),
                    format!(
                        "{device} {} mac={} ipv4={ip}/24 ipv6-link-local={link_local} \
                         app.bramble.out={NODE_ON_SEGMENT}:{OUT_PORT} \
                         app.bramble-workbench.disk={disk} app.bramble.files={files} \
                         @disk={disk} @disk={files} @0={}:{system_ports}",
                        b.component(),
                        device_mac(i, at),
                        escape(&system_segment),
                        disk = b.disk(),
                        files = b.files(),
                    ),
                );
                beside.push(device);
                system_ports += 1;
            }
            if !beside.is_empty() {
                set(node_key("beside"), services.join(","));
                system_blocks = Some(blocks.join(", "));
            }
            value.push_str(&format!(
                " app.bramble-workbench.hosts={}",
                escape(&hosts.join(","))
            ));
            set(fabric_key("device.workbench"), value);
            workbench = Some(name);
        }
    }

    // The layer 4 way out (decision 0067, section 12.2a): the router with its uplink.
    if let Some(uplink) = &parts.uplink {
        set(fabric_key("component"), "router-uplink".into());
        set(fabric_key("way-out.address"), ROUTER_ON_SEGMENT.into());
        let mut devices = [MEETING_ON_SEGMENT, EDGE_ON_SEGMENT].to_vec();
        let mut rules = UPLINK_RULES.to_vec();
        if workbench.is_some() {
            devices.push(WORKBENCH_ON_SEGMENT);
            rules.push(WORKBENCH_NAMES_RULE);
        }
        set(fabric_key("way-out.devices"), devices.join(","));
        if matches!(uplink.stun, Some(Stun::Named(..))) {
            rules.push(MEETING_NAMES_RULE);
        }
        set(fabric_key("way-out.allow"), rules.join(","));
        if inner.transit != Inner::SHARED.transit {
            set(fabric_key("way-out.transit"), inner.router_transit());
        }
        // The machine's browser (decision 0092): the uplink listens on the loopback and opens each
        // connection, from its own address, to the node's second listener for visitors.
        if let Some(port) = uplink.browser {
            if parts.apps.is_none() {
                return Err(Refused::BrowserWithoutApps);
            }
            let to = format!("{NODE_ON_SEGMENT}:{BROWSER_PORT}");
            // A browser asks `::1` first for a name under `localhost`.
            set(
                fabric_key("way-out.forwards"),
                format!("tcp 127.0.0.1:{port} to {to},tcp [::1]:{port} to {to}"),
            );
            set(node_key("ingress-loopback"), to);
            let opened_at = (parts.out.as_ref()).and_then(|out| out.workbench.as_ref()?.opened_at);
            set(node_key("page-port"), opened_at.unwrap_or(port).to_string());
            set("port1.ipv4".into(), format!("{NODE_ON_SEGMENT}/24"));
            set(
                "routes".into(),
                format!(
                    "{routed} via {SYSTEM_LINK_LOCAL} port 1,{}/32 via {ROUTER_ON_SEGMENT} port 1",
                    inner.uplink()
                ),
            );
        }
        if uplink.host_loopback {
            set(fabric_key("way-out.loopback"), HOST_LOOPBACK.into());
            if uplink.peers_at_loopback {
                set(fabric_key("way-out.stun-address"), HOST_LOOPBACK.into());
            }
        }
    }

    // The place's two outsides (decision 0067, section 12.2): started by the node that meets.
    let mut meet = None;
    if let (Some(m), Some(relay)) = (&parts.meet, relay) {
        let (meeting, home) = (format!("m{i}"), format!("h{i}"));
        let (image, settings) = &m.image;
        set(node_key("meet"), "on".into());
        set(node_key("outer"), format!("{}:{TUNNEL_PORT}", m.outer));
        let node = format!("{NODE_ON_SEGMENT}:{OUT_PORT}");
        let mut value = format!(
            "{meeting} {image} mac={} ipv4={MEETING_ON_SEGMENT}/24 \
             app.bramble-meeting.relay={} app.bramble-meeting.node=http://{node} \
             app.bramble-http-out.proxy={node} @disk={MEETING_DISK}",
            device_mac(i, 2),
            escape(relay),
        );
        // Its own UDP (its peers, STUN) leaves by the router's uplink, the one rule it has there.
        // The uplink answers its STUN Binding requests with the address its flows leave from;
        // a server the host names is asked too, at once (section 11.10), by name through the
        // uplink's name service.
        if let Some(uplink) = &parts.uplink {
            value.push_str(&format!(" ipv4-gateway={ROUTER_ON_SEGMENT}"));
            if matches!(uplink.stun, Some(Stun::Named(..))) {
                value.push_str(&format!(" dns={}", inner.uplink()));
            }
            value.push_str(" app.bramble-peers.stun=");
            if let Some(server) = &uplink.stun {
                value.push_str(&server.inside());
                value.push(',');
            }
            value.push_str(&format!("{}:{UPLINK_STUN_PORT}", inner.uplink()));
            // Where the machine's loopback is from inside, so that its peers offer it, and take
            // a peer's, as the machine names it (`127.0.0.1`; decision 0067, section 11.12).
            if uplink.host_loopback {
                value.push_str(&format!(" app.bramble-peers.loopback={HOST_LOOPBACK}"));
            }
        }
        push_settings(&mut value, settings);
        set(fabric_key("device.meeting"), value);
        let mut value = format!("{home} router");
        push_settings(
            &mut value,
            &home_router_in(&inner, &m.mac, &format!("{}/15", m.outer), Some(h)),
        );
        let lan = match place.home_port {
            Some(port) => format!("{}:{port}", escape(&place.lan)),
            None => escape(&place.lan),
        };
        value.push_str(&format!(" @0={lan} @1={meeting}:1"));
        set(fabric_key("device.home"), value);
        meet = Some((meeting, home));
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
        system_ports,
        system_blocks,
        router,
        front,
        edge,
        meet,
        workbench,
        beside,
        cables,
    })
}

/// A place's home router (wasmnet's `router`), as its config: MAC `mac`, port 0 on the place's
/// LAN at `10.0.0.254/24`, port 1 its outside at `outer` (an address and its prefix length),
/// translating with wasmnet's defaults (endpoint-independent mapping, address-and-port-dependent
/// filtering), and, if `forward_to` names the host number of a box on the LAN, [`TUNNEL_PORT`]
/// forwarded to that box's router (`10.0.0.<200 + h>`): the box is reachable at the outer
/// address (decision 0019). The scenarios' home routers and a meeting place's `h<i>` alike, on
/// [`Inner::SHARED`]'s LAN; [`home_router_in`] for another.
pub fn home_router(mac: &str, outer: &str, forward_to: Option<u8>) -> Vec<(String, String)> {
    home_router_in(&Inner::SHARED, mac, outer, forward_to)
}

/// [`home_router`] on the LAN of `inner`.
pub fn home_router_in(
    inner: &Inner,
    mac: &str,
    outer: &str,
    forward_to: Option<u8>,
) -> Vec<(String, String)> {
    let mut config = Vec::from([
        ("ports".to_owned(), "2".to_owned()),
        ("mac".to_owned(), mac.to_owned()),
        (
            "port0.ipv4".to_owned(),
            format!("{}/24", inner.home_router()),
        ),
        ("port1.ipv4".to_owned(), outer.to_owned()),
        ("port1.nat".to_owned(), "masquerade".to_owned()),
    ]);
    if let Some(h) = forward_to {
        config.push((
            "nat.forwards".to_owned(),
            format!(
                "udp {TUNNEL_PORT} to {}:{TUNNEL_PORT} port 1",
                inner.host(200 + u16::from(h))
            ),
        ));
    }
    config
}

/// `text` as a value of a device's declaration (`bramble-fabric`'s `device.<role>`): every
/// space, `%` and other byte outside printable ASCII as `%XX`.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b == b'%' || !(b.is_ascii_graphic()) {
            out.push_str(&format!("%{b:02X}"));
        } else {
            out.push(char::from(b));
        }
    }
    out
}

/// Appends ` <key>=<value>` for each setting, its value escaped.
fn push_settings(value: &mut String, settings: &[(String, String)]) {
    for (k, v) in settings {
        value.push_str(&format!(" {k}={}", escape(v)));
    }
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
/// name an image or the fabric gives: wasmnet's `router`, `router-uplink` and `switch` are
/// `<name>.wasm`; any other name `<name>` is a composed node, `node-<name>.wasm`, as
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
        "router" | "router-uplink" | "switch" => format!("{name}.wasm"),
        _ => format!("node-{name}.wasm"),
    })
}

/// The catalog names `config` asks for: the router's (`app.bramble-fabric.component`, or
/// `router`), the front's if the box may hold one (`front-component`, or `bramble-front`), and
/// the component of each image, then of each device of the box's own (`device.<role>`: the HTTP edge
/// device). In order, without repeats.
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
    for (key, value) in config {
        if key.starts_with("app.bramble-fabric.device.")
            && let Some(component) = value.split(' ').nth(1)
            // A device by reference (the sign-in device) is no file of the box's: its node
            // supplies it from the store.
            && !component.starts_with("sha256:")
        {
            add(component);
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn place(index: u8, host: u8) -> Place {
        Place {
            index,
            host,
            lan: "sw".into(),
            node_port: 0,
            router_port: Some(1),
            home_port: Some(2),
            latency: 1_000,
            drawn: None,
            inner: Inner::SHARED,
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

    /// A box says it is short of power only where its host does.
    #[test]
    fn a_box_short_of_power_says_so() {
        let parts = Parts {
            low_power: true,
            ..Parts::default()
        };
        let w = wiring(&place(0, 1), &parts).unwrap();
        assert_eq!(w.config["app.bramble-node.low-power"], "yes");
    }

    #[test]
    fn a_box_without_an_app_space_routes_only_the_system_network() {
        let w = wiring(&place(0, 1), &Parts::default()).unwrap();
        assert_eq!(w.config["routes"], "fd62:7261:6d00::/48 via fe80::1 port 1");
        for key in ["http", "apps-store", "ingress", "low-power"] {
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
                grant: None,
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

    #[test]
    fn an_app_grant_reaches_the_node_alone() {
        let grant = "app-grant 1 app=agent prefix=agent-made- count=3 replicas=2 image=script:1";
        let parts = |grant: Option<&str>| Parts {
            apps: Some(Apps {
                images: images(),
                replica_fuel: None,
                grant: grant.map(str::to_owned),
            }),
            ..Parts::default()
        };
        let w = wiring(&place(0, 1), &parts(Some(grant))).unwrap();
        let with: Vec<(&String, &String)> = w
            .config
            .iter()
            .filter(|(_, v)| v.contains("app-grant"))
            .collect();
        assert_eq!(
            with,
            [(&"app.bramble-node.app-grant".to_owned(), &grant.to_owned())]
        );
        let w = wiring(&place(0, 1), &parts(None)).unwrap();
        assert!(!w.config.keys().any(|k| k.contains("app-grant")));
    }

    #[test]
    fn a_way_out_is_the_out_side_its_rule_and_its_edge_device() {
        let parts = Parts {
            out: Some(WayOut {
                edge: Some((
                    "bramble-http-edge".into(),
                    vec![("app.x.y".into(), "1".into())],
                )),
                relay: Some("https://relay.example".into()),
                ..WayOut::default()
            }),
            ..Parts::default()
        };
        let w = wiring(&place(1, 2), &parts).unwrap();
        let get = |k: &str| w.config.get(k).map(String::as_str);
        assert_eq!(get("port1.ipv4"), Some("169.254.1.1/24"));
        assert_eq!(get("app.bramble-node.http-out"), Some("169.254.1.1:3128"));
        assert_eq!(get("app.bramble-node.http-edge"), Some("169.254.1.3:3128"));
        assert_eq!(
            get("app.bramble-node.meeting"),
            Some("169.254.1.2 https://relay.example")
        );
        assert_eq!(
            get("app.bramble-fabric.device.edge"),
            Some(
                "x1 bramble-http-edge mac=02:00:00:03:02:03 ipv4=169.254.1.3/24 \
                 app.bramble-http-edge.listen=169.254.1.3:3128 app.x.y=1"
            )
        );
        assert_eq!(w.edge.as_deref(), Some("x1"));
        assert_eq!(catalog(&w.config), ["router", "bramble-http-edge"]);
        // Without an edge device: the out side and its rule, nothing started.
        let bare = Parts {
            out: Some(WayOut::default()),
            ..Parts::default()
        };
        let w = wiring(&place(1, 2), &bare).unwrap();
        assert!(w.config.contains_key("app.bramble-node.http-out"));
        assert!(!w.config.contains_key("app.bramble-node.http-edge"));
        assert!(!w.config.keys().any(|k| k.contains(".device.")));
        assert_eq!(w.edge, None);
        // Without a way out, nothing of it.
        let none = wiring(&place(1, 2), &Parts::default()).unwrap();
        assert!(!none.config.contains_key("port1.ipv4"));
    }

    #[test]
    fn the_owners_out_rules_and_an_edge_that_keeps_secrets() {
        let rules = vec![
            "out-rule 1 from=169.254.1.4 to=https://provider.example/v1/messages methods=POST \
             secret=provider header=x-api-key cap=3"
                .to_owned(),
            "out-rule 1 from=169.254.1.4 to=https://elsewhere.example/".to_owned(),
            "out-rule 2 from=app:agent to=https://api.anthropic.com/v1/messages methods=POST \
             secret=anthropic header=x-api-key cap=60 wait=300 body=256"
                .to_owned(),
        ];
        let parts = Parts {
            out: Some(WayOut {
                edge: Some(("bramble-http-edge".into(), Vec::new())),
                rules: rules.clone(),
                keeps_secrets: true,
                ..WayOut::default()
            }),
            ..Parts::default()
        };
        let w = wiring(&place(1, 2), &parts).unwrap();
        let get = |k: &str| w.config.get(k).map(String::as_str);
        assert_eq!(get("app.bramble-node.out-rule.1"), Some(rules[0].as_str()));
        assert_eq!(get("app.bramble-node.out-rule.2"), Some(rules[1].as_str()));
        assert_eq!(get("app.bramble-node.out-rule.3"), Some(rules[2].as_str()));
        assert_eq!(get("app.bramble-node.out-rule.4"), None);
        assert_eq!(
            get("app.bramble-fabric.device.edge"),
            Some(
                "x1 bramble-http-edge mac=02:00:00:03:02:03 ipv4=169.254.1.3/24 \
                 app.bramble-http-edge.listen=169.254.1.3:3128 @disk=secrets @disk=leases \
                 app.bramble-http-edge.node=169.254.1.1"
            )
        );
        // A host that keeps none (a tab): the edge as before, no disk, no node's address.
        let tab = Parts {
            out: Some(WayOut {
                edge: Some(("bramble-http-edge".into(), Vec::new())),
                ..WayOut::default()
            }),
            ..Parts::default()
        };
        let w = wiring(&place(1, 2), &tab).unwrap();
        assert!(!w.config["app.bramble-fabric.device.edge"].contains("@disk"));
        assert!(!w.config["app.bramble-fabric.device.edge"].contains(".node="));
    }

    #[test]
    fn a_sign_in_device_by_reference_beside_an_edge_that_keeps_secrets() {
        let image = format!("sha256:{}", "ab".repeat(32));
        let sign_in = SignIn {
            image: image.clone(),
            host: "relay.test:8443".into(),
            settings: vec![("app.bramble-sign-in.roots".into(), "AAAA".into())],
        };
        let parts = Parts {
            out: Some(WayOut {
                edge: Some(("bramble-http-edge".into(), Vec::new())),
                keeps_secrets: true,
                sign_in: Some(sign_in.clone()),
                ..WayOut::default()
            }),
            ..Parts::default()
        };
        let w = wiring(&place(1, 2), &parts).unwrap();
        assert_eq!(
            w.config["app.bramble-node.sign-in"],
            format!("{image} relay.test:8443")
        );
        assert_eq!(
            w.config["app.bramble-fabric.device.sign-in"],
            format!(
                "i1 {image} mac=02:00:00:03:02:05 ipv4=169.254.1.5/24 \
                 app.bramble-sign-in.listen=169.254.1.5:8080 \
                 app.bramble-sign-in.lease-from=169.254.1.3 \
                 app.bramble-sign-in.sign-in-from=169.254.1.1 \
                 app.bramble-sign-in.proxy=http://169.254.1.1:3128 \
                 app.bramble-sign-in.host=relay.test:8443 @disk=sign-in \
                 app.bramble-sign-in.roots=AAAA"
            )
        );
        // No file of the box's: the node supplies it from the store.
        assert!(!catalog(&w.config).iter().any(|n| n.starts_with("sha256:")));
        // An edge that keeps no secrets (a tab's) cannot ask it.
        let tab = Parts {
            out: Some(WayOut {
                edge: Some(("bramble-http-edge".into(), Vec::new())),
                sign_in: Some(sign_in),
                ..WayOut::default()
            }),
            ..Parts::default()
        };
        assert_eq!(
            wiring(&place(1, 2), &tab).err(),
            Some(Refused::SignInWithoutEdge)
        );
    }

    #[test]
    fn a_workbench_its_way_out_and_its_two_disks() {
        let bench = Workbench {
            key: "4b".repeat(32),
            of_an_app: true,
            networks: Some(vec!["192.168.1.7/24".into(), "2001:db8::7/64".into()]),
            settings: vec![("app.bramble-workbench.roots".into(), "AAAA".into())],
            beside: Vec::new(),
            opened_at: None,
            shut: false,
            made_beside: false,
        };
        let out = |edge| Parts {
            out: Some(WayOut {
                edge,
                workbench: Some(bench.clone()),
                ..WayOut::default()
            }),
            ..Parts::default()
        };
        let mut with = out(Some(("bramble-http-edge".into(), Vec::new())));
        with.uplink = Some(Uplink::default());
        let w = wiring(&place(1, 2), &with).unwrap();
        assert_eq!(w.workbench.as_deref(), Some("w1"));
        assert_eq!(w.config["app.bramble-node.workbench"], "on");
        assert_eq!(w.config["app.bramble-node.workbench-key"], bench.key);
        assert_eq!(w.config["app.bramble-node.workbench-opener"], "app");
        assert_eq!(
            w.config["app.bramble-node.networks"],
            "192.168.1.7/24,2001:db8::7/64"
        );
        // The router looks its names up and carries nothing else of it.
        assert_eq!(
            w.config["app.bramble-fabric.device.workbench"],
            "w1 workbench mac=02:00:00:03:02:06 ipv4=169.254.1.6/24 ipv6-link-local=fe80::6 \
             app.bramble-workbench.listen=169.254.1.6:80 \
             app.bramble-workbench.store=169.254.1.1:8080 app.bramble.out=169.254.1.1:3128 \
             @disk=workbench @disk=workbench-files ipv4-gateway=169.254.1.254 \
             dns=10.255.255.2 app.bramble-workbench.roots=AAAA \
             app.bramble-workbench.hosts=169.254.1.1%20box"
        );
        assert!(w.config["app.bramble-fabric.way-out.devices"].ends_with(",169.254.1.6"));
        let rules = &w.config["app.bramble-fabric.way-out.allow"];
        let its: Vec<&str> = (rules.split(','))
            .filter(|r| r.contains(WORKBENCH_ON_SEGMENT))
            .collect();
        assert_eq!(its, [WORKBENCH_NAMES_RULE]);
        assert!(catalog(&w.config).contains(&WORKBENCH.to_owned()));
        assert_eq!(
            wiring(&place(1, 2), &out(None)).err(),
            Some(Refused::WorkbenchWithoutEdge)
        );
        assert_eq!((w.system_ports, w.system_blocks), (SYSTEM_PORTS, None));
    }

    /// Devices beside the workbench: each on a port of its own that meets the node's alone, known
    /// to the node by its service and to the workbench by its name, with two disks, no gateway and
    /// no name service.
    #[test]
    fn a_device_beside_the_workbench_meets_the_node_alone() {
        let beside = |all: &[(&str, u16)]| Parts {
            out: Some(WayOut {
                edge: Some(("bramble-http-edge".into(), Vec::new())),
                workbench: Some(Workbench {
                    made_beside: true,
                    beside: (all.iter())
                        .map(|(name, port)| Beside {
                            name: (*name).into(),
                            port: *port,
                        })
                        .collect(),
                    ..Workbench::default()
                }),
                ..WayOut::default()
            }),
            uplink: Some(Uplink::default()),
            ..Parts::default()
        };
        let w = wiring(&place(1, 2), &beside(&[("builder", 8080), ("lab", 80)])).unwrap();
        assert_eq!(w.beside, ["b1-builder", "b1-lab"]);
        assert_eq!(w.config["app.bramble-node.making"], "host");
        assert_eq!(
            w.config["app.bramble-node.beside"],
            "builder 169.254.1.16:8080 fe80::10,lab 169.254.1.17:80 fe80::11"
        );
        assert_eq!(
            w.config["app.bramble-fabric.device.beside-lab"],
            "b1-lab beside-lab mac=02:00:00:03:02:11 ipv4=169.254.1.17/24 \
             ipv6-link-local=fe80::11 app.bramble.out=169.254.1.1:3128 \
             app.bramble-workbench.disk=beside-lab app.bramble.files=beside-lab.files \
             @disk=beside-lab @disk=beside-lab.files @0=s1:9"
        );
        assert!(
            w.config["app.bramble-fabric.device.workbench"].ends_with(
                " app.bramble-workbench.hosts=169.254.1.1%20box,169.254.1.16%20builder,169.254.1.17%20lab"
            )
        );
        // The way out carries nothing of theirs.
        for (key, value) in &w.config {
            assert!(
                !key.contains("way-out") || !value.contains("169.254.1.16"),
                "{key}"
            );
        }
        assert!(catalog(&w.config).contains(&"beside-builder".to_owned()));

        assert_eq!(w.system_ports, 10);
        let blocks: Vec<(u32, u32)> = (w.system_blocks.as_deref().unwrap().split(", "))
            .map(|pair| {
                let (a, b) = pair.split_once(' ').unwrap();
                (a.parse().unwrap(), b.parse().unwrap())
            })
            .collect();
        for a in 0..10 {
            for b in a + 1..10 {
                let apart = b >= SYSTEM_PORTS && a != 0;
                assert_eq!(blocks.contains(&(a, b)), apart, "{a} {b}");
            }
        }

        let nine: Vec<_> = ["a", "b", "c", "d", "e", "f", "g", "h", "i"]
            .map(|n| (n, 80))
            .into();
        for (all, why) in [
            (vec![("Lab", 80)], "lower case"),
            (vec![("lab2", 80)], "lower case"),
            (vec![("-lab", 80)], "a letter first"),
            (vec![("lab", 0)], "its port"),
            (vec![("lab", 80), ("lab", 81)], "two of one name"),
            (nine, "8 at most"),
        ] {
            let refused = wiring(&place(1, 2), &beside(&all)).unwrap_err();
            assert!(refused.to_string().contains(why), "{refused}");
        }
    }

    #[test]
    fn an_uplink_is_the_routers_image_its_rules_and_the_edges_gateway() {
        let parts = Parts {
            out: Some(WayOut {
                edge: Some(("bramble-http-edge-client".into(), Vec::new())),
                relay: None,
                ..WayOut::default()
            }),
            uplink: Some(Uplink {
                host_loopback: true,
                peers_at_loopback: false,
                stun: None,
                browser: None,
            }),
            ..Parts::default()
        };
        let w = wiring(&place(0, 1), &parts).unwrap();
        let get = |k: &str| w.config.get(k).map(String::as_str);
        assert_eq!(get("app.bramble-fabric.component"), Some("router-uplink"));
        assert_eq!(get("app.bramble-fabric.way-out.stun-address"), None);
        assert_eq!(
            get("app.bramble-fabric.way-out.address"),
            Some(ROUTER_ON_SEGMENT)
        );
        assert_eq!(
            get("app.bramble-fabric.way-out.devices"),
            Some("169.254.1.2,169.254.1.3")
        );
        assert_eq!(
            get("app.bramble-fabric.way-out.allow"),
            Some("dns from 169.254.1.3/32,tcp from 169.254.1.3/32,udp from 169.254.1.2/32")
        );
        assert_eq!(
            get("app.bramble-fabric.way-out.loopback"),
            Some(HOST_LOOPBACK)
        );
        assert!(
            get("app.bramble-fabric.device.edge")
                .unwrap()
                .contains(" ipv4-gateway=169.254.1.254 dns=10.255.255.2")
        );
        assert_eq!(
            catalog(&w.config),
            ["router-uplink", "bramble-http-edge-client"]
        );
        assert_eq!(
            component_file("router-uplink").as_deref(),
            Some("router-uplink.wasm")
        );
        // The host's loopback only when asked for.
        let parts = Parts {
            uplink: Some(Uplink::default()),
            ..Parts::default()
        };
        let w = wiring(&place(0, 1), &parts).unwrap();
        assert!(!w.config.contains_key("app.bramble-fabric.way-out.loopback"));
        // Beside a home router: the uplink stays the default route, the home router carries
        // only the key's shared Internet.
        let parts = Parts {
            uplink: Some(Uplink::default()),
            home_router: true,
            ..Parts::default()
        };
        let w = wiring(&place(0, 1), &parts).unwrap();
        let get = |k: &str| w.config.get(k).map(String::as_str);
        assert_eq!(get("app.bramble-fabric.ipv4-gateway"), Some("10.0.0.254"));
        assert_eq!(
            get("app.bramble-fabric.ipv4-gateway-to"),
            Some(SHARED_INTERNET)
        );
        assert_eq!(get("app.bramble-fabric.ipv4"), Some("10.0.0.201/24"));
        // Without an uplink the home router is the default route, as before.
        let parts = Parts {
            home_router: true,
            ..Parts::default()
        };
        let w = wiring(&place(0, 1), &parts).unwrap();
        assert!(!w.config.contains_key("app.bramble-fabric.ipv4-gateway-to"));
    }

    #[test]
    fn the_machines_browser_is_led_to_a_listener_of_its_own() {
        let on = |port| Parts {
            apps: Some(Apps::default()),
            uplink: Some(Uplink {
                browser: Some(port),
                ..Uplink::default()
            }),
            ..Parts::default()
        };
        let native = Place {
            inner: Inner::NATIVE,
            ..place(0, 1)
        };
        let w = wiring(&native, &on(47_080)).unwrap();
        let get = |k: &str| w.config.get(k).map(String::as_str);
        assert_eq!(
            get("app.bramble-fabric.way-out.forwards"),
            Some("tcp 127.0.0.1:47080 to 169.254.1.1:81,tcp [::1]:47080 to 169.254.1.1:81")
        );
        assert_eq!(
            get("app.bramble-node.ingress-loopback"),
            Some("169.254.1.1:81")
        );
        assert_eq!(get("port1.ipv4"), Some("169.254.1.1/24"));
        assert_eq!(
            get("routes"),
            Some("fd00::/8 via fe80::1 port 1,192.0.2.254/32 via 169.254.1.254 port 1")
        );
        // The workbench is told that port, or the one its owner's browser uses at the far end of a tunnel.
        assert_eq!(get("app.bramble-node.page-port"), Some("47080"));
        let far = Parts {
            out: Some(WayOut {
                edge: Some(("bramble-http-edge".into(), Vec::new())),
                workbench: Some(Workbench {
                    opened_at: Some(8024),
                    ..Workbench::default()
                }),
                ..WayOut::default()
            }),
            ..on(47_080)
        };
        let w = wiring(&native, &far).unwrap();
        assert_eq!(w.config["app.bramble-node.page-port"], "8024");
        // Not asked for: no such listener, no way in.
        let off = Parts {
            uplink: Some(Uplink::default()),
            ..on(0)
        };
        let w = wiring(&native, &off).unwrap();
        for key in [
            "app.bramble-fabric.way-out.forwards",
            "app.bramble-node.ingress-loopback",
            "port1.ipv4",
        ] {
            assert!(!w.config.contains_key(key), "{key}");
        }
        let bare = Parts {
            apps: None,
            ..on(0)
        };
        assert_eq!(wiring(&native, &bare), Err(Refused::BrowserWithoutApps));
    }

    #[test]
    fn a_box_that_meets_with_an_uplink_sends_its_udp_by_the_router() {
        let parts = Parts {
            uplink: Some(Uplink {
                host_loopback: true,
                peers_at_loopback: true,
                stun: None,
                browser: None,
            }),
            ..meeting_parts()
        };
        let w = wiring(&place(1, 2), &parts).unwrap();
        let meeting = w.config.get("app.bramble-fabric.device.meeting").unwrap();
        assert!(
            meeting.contains(
                " @disk=meeting ipv4-gateway=169.254.1.254 \
                 app.bramble-peers.stun=10.255.255.2:3478 \
                 app.bramble-peers.loopback=198.51.100.1 app.x.y="
            ),
            "{meeting}"
        );
        // A grant without the loopback: the peers translate nothing.
        let without = Parts {
            uplink: Some(Uplink::default()),
            ..meeting_parts()
        };
        let w2 = wiring(&place(1, 2), &without).unwrap();
        let m2 = w2.config.get("app.bramble-fabric.device.meeting").unwrap();
        assert!(!m2.contains("bramble-peers.loopback"), "{m2}");
        // A grant of the machine's loopback alone: STUN names the loopback's inside address, and
        // the peers say it as the machine does (section 11.12).
        assert_eq!(
            w.config
                .get("app.bramble-fabric.way-out.stun-address")
                .map(String::as_str),
            Some(HOST_LOOPBACK)
        );
        assert_eq!(
            w.config
                .get("app.bramble-fabric.ipv4-gateway-to")
                .map(String::as_str),
            Some(SHARED_INTERNET)
        );
    }

    /// `--stun` (section 11.10): the server is asked before the uplink's own, an address on the
    /// machine's loopback by its inside address; a name, and only a name, gives the meeting
    /// device the uplink's name service and the rule to ask it.
    #[test]
    fn a_stun_server_is_asked_besides_the_uplink_and_a_name_alone_adds_the_name_service() {
        let with = |stun: &str| {
            let parts = Parts {
                uplink: Some(Uplink {
                    host_loopback: true,
                    peers_at_loopback: false,
                    stun: Stun::parse(stun),
                    browser: None,
                }),
                ..meeting_parts()
            };
            let w = wiring(&place(1, 2), &parts).unwrap();
            let get = |k: &str| w.config.get(k).cloned().unwrap_or_default();
            (
                get("app.bramble-fabric.device.meeting"),
                get("app.bramble-fabric.way-out.allow"),
            )
        };
        let (meeting, rules) = with("203.0.113.5:3478");
        assert!(
            meeting.contains(
                " ipv4-gateway=169.254.1.254 \
                 app.bramble-peers.stun=203.0.113.5:3478,10.255.255.2:3478 "
            ),
            "{meeting}"
        );
        assert_eq!(rules, UPLINK_RULES.join(","));
        let (meeting, _) = with("127.0.0.1:3478");
        assert!(
            meeting.contains(" app.bramble-peers.stun=198.51.100.1:3478,10.255.255.2:3478 "),
            "{meeting}"
        );
        let (meeting, rules) = with("stun.example.org:3478");
        assert!(
            meeting.contains(
                " ipv4-gateway=169.254.1.254 dns=10.255.255.2 \
                 app.bramble-peers.stun=stun.example.org:3478,10.255.255.2:3478 "
            ),
            "{meeting}"
        );
        assert_eq!(
            rules,
            "dns from 169.254.1.3/32,tcp from 169.254.1.3/32,udp from 169.254.1.2/32,\
             dns from 169.254.1.2/32"
        );
    }

    #[test]
    fn a_stun_server_is_an_ipv4_address_or_a_name_with_a_port() {
        assert_eq!(
            Stun::parse("192.0.2.1:3478"),
            Some(Stun::At("192.0.2.1:3478".parse().unwrap()))
        );
        assert_eq!(
            Stun::parse("stun.example.org:3478"),
            Some(Stun::Named("stun.example.org".into(), 3478))
        );
        // As the page's settings write it, a STUN URL.
        assert_eq!(
            Stun::parse("stun:stun.example.org:3478"),
            Some(Stun::Named("stun.example.org".into(), 3478))
        );
        for bad in [
            "",
            "192.0.2.1",
            "192.0.2.1:0",
            "192.0.2.1:65536",
            "[2001:db8::1]:3478",
            "stuns:stun.example.org:3478",
            "a b:3478",
            "x=y:1",
            "1.2.3:3478",
            ":3478",
        ] {
            assert_eq!(Stun::parse(bad), None, "{bad:?}");
        }
        for text in ["192.0.2.1:3478", "stun.example.org:3478"] {
            assert_eq!(format!("{}", Stun::parse(text).unwrap()), text);
        }
    }

    #[test]
    fn a_ground_is_drawn_in_range_and_read_back_from_its_one_text() {
        let low = Ground::draw([0; 8]);
        assert_eq!(low.outer, core::net::Ipv4Addr::new(198, 18, 0, 1));
        assert_eq!(low.mac_text(), "02:00:00:00:00:00");
        let high = Ground::draw([0xff; 8]);
        let g = Ground::draw([1, 2, 3, 4, 0xa5, 6, 7, 8]);
        assert_eq!(
            g.text(),
            "bramble-ground 1\nouter=198.18.4.7\nmac=02:a5:06:07:08:00\n"
        );
        for g in [low, high, g] {
            assert_eq!(Ground::from_text(&g.text()), Ok(g));
        }
        for (text, why) in [
            (
                "bramble-ground 1\nouter=198.18.0.0\nmac=02:00:00:00:00:00\n",
                GroundError::Outer,
            ),
            (
                "bramble-ground 1\nouter=198.19.255.255\nmac=02:00:00:00:00:00\n",
                GroundError::Outer,
            ),
            (
                "bramble-ground 1\nouter=10.0.0.9\nmac=02:00:00:00:00:00\n",
                GroundError::Outer,
            ),
            (
                "bramble-ground 1\nouter=198.18.0.9\nmac=02:00:00:00:00:01\n",
                GroundError::Mac,
            ),
            (
                "bramble-ground 1\nouter=198.18.0.9\nmac=03:00:00:00:00:00\n",
                GroundError::Mac,
            ),
            (
                "bramble-ground 1\nouter=198.18.0.9\nmac=02:00:00:00:00:0A\n",
                GroundError::Mac,
            ),
            (
                "bramble-ground 1\nouter=198.18.0.9\nmac=02:00:00:00:00:00",
                GroundError::Form,
            ),
            (
                "bramble-ground 1\r\nouter=198.18.0.9\r\nmac=02:00:00:00:00:00\r\n",
                GroundError::Form,
            ),
            (
                "bramble-ground 2\nouter=198.18.0.9\nmac=02:00:00:00:00:00\n",
                GroundError::Form,
            ),
        ] {
            assert_eq!(Ground::from_text(text), Err(why), "{text:?}");
        }
        let meet = g.meet(Vec::new());
        assert_eq!(meet.image.0, MEETING_IMAGE);
        assert_eq!(meet.outer, "198.18.4.7");
        assert_eq!(meet.mac, "02:a5:06:07:08:00");
    }

    fn meeting_parts() -> Parts {
        Parts {
            home_router: true,
            out: Some(WayOut {
                edge: None,
                relay: Some("https://relay.example".into()),
                ..WayOut::default()
            }),
            meet: Some(Meet {
                image: (
                    "bramble-meeting".into(),
                    vec![("app.x.y".into(), "a b%".into())],
                ),
                outer: "198.18.3.7".into(),
                mac: "02:5a:00:00:00:01".into(),
            }),
            ..Parts::default()
        }
    }

    #[test]
    fn a_box_that_meets_declares_its_meeting_device_and_home_router() {
        let w = wiring(&place(1, 2), &meeting_parts()).unwrap();
        let get = |k: &str| w.config.get(k).map(String::as_str);
        assert_eq!(get("app.bramble-node.meet"), Some("on"));
        assert_eq!(get("app.bramble-node.outer"), Some("198.18.3.7:6081"));
        assert_eq!(
            get("app.bramble-fabric.device.meeting"),
            Some(
                "m1 bramble-meeting mac=02:00:00:03:02:02 ipv4=169.254.1.2/24 \
                 app.bramble-meeting.relay=https://relay.example \
                 app.bramble-meeting.node=http://169.254.1.1:3128 \
                 app.bramble-http-out.proxy=169.254.1.1:3128 @disk=meeting app.x.y=a%20b%25"
            )
        );
        assert_eq!(
            get("app.bramble-fabric.device.home"),
            Some(
                "h1 router ports=2 mac=02:5a:00:00:00:01 port0.ipv4=10.0.0.254/24 \
                 port1.ipv4=198.18.3.7/15 port1.nat=masquerade \
                 nat.forwards=udp%206081%20to%2010.0.0.202:6081%20port%201 @0=sw:2 @1=m1:1"
            )
        );
        assert_eq!(w.meet, Some(("m1".into(), "h1".into())));
        // Left to the first free port, the home router, made before the router, would take
        // the router's.
        let free = Place {
            home_port: None,
            ..place(1, 2)
        };
        let w = wiring(&free, &meeting_parts()).unwrap();
        let home = w.config.get("app.bramble-fabric.device.home").unwrap();
        assert!(home.ends_with(" @0=sw @1=m1:1"), "{home}");
        assert_eq!(catalog(&w.config), ["router", "bramble-meeting"]);
    }

    #[test]
    fn a_box_that_meets_needs_a_relay_a_home_router_and_no_outer_of_its_own() {
        let no_relay = Parts {
            out: Some(WayOut::default()),
            ..meeting_parts()
        };
        let no_home = Parts {
            home_router: false,
            ..meeting_parts()
        };
        let outer = Parts {
            reach: Reach::Outer("203.0.113.1:6081".into()),
            ..meeting_parts()
        };
        for parts in [no_relay, no_home, outer] {
            assert!(matches!(
                wiring(&place(0, 1), &parts),
                Err(Refused::Meet(_))
            ));
        }
        // A newcomer's contact is its own business: a box that meets may join through one.
        let contact = Parts {
            reach: Reach::Contact("c".into()),
            ..meeting_parts()
        };
        assert!(wiring(&place(0, 1), &contact).is_ok());
    }

    #[test]
    fn escapes_leave_no_space_or_percent() {
        assert_eq!(escape("plain:1/2"), "plain:1/2");
        assert_eq!(escape("a b%c"), "a%20b%25c");
        assert_eq!(escape("é"), "%C3%A9");
    }
}
