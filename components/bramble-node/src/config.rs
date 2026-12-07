//! The node's config: the keys under `app.bramble-node.` in `wasi:config/store`.
//!
//! | key | value | default |
//! |---|---|---|
//! | `listen` | the local socket address links are accepted on | `0.0.0.0:7000` |
//! | `peers` | socket addresses to dial, separated by commas (static discovery) | none |
//! | `low-power` | `yes` if the box runs on a battery or is otherwise short of power (a phone), `no` otherwise: a label in its node facts; a box that states a label is in reserve: placement takes it after the boxes of its site that state none (decision 0031) | `no` |
//! | `ephemeral` | `yes` if the box comes and goes and may come back without what it held (a browser tab), `no` otherwise: a label in its node facts, read as `low-power` is | `no` |
//! | `site` | this box's **site label**: a DNS label naming the site it is at (`home`), written in its node facts; placement spreads copies and replicas over the sites members state (decision 0026) | none: the box states no site |
//! | `http` | the local socket address of the store interface (HTTP in the shape of S3; `crate::s3`); any device that reaches the address may read every object; a write, a delete or an apply must be signed by the owner key, or by an app's key for its own bucket (decision 0052) | none: no interface |
//! | `ingress` | the local socket address of the layer 7 router (`crate::ingress`): requests for an app, by `Host`, sent on to its replicas on any box | none: no router |
//! | `front` | where this box's front passes each visitor's connection: its layer 7 router as a device on its LAN reaches it, an IPv4 address and port (`10.0.0.1:80`). Set, the box says in its node facts that it may hold its site's front, and holds it while it is the first of its site's ranking that is `up` (decision 0030); needs `ingress` | none: the box never holds a front |
//! | `net-transit` | this box's router's address on the link between boxes, with that link's prefix length (`fd00:1a::1:1/64`): published in the box's network record, and port 0 of the router the node programs (decision 0015) | none: the node publishes no network and programs no router |
//! | `apps-store` | the socket address at which this box's app replicas reach its store interface (the node's IPv6 address on the LAN and `http`'s port, `[fd00:1a::1]:8080`): told to every replica as `app.bramble.store` (decision 0018); needs `http` | none: replicas are told no store |
//! | `system` | this box's **system address** and link port (`[fd62:7261:6d00::1]:7000`): an address in the system network's prefix (`bramble_appnet::system_prefix`) that the host gave the box, held on the node's system interface. The node takes links there too, and publishes it in its network record (decision 0019); needs `net-transit` | none: no links from other sites |
//! | `outer` | this box's **outer address**: where its router's tunnel port is reached from other sites (a port forward of its home router, or a public address), `203.0.113.1:6081`. The box keeps an entry tunnel open for newcomers there once it is a member (decision 0019), publishes it in its reach record and may relay for members at other sites (decision 0025); needs `system` | none: the box is not reachable from other sites |
//! | `contact` | a reachable box of the mesh, for a newcomer at another site: its node id in hex, `@`, its system address and link port, ` via ` and its outer address (`<node id>@[fd62:7261:6d00::1]:7000 via 203.0.113.1:6081`). The box adds a tunnel to that box's entry tunnel and dials it there (decision 0019), until its pair tunnel to that box is up (decision 0025); needs `system` | none |
//! | `discovery` | `mdns`: the box says its node id, its links' port and its mesh (or that it is unclaimed) on its LAN and hears the other boxes that do, through `bramble:node/discovery`; it shows each box heard and dials those it has a reason to link to (`crate::lan`, decision 0054). `off`: it calls nothing of that interface | `off` |
//! | `http-out` | where the layer 7 router's **out side** listens for the box's own devices (`crate::forward`, decision 0067): the node's address on its system segment, in the IPv4 link-local range that no router forwards, and a port (`169.254.1.1:3128`) | none: no out side |
//! | `http-edge` | the box's **HTTP edge device** on its system segment (`169.254.1.3:3128`), which the node asks its fabric to start at its boot (`start-device edge`): the box's way out, to which allowed requests go; needs `http-out` | none: every allowed request is answered `502` |
//! | `meeting` | the meeting device's address on the system segment and its relay's base URL (`169.254.1.2 https://relay.example`; plain `http:` only at a loopback host, a check's relay reached by a tab's `fetch`): the out side's one rule, that device to that scheme, host and port, every path; needs `http-out` | none: the out side refuses every request |
//! | `meet` | `on`: this node meets for its place (decision 0067, section 12.2): at its boot it asks its fabric to start the place's meeting device and then its home router (`start-device meeting`, `start-device home`), as its embedder declared them; needs `meeting` and `outer` (the home router's outer address) | `off` |
//!
//! A key the node does not know is an error, so a typo is never silently ignored.
//!
//! **A node never dials itself** (the owner's decision 7 in `PLAN.md`). Besides its own keys
//! the node reads the addresses its device config gives its interfaces (`ipv4`, `ipv6`,
//! `port<n>.ipv4`, `port<n>.ipv6`, as `addr/len`: the keys the netstack composed with it
//! reads), [`NodeConfig::own`]. A peer at one of them, at `listen`'s address or at the system
//! address is never dialed. A node needs no link to itself, and on a netstack without unicast
//! loopback such a dial leaves a connection that can never close (decision 0027, finding 3).

use std::collections::BTreeMap;
use std::fmt;
use std::net::{IpAddr, Ipv6Addr, SocketAddr, SocketAddrV6};

use bramble_membership::NodeId;

/// A reachable box as a newcomer is told of it, beside its invite: its node id, where its node
/// takes links on the system network, and its outer address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contact {
    /// The reachable box's node id.
    pub node: NodeId,
    /// Its node's system address and link port.
    pub system: SocketAddrV6,
    /// Its outer address: where its router's tunnel port is reached.
    pub outer: SocketAddr,
}

impl Contact {
    /// `<node id in lower-case hex>@[<system address>]:<link port> via <outer address>`, as
    /// config `contact` takes it: one text per contact, nothing else accepted.
    pub fn parse(text: &str) -> Option<Contact> {
        let (node, rest) = text.split_once('@')?;
        let (system, outer) = rest.split_once(" via ")?;
        if node.len() != 64 || node.bytes().any(|c| c.is_ascii_uppercase()) {
            return None;
        }
        let mut bytes = [0u8; 32];
        for (i, b) in bytes.iter_mut().enumerate() {
            let pair = node.get(i * 2..i * 2 + 2)?;
            *b = u8::from_str_radix(pair, 16).ok()?;
        }
        let system: SocketAddrV6 = system.parse().ok().filter(bramble_appnet::is_system)?;
        let outer: SocketAddr = outer.parse().ok().filter(usable_outer)?;
        let contact = Contact {
            node: NodeId::from_bytes(bytes).ok()?,
            system,
            outer,
        };
        // Canonical: the text this contact writes, and no other.
        (contact.to_string() == text).then_some(contact)
    }
}

impl fmt::Display for Contact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{} via {}", self.node, self.system, self.outer)
    }
}

/// An outer address a tunnel can be sent to: not unspecified, multicast or loopback, port not 0.
fn usable_outer(a: &SocketAddr) -> bool {
    let ip = a.ip();
    a.port() != 0 && !ip.is_unspecified() && !ip.is_multicast() && !ip.is_loopback()
}

/// The app's name: its config prefix (`app.<name>.`) and its export in a composed node
/// (`app-<name>`).
pub const APP: &str = "bramble-node";

/// The most peer addresses a node dials.
pub const MAX_PEERS: usize = 64;

/// The node's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeConfig {
    /// Where links are accepted.
    pub listen: SocketAddr,
    /// The addresses this node dials, in the order given, without repeats.
    pub peers: Vec<SocketAddr>,
    /// The box runs on a battery or is otherwise short of power: the low power label in its node
    /// facts (decision 0031).
    pub low_power: bool,
    /// The box comes and goes, and may come back without what it held: the ephemeral label in
    /// its node facts (decision 0031).
    pub ephemeral: bool,
    /// The site the box says it is at, in its node facts.
    pub site: Option<bramble_facts::Site>,
    /// Where the store interface listens, if it is on.
    pub http: Option<SocketAddr>,
    /// Where the layer 7 router listens, if it is on.
    pub ingress: Option<SocketAddr>,
    /// Where this box's front relays to, if the box may hold its site's front (decision 0030).
    pub front: Option<std::net::SocketAddrV4>,
    /// This box's router's address on the link between boxes, and that link's prefix length.
    pub net_transit: Option<(Ipv6Addr, u8)>,
    /// Where this box's app replicas reach its store interface, if they are told.
    pub apps_store: Option<SocketAddr>,
    /// This box's system address and link port, if its host gave it one.
    pub system: Option<SocketAddrV6>,
    /// This box's outer address, if it is reachable from other sites.
    pub outer: Option<SocketAddr>,
    /// A reachable box to tunnel to, for a newcomer at another place.
    pub contact: Option<Contact>,
    /// The addresses the device config gives this box's interfaces, in the order found,
    /// without repeats. The node never dials them.
    pub own: Vec<IpAddr>,
    /// The box says itself on its LAN and hears the others (`discovery=mdns`, decision 0054).
    pub discovery: bool,
    /// Where the layer 7 router's out side listens for the box's own devices: the node's address
    /// on its system segment (decision 0067, section 13.4).
    pub http_out: Option<std::net::SocketAddrV4>,
    /// The box's HTTP edge device, which the node asks its fabric to start: the box's way out.
    pub http_edge: Option<SocketAddr>,
    /// The meeting device and its relay: the out side's one rule (decision 0067, section 13.5).
    pub meeting: Option<crate::forward::Rule>,
    /// This node meets for its place (decision 0067, section 12.2): it starts the place's
    /// meeting device and home router through its fabric at its boot.
    pub meet: bool,
}

impl NodeConfig {
    /// The pairs under `app.<APP>.` from a device's whole config, parsed.
    pub fn from_config(all: Vec<(String, String)>) -> Result<NodeConfig, ConfigError> {
        let prefix = format!("app.{APP}.");
        let own = own_addresses(&all);
        let mut keys: BTreeMap<String, String> = all
            .into_iter()
            .filter_map(|(k, v)| k.strip_prefix(&prefix).map(|k| (k.to_owned(), v)))
            .collect();
        let listen = match keys.remove("listen") {
            None => SocketAddr::from(([0, 0, 0, 0], 7000)),
            Some(v) => v
                .parse()
                .map_err(|_| ConfigError::invalid("listen", &v, ADDR))?,
        };
        let mut peers = Vec::new();
        if let Some(v) = keys.remove("peers") {
            for word in v.split(',').map(str::trim).filter(|w| !w.is_empty()) {
                let addr: SocketAddr = word
                    .parse()
                    .map_err(|_| ConfigError::invalid("peers", &v, PEERS))?;
                if !peers.contains(&addr) {
                    if peers.len() == MAX_PEERS {
                        return Err(ConfigError::invalid("peers", &v, PEERS));
                    }
                    peers.push(addr);
                }
            }
        }
        let mut yes_or_no = |key: &str| match keys.remove(key).as_deref() {
            None | Some("no") => Ok(false),
            Some("yes") => Ok(true),
            Some(v) => Err(ConfigError::invalid(key, v, "yes or no")),
        };
        let low_power = yes_or_no("low-power")?;
        let ephemeral = yes_or_no("ephemeral")?;
        let discovery = match keys.remove("discovery").as_deref() {
            None | Some("off") => false,
            Some("mdns") => true,
            Some(v) => return Err(ConfigError::invalid("discovery", v, "mdns or off")),
        };
        let site = match keys.remove("site") {
            None => None,
            Some(v) => Some(bramble_facts::Site::new(&v).ok_or_else(|| {
                ConfigError::invalid(
                    "site",
                    &v,
                    "a DNS label: 1 to 63 of a-z 0-9 -, no - at either end",
                )
            })?),
        };
        let http = match keys.remove("http") {
            None => None,
            Some(v) => {
                let at: SocketAddr = v
                    .parse()
                    .map_err(|_| ConfigError::invalid("http", &v, ADDR))?;
                if at == listen {
                    return Err(ConfigError::invalid(
                        "http",
                        &v,
                        "an address other than listen's",
                    ));
                }
                Some(at)
            }
        };
        let ingress = match keys.remove("ingress") {
            None => None,
            Some(v) => {
                let at: SocketAddr = v
                    .parse()
                    .map_err(|_| ConfigError::invalid("ingress", &v, ADDR))?;
                if at == listen || Some(at) == http {
                    return Err(ConfigError::invalid(
                        "ingress",
                        &v,
                        "an address other than listen's and http's",
                    ));
                }
                Some(at)
            }
        };
        let front = match keys.remove("front") {
            None => None,
            Some(v) => {
                let at: std::net::SocketAddrV4 = v
                    .parse()
                    .ok()
                    .filter(|a: &std::net::SocketAddrV4| !a.ip().is_unspecified() && a.port() != 0)
                    .ok_or_else(|| {
                        ConfigError::invalid(
                            "front",
                            &v,
                            "the layer 7 router as the front reaches it on the LAN, like 10.0.0.1:80",
                        )
                    })?;
                if ingress.is_none() {
                    return Err(ConfigError::invalid(
                        "front",
                        &v,
                        "a layer 7 router: set `ingress`",
                    ));
                }
                Some(at)
            }
        };
        let net_transit = match keys.remove("net-transit") {
            None => None,
            Some(v) => {
                let parsed = v.split_once('/').and_then(|(a, l)| {
                    let a: Ipv6Addr = a.parse().ok()?;
                    let l: u8 = l.parse().ok().filter(|l| (1..=128).contains(l))?;
                    let usable = !a.is_unspecified() && !a.is_multicast() && !a.is_loopback();
                    usable.then_some((a, l))
                });
                Some(parsed.ok_or_else(|| {
                    ConfigError::invalid(
                        "net-transit",
                        &v,
                        "an IPv6 address and a length, like fd00:1a::1:1/64",
                    )
                })?)
            }
        };
        let apps_store = match keys.remove("apps-store") {
            None => None,
            Some(v) => {
                let at: SocketAddr = v
                    .parse()
                    .ok()
                    .filter(|a: &SocketAddr| !a.ip().is_unspecified() && a.port() != 0)
                    .ok_or_else(|| {
                        ConfigError::invalid(
                            "apps-store",
                            &v,
                            "the store interface's address as replicas reach it, like [fd00:1a::1]:8080",
                        )
                    })?;
                if http.is_none() {
                    return Err(ConfigError::invalid(
                        "apps-store",
                        &v,
                        "a store interface: set `http` too",
                    ));
                }
                Some(at)
            }
        };
        let system = match keys.remove("system") {
            None => None,
            Some(v) => {
                let at: SocketAddrV6 = v
                    .parse()
                    .ok()
                    .filter(bramble_appnet::is_system)
                    .ok_or_else(|| {
                        ConfigError::invalid(
                            "system",
                            &v,
                            "an address and port in the system prefix, like [fd62:7261:6d00::1]:7000",
                        )
                    })?;
                if net_transit.is_none() {
                    return Err(ConfigError::invalid(
                        "system",
                        &v,
                        "a router: set `net-transit`",
                    ));
                }
                Some(at)
            }
        };
        let outer = match keys.remove("outer") {
            None => None,
            Some(v) => {
                let at = v.parse().ok().filter(usable_outer).ok_or_else(|| {
                    ConfigError::invalid("outer", &v, "an outer address like 203.0.113.1:6081")
                })?;
                if system.is_none() {
                    return Err(ConfigError::invalid(
                        "outer",
                        &v,
                        "a system address: set `system`",
                    ));
                }
                Some(at)
            }
        };
        let contact = match keys.remove("contact") {
            None => None,
            Some(v) => {
                let c = Contact::parse(&v).ok_or_else(|| {
                    ConfigError::invalid(
                        "contact",
                        &v,
                        "<64 hex digits>@[<system address>]:<port> via <outer address>",
                    )
                })?;
                if system.is_none() {
                    return Err(ConfigError::invalid(
                        "contact",
                        &v,
                        "a system address: set `system`",
                    ));
                }
                Some(c)
            }
        };
        let http_out = match keys.remove("http-out") {
            None => None,
            Some(v) => {
                let at: std::net::SocketAddrV4 = v
                    .parse()
                    .ok()
                    .filter(|a: &std::net::SocketAddrV4| a.ip().is_link_local() && a.port() != 0)
                    .ok_or_else(|| {
                        ConfigError::invalid(
                            "http-out",
                            &v,
                            "the node's address on its system segment, in 169.254.0.0/16, and a port, like 169.254.1.1:3128",
                        )
                    })?;
                Some(at)
            }
        };
        let http_edge = match keys.remove("http-edge") {
            None => None,
            Some(v) => {
                let at: SocketAddr = v
                    .parse()
                    .ok()
                    .filter(|a: &SocketAddr| crate::forward::on_system_segment(a.ip()))
                    .ok_or_else(|| {
                        ConfigError::invalid(
                            "http-edge",
                            &v,
                            "the HTTP edge device on the system segment, like 169.254.1.3:3128",
                        )
                    })?;
                if http_out.is_none() {
                    return Err(ConfigError::invalid(
                        "http-edge",
                        &v,
                        "an out side: set `http-out`",
                    ));
                }
                Some(at)
            }
        };
        let meeting = match keys.remove("meeting") {
            None => None,
            Some(v) => {
                let rule = crate::forward::Rule::parse(&v)
                    .filter(|r| {
                        crate::forward::on_system_segment(r.device)
                            && r.prefix == "/"
                            && crate::forward::relay_scheme_allowed(r.scheme, &r.host)
                    })
                    .ok_or_else(|| {
                        ConfigError::invalid(
                            "meeting",
                            &v,
                            "the meeting device's address and its relay's https URL (plain http only at a loopback host), like 169.254.1.2 https://relay.example",
                        )
                    })?;
                if http_out.is_none() {
                    return Err(ConfigError::invalid(
                        "meeting",
                        &v,
                        "an out side: set `http-out`",
                    ));
                }
                Some(rule)
            }
        };
        let meet = match keys.remove("meet").as_deref() {
            None | Some("off") => false,
            Some("on") => {
                if meeting.is_none() || outer.is_none() {
                    return Err(ConfigError::invalid(
                        "meet",
                        "on",
                        "the meeting's rule and the place's outer address: set `meeting` and `outer`",
                    ));
                }
                true
            }
            Some(v) => return Err(ConfigError::invalid("meet", v, "`on` or `off`")),
        };
        match keys.into_keys().next() {
            Some(key) => Err(ConfigError(format!("{key}: not a key of the node"))),
            None => Ok(NodeConfig {
                http_out,
                http_edge,
                meeting,
                meet,
                listen,
                peers,
                low_power,
                ephemeral,
                site,
                http,
                ingress,
                front,
                net_transit,
                apps_store,
                system,
                outer,
                contact,
                own,
                discovery,
            }),
        }
    }
}

/// The addresses a device config gives its interfaces: the values of `ipv4`, `ipv6`,
/// `port<n>.ipv4` and `port<n>.ipv6`, as `addr/len` or `addr`. A value that does not parse is
/// the netstack's to refuse; it is skipped here.
fn own_addresses(all: &[(String, String)]) -> Vec<IpAddr> {
    let mut own = Vec::new();
    for (key, value) in all {
        let family = match key.split_once('.') {
            None => key.as_str(),
            Some((port, family))
                if port
                    .strip_prefix("port")
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) =>
            {
                family
            }
            Some(_) => continue,
        };
        if family != "ipv4" && family != "ipv6" {
            continue;
        }
        let addr = value.split_once('/').map_or(value.as_str(), |(a, _)| a);
        if let Ok(ip) = addr.trim().parse::<IpAddr>()
            && ip.is_ipv4() == (family == "ipv4")
            && !own.contains(&ip)
        {
            own.push(ip);
        }
    }
    own
}

const ADDR: &str = "a socket address like 0.0.0.0:7000";
const PEERS: &str =
    "up to 64 socket addresses separated by commas, like 10.0.0.1:7000,10.0.0.2:7000";

/// A config value that cannot be used. The node reports it and `run` returns an error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigError(String);

impl ConfigError {
    fn invalid(key: &str, value: &str, expected: &str) -> Self {
        ConfigError(format!("{key}={value:?}: expected {expected}"))
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "config app.{APP}.{}", self.0)
    }
}

impl std::error::Error for ConfigError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(p: &[(&str, &str)]) -> Vec<(String, String)> {
        p.iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn defaults_and_peers() {
        assert_eq!(
            NodeConfig::from_config(pairs(&[("ipv4", "10.0.0.1/24")])),
            Ok(NodeConfig {
                listen: "0.0.0.0:7000".parse().unwrap(),
                peers: vec![],
                low_power: false,
                ephemeral: false,
                site: None,
                http: None,
                ingress: None,
                front: None,
                net_transit: None,
                apps_store: None,
                system: None,
                outer: None,
                contact: None,
                own: vec!["10.0.0.1".parse().unwrap()],
                discovery: false,
                http_out: None,
                http_edge: None,
                meeting: None,
                meet: false,
            })
        );
        assert_eq!(
            NodeConfig::from_config(pairs(&[
                ("app.bramble-node.listen", "0.0.0.0:9"),
                (
                    "app.bramble-node.peers",
                    "10.0.0.1:9, 10.0.0.2:9,10.0.0.1:9,"
                ),
                ("app.bramble-node.low-power", "yes"),
                ("app.bramble-node.site", "cabin-2"),
                ("app.bramble-node.http", "0.0.0.0:8080"),
                ("app.bramble-node.ingress", "0.0.0.0:80"),
                ("app.bramble-node.net-transit", "fd00:1a::1:1/64"),
                ("app.bramble-node.apps-store", "[fd00:1a::1]:8080"),
            ])),
            Ok(NodeConfig {
                listen: "0.0.0.0:9".parse().unwrap(),
                peers: vec!["10.0.0.1:9".parse().unwrap(), "10.0.0.2:9".parse().unwrap()],
                low_power: true,
                ephemeral: false,
                site: bramble_facts::Site::new("cabin-2"),
                http: Some("0.0.0.0:8080".parse().unwrap()),
                ingress: Some("0.0.0.0:80".parse().unwrap()),
                front: None,
                net_transit: Some(("fd00:1a::1:1".parse().unwrap(), 64)),
                apps_store: Some("[fd00:1a::1]:8080".parse().unwrap()),
                system: None,
                outer: None,
                contact: None,
                own: vec![],
                discovery: false,
                http_out: None,
                http_edge: None,
                meeting: None,
                meet: false,
            })
        );
    }

    #[test]
    fn own_addresses_come_from_the_interfaces() {
        let c = NodeConfig::from_config(pairs(&[
            ("ipv4", "10.0.0.1/24"),
            ("ipv6", "fd00:1a::1/64"),
            ("port1.ipv6", "fd62:7261:6d00::1/128"),
            ("port1.ipv4", "10.0.0.1/24"),
            ("port2.mac", "02:00:00:00:00:01"),
            ("ipv6-gateway", "fd00:1a::1:1"),
            ("portx.ipv4", "10.9.9.9/24"),
            ("ipv4", "not an address"),
        ]))
        .unwrap();
        let want: Vec<IpAddr> = ["10.0.0.1", "fd00:1a::1", "fd62:7261:6d00::1"]
            .iter()
            .map(|a| a.parse().unwrap())
            .collect();
        assert_eq!(c.own, want);
    }

    fn node_hex() -> String {
        bramble_membership::SecretKey::from_bytes(&[3; 32])
            .node_id()
            .to_string()
    }

    #[test]
    fn a_node_meets_with_its_rule_and_its_outer_address() {
        let base = [
            ("ipv4", "10.0.0.1/24"),
            ("port1.ipv4", "169.254.1.1/24"),
            ("app.bramble-node.net-transit", "fd00:1a::1:1/64"),
            ("app.bramble-node.system", "[fd62:7261:6d00::1]:7000"),
            ("app.bramble-node.http-out", "169.254.1.1:3128"),
            (
                "app.bramble-node.meeting",
                "169.254.1.2 https://relay.example",
            ),
        ];
        let with = |extra: &[(&'static str, &'static str)]| {
            let mut all = base.to_vec();
            all.extend_from_slice(extra);
            NodeConfig::from_config(pairs(&all))
        };
        let on = [
            ("app.bramble-node.outer", "198.18.0.1:6081"),
            ("app.bramble-node.meet", "on"),
        ];
        assert!(with(&on).unwrap().meet);
        assert!(!with(&on[..1]).unwrap().meet);
        // Without its outer address, or without the rule, or a word that is not `on`: refused.
        assert!(with(&[("app.bramble-node.meet", "on")]).is_err());
        let mut no_rule = base[..5].to_vec();
        no_rule.extend_from_slice(&on);
        assert!(NodeConfig::from_config(pairs(&no_rule)).is_err());
        assert!(
            with(&[
                ("app.bramble-node.outer", "198.18.0.1:6081"),
                ("app.bramble-node.meet", "yes")
            ])
            .is_err()
        );
    }

    #[test]
    fn system_outer_and_contact() {
        let contact = format!(
            "{}@[fd62:7261:6d00::1]:7000 via 203.0.113.1:6081",
            node_hex()
        );
        let c = NodeConfig::from_config(pairs(&[
            ("app.bramble-node.net-transit", "fd00:1a::1:1/64"),
            ("app.bramble-node.system", "[fd62:7261:6d00::2]:7000"),
            ("app.bramble-node.outer", "203.0.113.2:6081"),
            ("app.bramble-node.contact", &contact),
        ]))
        .unwrap();
        assert_eq!(c.system, Some("[fd62:7261:6d00::2]:7000".parse().unwrap()));
        assert_eq!(c.outer, Some("203.0.113.2:6081".parse().unwrap()));
        let parsed = c.contact.unwrap();
        assert_eq!(parsed.to_string(), contact, "the text round-trips");
        assert_eq!(parsed.outer, "203.0.113.1:6081".parse().unwrap());
        assert_eq!(parsed.system, "[fd62:7261:6d00::1]:7000".parse().unwrap());
        let v6 = format!(
            "{}@[fd62:7261:6d00::1]:7000 via [2001:db8::1]:6081",
            node_hex()
        );
        assert!(Contact::parse(&v6).is_some());
        let h = node_hex();
        for bad in [
            format!("{h}[fd62:7261:6d00::1]:7000 via 203.0.113.1:6081"),
            format!("{h}@[fd62:7261:6d00::1]:7000 via 203.0.113.1:0"),
            format!("{h}@[fd62:7261:6d00::1]:7000 via 0.0.0.0:6081"),
            format!("{h}@[fd62:7261:6d00::1]:7000 via 203.0.113.1"),
            format!("{h}@[fd62:7261:6d00::1]:7000  via 203.0.113.1:6081"),
            format!("{h}@[fd62:7261:6d00::1]:7000"),
            format!("{h}@[fd00:1a::1]:7000 via 203.0.113.1:6081"),
            format!("{h}@[fd62:7261:6d00::1]:0 via 203.0.113.1:6081"),
            format!("{h}@[fd62:7261:6d00:0::1]:7000 via 203.0.113.1:6081"),
            format!(
                "{}@[fd62:7261:6d00::1]:7000 via 203.0.113.1:6081",
                h.to_uppercase()
            ),
            format!("{}@[fd62:7261:6d00::1]:7000 via 203.0.113.1:6081", &h[2..]),
            "é".repeat(32) + "@[fd62:7261:6d00::1]:7000 via 203.0.113.1:6081",
            String::new(),
        ] {
            assert_eq!(Contact::parse(&bad), None, "{bad}");
        }
    }

    #[test]
    fn errors_name_the_key() {
        let many: Vec<String> = (1..=65).map(|i| format!("10.0.1.{i}:9")).collect();
        let many = many.join(",");
        for (p, needle) in [
            (vec![("app.bramble-node.listen", "x")], "listen=\"x\""),
            (vec![("app.bramble-node.peers", "10.0.0.1")], "peers="),
            (vec![("app.bramble-node.peers", many.as_str())], "peers="),
            (vec![("app.bramble-node.role", "beacon")], "role: not a key"),
            (vec![("app.bramble-node.ephemeral", "maybe")], "ephemeral="),
            (vec![("app.bramble-node.site", "Home")], "site="),
            (vec![("app.bramble-node.site", "")], "site="),
            (vec![("app.bramble-node.http", "8080")], "http="),
            (
                vec![("app.bramble-node.front", "10.0.0.1:80")],
                "set `ingress`",
            ),
            (
                vec![
                    ("app.bramble-node.ingress", "0.0.0.0:80"),
                    ("app.bramble-node.front", "[fd00::1]:80"),
                ],
                "front=",
            ),
            (vec![("app.bramble-node.http", "0.0.0.0:7000")], "http="),
            (
                vec![("app.bramble-node.ingress", "0.0.0.0:7000")],
                "ingress=",
            ),
            (
                vec![("app.bramble-node.net-transit", "fd00::1")],
                "net-transit=",
            ),
            (
                vec![("app.bramble-node.net-transit", "10.0.0.1/24")],
                "net-transit=",
            ),
            (
                vec![("app.bramble-node.net-transit", "ff02::1/64")],
                "net-transit=",
            ),
            (
                vec![("app.bramble-node.apps-store", "[fd00:1a::1]:8080")],
                "set `http` too",
            ),
            (
                vec![
                    ("app.bramble-node.http", "[::]:8080"),
                    ("app.bramble-node.apps-store", "[::]:8080"),
                ],
                "apps-store=",
            ),
            (
                vec![("app.bramble-node.outer", "203.0.113.1:6081")],
                "set `system`",
            ),
            (
                vec![("app.bramble-node.system", "[fd62:7261:6d00::1]:7000")],
                "set `net-transit`",
            ),
            (
                vec![
                    ("app.bramble-node.net-transit", "fd00:1a::1:1/64"),
                    ("app.bramble-node.system", "[fd00:1a::1]:7000"),
                ],
                "system=",
            ),
            (
                vec![
                    ("app.bramble-node.net-transit", "fd00:1a::1:1/64"),
                    ("app.bramble-node.system", "[fd62:7261:6d00::1]:7000"),
                    ("app.bramble-node.outer", "203.0.113.1"),
                ],
                "outer=",
            ),
            (
                vec![
                    ("app.bramble-node.net-transit", "fd00:1a::1:1/64"),
                    ("app.bramble-node.system", "[fd62:7261:6d00::1]:7000"),
                    ("app.bramble-node.contact", "x@203.0.113.1:6081"),
                ],
                "contact=",
            ),
        ] {
            let err = NodeConfig::from_config(pairs(&p)).unwrap_err().to_string();
            assert!(err.contains(needle), "{err:?} lacks {needle:?}");
            assert!(err.starts_with("config app.bramble-node."), "{err}");
        }
    }
}
