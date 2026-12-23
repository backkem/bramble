//! The app network's records in the shared map, and the one place their bytes are defined: each
//! box's network (its app subnet, and where packets for it go) and each app replica's endpoint.
//!
//! # Addresses
//!
//! A mesh's apps live on an IPv6 network of their own inside the unique local range (`fd00::/8`):
//!
//! ```text
//!  fd · 40 bits of SHA-256(mesh id)          the mesh's prefix, /48        mesh_prefix
//!     · 48 bits of SHA-256(mesh id, node id) one box's app subnet, /96     box_subnet
//!     · 32 bits                              a device on that box's app segment, chosen by
//!                                            the box alone (its router is host 1)
//! ```
//!
//! No box asks another for anything: every box derives its own subnet, and any box can
//! derive every other's. Two boxes of one mesh draw the same 48 bits with a probability of
//! about n²/2⁴⁹ for n boxes (about 2·10⁻¹¹ for a hundred); a box that reads two network
//! records naming one subnet routes to neither ([`conflicts`]), so a collision is seen, never
//! mis-routed. The 40 bits of the mesh are RFC 4193's global id; the subnet is not RFC 4193's
//! 16-bit subnet id with a 64-bit interface id, because a box's devices are given their
//! addresses (no SLAAC) and 48 bits make a collision between boxes negligible.
//!
//! # Records
//!
//! Both live under owned keys of the box they describe (`0x00`, the node id, then a name), so
//! only that box writes them, as `bramble-facts`' record does:
//!
//! ```text
//!  key  0x00 · node id · "net"                     the box's network
//!  net  = version (u8, 2) · subnet length (u8) · subnet (16 bytes, host bits zero)
//!         · transit (16 bytes): the address of the box's router on the link between boxes,
//!           where every other box sends packets for the subnet
//!         · system (u8: 0 none, 1 one follows) · [address (16 bytes) · port (u16, BE)]: where
//!           the box's node takes links on the system network (in `system_prefix`)
//!
//!  key  0x00 · node id · "ep/" · app · "/" · replica   one replica of an app, on that box
//!  endpoint = version (u8, 2) · kind (u8: 1 http, 2 socket) · address (16 bytes) · port (u16, BE)
//!             · incarnation (u64, BE): the publishing box's, when it wrote the record
//!             · template (u8: 0 none, 1 one follows) · [the template id (32 bytes)]
//! ```
//!
//! A box at a site of its own also says where it can be reached from other sites, in its
//! **reach record** ([`Reach`], key `0x00 · node id · "reach"`, decision 0025).
//!
//! A site has a **service address** for visitors on its LAN, under the shared key `front/<site>`
//! ([`ServiceAddress`], decision 0030), and a **front** that holds it: its MAC ([`front_mac`]) and
//! which box holds it ([`front_holder`]) are derived, the same on every box.
//!
//! App and replica names are DNS labels in lower case ([`Name`]). Canonical: one encoding per
//! value, exact lengths, and decoding refuses anything else; never panics.
//!
//! **Whose replica.** The app reconciler publishes one endpoint per box and app, under the
//! replica name [`MANAGED`], with the template id of the replica it names. Replicas placed by
//! hand (`endpoint-put`) use any other name and carry no template. Every endpoint carries the
//! incarnation of the box that wrote it, so a reader can tell a record from an earlier boot of
//! its box (its replica is gone with that boot) from a current one.
//!
//! ```
//! use bramble_appnet::{Endpoint, Kind, Name};
//!
//! let web = Name::new("web").unwrap();
//! let one = Name::new("web-1").unwrap();
//! assert_eq!(bramble_appnet::endpoint_name(&web, &one), b"ep/web/web-1");
//! let ep = Endpoint::new(Kind::Http, "fd00::1:100".parse().unwrap(), 80, 3)
//!     .unwrap()
//!     .with_template([7; 32]);
//! assert_eq!(Endpoint::decode(&ep.encode()), Ok(ep));
//! assert_eq!(ep.template(), Some([7; 32]));
//! ```
#![no_std]
#![deny(missing_docs)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects
    )
)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::net::{Ipv6Addr, SocketAddrV6};

use bramble_keys::NodeId;
use sha2::{Digest, Sha256};

mod front;
mod reach;
pub use front::{
    CLAIM_VERSION, Candidate, FRONT_PREFIX, FRONT_VERSION, FrontClaim, ServiceAddress, claim_key,
    claim_owner, front_holder, front_key, front_mac, front_rank, front_ranking, front_site,
};
pub use reach::{
    MAX_OUTER, Outer, REACH, REACH_VERSION, Reach, pair_tunnel_id, reach_key, reach_owner,
};

/// The only version of the network record this crate writes and reads. Version 1 (34 bytes,
/// without the system address) is no longer read.
pub const NET_VERSION: u8 = 2;

/// The only version of the endpoint record this crate writes and reads. Version 1 (20 bytes,
/// without incarnation or template) is no longer read.
pub const ENDPOINT_VERSION: u8 = 2;

/// The replica name of the endpoint the app reconciler publishes for an app on its box: one per
/// box and app, `ep/<app>/managed`.
pub const MANAGED: &str = "managed";

/// The length of a mesh's prefix.
pub const MESH_PREFIX_LEN: u8 = 48;

/// The length of a box's app subnet.
pub const SUBNET_LEN: u8 = 96;

/// The length of the system network's prefix.
pub const SYSTEM_PREFIX_LEN: u8 = 48;

/// The name of a box's network record after its owner's prefix.
pub const NET: &[u8] = b"net";

/// What every endpoint name starts with after its owner's prefix.
pub const ENDPOINTS: &[u8] = b"ep/";

/// The longest app or replica name, in bytes: a DNS label.
pub const MAX_NAME: usize = 63;

/// The length of a network record without a system address (53 with one).
const NET_LEN: usize = 2 + 16 + 16 + 1;

/// The length of an endpoint record with a template (29 without).
const ENDPOINT_LEN: usize = 2 + 16 + 2 + 8 + 1 + 32;

/// The bytes before an owned key's name: the marker and the owner's id.
const OWNED_HEAD: usize = 33;

/// The domain of the hash that draws a mesh's prefix.
const MESH_DOMAIN: &[u8] = b"bramble-appnet mesh\0";

/// The domain of the hash that draws a box's subnet.
const BOX_DOMAIN: &[u8] = b"bramble-appnet box\0";

/// The domain of the hash that draws a box's entry tunnel id.
const ENTRY_DOMAIN: &[u8] = b"bramble-appnet entry tunnel\0";

/// The largest tunnel id: a Geneve VNI has 24 bits.
pub const MAX_TUNNEL_ID: u32 = 0x00ff_ffff;

/// An IPv6 prefix: an address whose bits past `len` are zero, and its length.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Prefix {
    address: Ipv6Addr,
    len: u8,
}

impl Prefix {
    /// The prefix of `address` and `len`; `None` if `len` is over 128 or a bit past it is set.
    pub fn new(address: Ipv6Addr, len: u8) -> Option<Self> {
        let p = Prefix { address, len };
        (len <= 128 && p.masked() == address.to_bits()).then_some(p)
    }

    /// The prefix's first address (every host bit zero).
    pub fn address(&self) -> Ipv6Addr {
        self.address
    }

    /// Its length in bits.
    pub fn len(&self) -> u8 {
        self.len
    }

    /// Whether the prefix is `::/0`, the whole space.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Whether `address` lies in the prefix.
    pub fn contains(&self, address: Ipv6Addr) -> bool {
        (address.to_bits() & mask(self.len)) == self.address.to_bits()
    }

    /// Whether two prefixes share any address: one holds the other.
    pub fn overlaps(&self, other: &Prefix) -> bool {
        self.contains(other.address) || other.contains(self.address)
    }

    /// Host `n` of the prefix: its first address plus `n`; `None` if `n` does not fit in the
    /// host bits. Host 1 of a box's subnet is its router.
    pub fn host(&self, n: u32) -> Option<Ipv6Addr> {
        let n = u128::from(n);
        let room = !mask(self.len);
        (n <= room).then(|| Ipv6Addr::from_bits(self.address.to_bits() | n))
    }

    fn masked(&self) -> u128 {
        self.address.to_bits() & mask(self.len)
    }
}

fn mask(len: u8) -> u128 {
    match len {
        0 => 0,
        l => u128::MAX
            .checked_shl(128u32.saturating_sub(u32::from(l)))
            .unwrap_or(0),
    }
}

impl fmt::Display for Prefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.address, self.len)
    }
}

impl fmt::Debug for Prefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Prefix({self})")
    }
}

/// The prefix of every app subnet of the mesh whose id is `mesh`: `fd` and 40 bits of SHA-256 over
/// a domain and the mesh id, a /48.
pub fn mesh_prefix(mesh: &[u8; 32]) -> Prefix {
    prefix_of(mesh)
}

/// The app subnet of the box `node` in the mesh whose id is `mesh`: the mesh's prefix and 48 bits
/// of SHA-256 over a domain, the mesh id and the node id, a /96. The same on every box that knows
/// both ids.
pub fn box_subnet(mesh: &[u8; 32], node: &NodeId) -> Prefix {
    subnet_of(mesh, node.as_bytes())
}

/// The id of the entry tunnel of the box `node` (decision 0019): the tunnel a reachable box
/// keeps waiting on its router for newcomers, which a newcomer given that box's node id adds
/// at its end. The first 24 bits of SHA-256 over a domain and the node id, as a big-endian
/// number; 1 if they are all zero (a tunnel id is never 0). Mesh-independent, so a newcomer
/// that knows only the box's node id can compute it.
pub fn entry_tunnel_id(node: &NodeId) -> u32 {
    entry_id_of(node.as_bytes())
}

fn entry_id_of(node: &[u8; 32]) -> u32 {
    let h = Sha256::new()
        .chain_update(ENTRY_DOMAIN)
        .chain_update(node)
        .finalize();
    let id = h
        .iter()
        .take(3)
        .fold(0u32, |id, b| (id << 8) | u32::from(*b));
    id.max(1)
}

fn prefix_of(mesh: &[u8; 32]) -> Prefix {
    let h = Sha256::new()
        .chain_update(MESH_DOMAIN)
        .chain_update(mesh)
        .finalize();
    let mut a = [0u8; 16];
    a[0] = 0xfd;
    for (to, from) in a.iter_mut().skip(1).zip(h.iter().take(5)) {
        *to = *from;
    }
    Prefix {
        address: Ipv6Addr::from(a),
        len: MESH_PREFIX_LEN,
    }
}

fn subnet_of(mesh: &[u8; 32], node: &[u8; 32]) -> Prefix {
    let mut a = prefix_of(mesh).address.octets();
    let h = Sha256::new()
        .chain_update(BOX_DOMAIN)
        .chain_update(mesh)
        .chain_update(node)
        .finalize();
    for (to, from) in a.iter_mut().skip(6).zip(h.iter().take(6)) {
        *to = *from;
    }
    Prefix {
        address: Ipv6Addr::from(a),
        len: SUBNET_LEN,
    }
}

/// An app's or a replica's name: a DNS label in lower case, 1 to [`MAX_NAME`] bytes of `a-z`,
/// `0-9` and `-`, neither starting nor ending with `-`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Name(String);

impl Name {
    /// The name, if `text` is one.
    pub fn new(text: &str) -> Option<Self> {
        let b = text.as_bytes();
        let ok = !b.is_empty()
            && b.len() <= MAX_NAME
            && b.iter()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
            && b.first() != Some(&b'-')
            && b.last() != Some(&b'-');
        ok.then(|| Name(String::from(text)))
    }

    /// The name as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Name({})", self.0)
    }
}

/// `owner`'s owned key with `name`: `0x00`, the node id, the name.
fn owned(owner: &NodeId, name: &[u8]) -> Vec<u8> {
    let mut key = Vec::with_capacity(OWNED_HEAD.saturating_add(name.len()));
    key.push(0);
    key.extend_from_slice(owner.as_bytes());
    key.extend_from_slice(name);
    key
}

/// The owner and the name of an owned key.
fn split_owned(key: &[u8]) -> Option<(NodeId, &[u8])> {
    let rest = key.strip_prefix(&[0])?;
    let (id, name) = rest.split_first_chunk::<32>()?;
    Some((NodeId::from_bytes(*id).ok()?, name))
}

/// The key of `owner`'s network record in the shared map: `0x00`, its node id, `net`.
pub fn net_key(owner: &NodeId) -> Vec<u8> {
    owned(owner, NET)
}

/// The node whose network record lives under `key`, if `key` is a network key.
pub fn net_owner(key: &[u8]) -> Option<NodeId> {
    let (owner, name) = split_owned(key)?;
    (name == NET).then_some(owner)
}

/// The name of an endpoint under its owner's prefix: `ep/`, the app, `/`, the replica (at most
/// 130 bytes, well within the shared map's names).
pub fn endpoint_name(app: &Name, replica: &Name) -> Vec<u8> {
    let mut name = Vec::with_capacity(
        ENDPOINTS
            .len()
            .saturating_add(app.0.len())
            .saturating_add(1)
            .saturating_add(replica.0.len()),
    );
    name.extend_from_slice(ENDPOINTS);
    name.extend_from_slice(app.0.as_bytes());
    name.push(b'/');
    name.extend_from_slice(replica.0.as_bytes());
    name
}

/// The key of `owner`'s endpoint of `app` called `replica`.
pub fn endpoint_key(owner: &NodeId, app: &Name, replica: &Name) -> Vec<u8> {
    owned(owner, &endpoint_name(app, replica))
}

/// The owner, app and replica an endpoint key names, if `key` is one.
pub fn endpoint_of(key: &[u8]) -> Option<(NodeId, Name, Name)> {
    let (owner, name) = split_owned(key)?;
    let rest = core::str::from_utf8(name.strip_prefix(ENDPOINTS)?).ok()?;
    let (app, replica) = rest.split_once('/')?;
    Some((owner, Name::new(app)?, Name::new(replica)?))
}

/// What a box says about its network: its app subnet, where every other box sends packets for
/// it, and, if its host gave it one, its node's system address (decision 0019).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Net {
    subnet: Prefix,
    transit: Ipv6Addr,
    system: Option<SocketAddrV6>,
}

impl Net {
    /// A network record without a system address; `None` if `transit` is unspecified,
    /// multicast or inside `subnet`.
    pub fn new(subnet: Prefix, transit: Ipv6Addr) -> Option<Self> {
        let ok = !transit.is_unspecified() && !transit.is_multicast() && !subnet.contains(transit);
        ok.then_some(Net {
            subnet,
            transit,
            system: None,
        })
    }

    /// The same record naming the node's system address and link port; `None` if the address
    /// is not in [`system_prefix`], or the port is 0, or it has a flow label or scope.
    pub fn with_system(self, system: SocketAddrV6) -> Option<Self> {
        is_system(&system).then_some(Net {
            system: Some(system),
            ..self
        })
    }

    /// The box's app subnet.
    pub fn subnet(&self) -> Prefix {
        self.subnet
    }

    /// The address of the box's router on the link between boxes.
    pub fn transit(&self) -> Ipv6Addr {
        self.transit
    }

    /// Where the box's node takes links on the system network, if it said.
    pub fn system(&self) -> Option<SocketAddrV6> {
        self.system
    }

    /// The record's bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(NET_LEN + 18);
        out.push(NET_VERSION);
        out.push(self.subnet.len);
        out.extend_from_slice(&self.subnet.address.octets());
        out.extend_from_slice(&self.transit.octets());
        match self.system {
            None => out.push(0),
            Some(s) => {
                out.push(1);
                out.extend_from_slice(&s.ip().octets());
                out.extend_from_slice(&s.port().to_be_bytes());
            }
        }
        out
    }

    /// Reads a record. Refuses another version, a length that is not exact, a subnet with host
    /// bits set, a transit address [`Net::new`] refuses, a marker other than 0 or 1, and a
    /// system address [`Net::with_system`] refuses.
    pub fn decode(bytes: &[u8]) -> Result<Self, Malformed> {
        let [version, len, rest @ ..] = bytes else {
            return Err(Malformed);
        };
        if *version != NET_VERSION {
            return Err(Malformed);
        }
        let (subnet, rest) = rest.split_first_chunk::<16>().ok_or(Malformed)?;
        let (transit, rest) = rest.split_first_chunk::<16>().ok_or(Malformed)?;
        let subnet = Prefix::new(Ipv6Addr::from(*subnet), *len).ok_or(Malformed)?;
        let net = Net::new(subnet, Ipv6Addr::from(*transit)).ok_or(Malformed)?;
        match rest {
            [0] => Ok(net),
            [1, system @ ..] => {
                let (address, port) = system.split_first_chunk::<16>().ok_or(Malformed)?;
                let port: [u8; 2] = (*port).try_into().map_err(|_| Malformed)?;
                let system =
                    SocketAddrV6::new(Ipv6Addr::from(*address), u16::from_be_bytes(port), 0, 0);
                net.with_system(system).ok_or(Malformed)
            }
            _ => Err(Malformed),
        }
    }
}

/// The prefix of the system network (decision 0019): where boxes' nodes take links from other
/// sites, apart from the app network. A fixed unique local /48 chosen for Bramble; each box's
/// host gives its node one address in it.
pub fn system_prefix() -> Prefix {
    Prefix {
        address: Ipv6Addr::new(0xfd62, 0x7261, 0x6d00, 0, 0, 0, 0, 0),
        len: SYSTEM_PREFIX_LEN,
    }
}

/// Whether `system` can be a node's system address and link port: in [`system_prefix`], not
/// the prefix's own address, port not 0, no flow label or scope.
pub fn is_system(system: &SocketAddrV6) -> bool {
    let prefix = system_prefix();
    prefix.contains(*system.ip())
        && *system.ip() != prefix.address
        && system.port() != 0
        && system.flowinfo() == 0
        && system.scope_id() == 0
}

/// The members whose network records name the same system address as another's, by node id:
/// each is printed and left as it is (decision 0019).
pub fn system_conflicts(nets: &[(NodeId, Net)]) -> Vec<NodeId> {
    let mut out = Vec::new();
    for (a, na) in nets {
        let Some(sa) = na.system else {
            continue;
        };
        let clash = nets
            .iter()
            .any(|(b, nb)| b != a && nb.system.is_some_and(|sb| sb.ip() == sa.ip()));
        if clash && !out.contains(a) {
            out.push(*a);
        }
    }
    out.sort();
    out
}
/// What an endpoint serves.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[non_exhaustive]
pub enum Kind {
    /// HTTP/1.1 requests: the layer 7 router sends requests for the app here.
    Http,
    /// Something else over sockets: published for layer 3, never chosen by the layer 7 router.
    Socket,
}

impl Kind {
    fn byte(self) -> u8 {
        match self {
            Kind::Http => 1,
            Kind::Socket => 2,
        }
    }

    fn of(byte: u8) -> Option<Self> {
        match byte {
            1 => Some(Kind::Http),
            2 => Some(Kind::Socket),
            _ => None,
        }
    }
}

/// One replica of an app: what it serves, where, which boot of its box wrote it, and, for a
/// replica the reconciler runs, its template.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Endpoint {
    kind: Kind,
    address: Ipv6Addr,
    port: u16,
    incarnation: u64,
    template: Option<[u8; 32]>,
}

impl Endpoint {
    /// An endpoint written in its box's `incarnation`, without a template; `None` for port 0
    /// or an address that is unspecified, loopback or multicast.
    pub fn new(kind: Kind, address: Ipv6Addr, port: u16, incarnation: u64) -> Option<Self> {
        let ok = port != 0
            && !address.is_unspecified()
            && !address.is_loopback()
            && !address.is_multicast();
        ok.then_some(Endpoint {
            kind,
            address,
            port,
            incarnation,
            template: None,
        })
    }

    /// The same endpoint, naming a replica of the template `id` (as the app reconciler
    /// publishes it).
    pub fn with_template(self, id: [u8; 32]) -> Self {
        Endpoint {
            template: Some(id),
            ..self
        }
    }

    /// The incarnation of the box that wrote it (gossip's, raised at every boot).
    pub fn incarnation(&self) -> u64 {
        self.incarnation
    }

    /// The template id of the replica it names, if the app reconciler published it.
    pub fn template(&self) -> Option<[u8; 32]> {
        self.template
    }

    /// What it serves.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Its address: on its box's app segment, inside the box's subnet.
    pub fn address(&self) -> Ipv6Addr {
        self.address
    }

    /// Its port.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The record's bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(ENDPOINT_LEN);
        out.push(ENDPOINT_VERSION);
        out.push(self.kind.byte());
        out.extend_from_slice(&self.address.octets());
        out.extend_from_slice(&self.port.to_be_bytes());
        out.extend_from_slice(&self.incarnation.to_be_bytes());
        match &self.template {
            None => out.push(0),
            Some(id) => {
                out.push(1);
                out.extend_from_slice(id);
            }
        }
        out
    }

    /// Reads a record. Refuses another version, an unknown kind, a template marker other than 0
    /// or 1, a length that is not exact, and what [`Endpoint::new`] refuses.
    pub fn decode(bytes: &[u8]) -> Result<Self, Malformed> {
        let [version, kind, rest @ ..] = bytes else {
            return Err(Malformed);
        };
        let (address, rest) = rest.split_first_chunk::<16>().ok_or(Malformed)?;
        let (port, rest) = rest.split_first_chunk::<2>().ok_or(Malformed)?;
        let (incarnation, rest) = rest.split_first_chunk::<8>().ok_or(Malformed)?;
        let (marker, rest) = rest.split_first().ok_or(Malformed)?;
        if *version != ENDPOINT_VERSION {
            return Err(Malformed);
        }
        let template = match (marker, rest) {
            (0, []) => None,
            (1, id) => Some(<[u8; 32]>::try_from(id).map_err(|_| Malformed)?),
            _ => return Err(Malformed),
        };
        let kind = Kind::of(*kind).ok_or(Malformed)?;
        let ep = Endpoint::new(
            kind,
            Ipv6Addr::from(*address),
            u16::from_be_bytes(*port),
            u64::from_be_bytes(*incarnation),
        )
        .ok_or(Malformed)?;
        Ok(Endpoint { template, ..ep })
    }
}

/// The subnets that more than one box's record names (or that overlap), each with every box that
/// names it: a box routes to none of them. `nets` are `(owner, record)` pairs, in any order.
pub fn conflicts(nets: &[(NodeId, Net)]) -> Vec<NodeId> {
    let mut out: Vec<NodeId> = Vec::new();
    for (i, (a, na)) in nets.iter().enumerate() {
        for (b, nb) in nets.iter().skip(i.saturating_add(1)) {
            if a != b && na.subnet.overlaps(&nb.subnet) {
                for id in [*a, *b] {
                    if !out.contains(&id) {
                        out.push(id);
                    }
                }
            }
        }
    }
    out.sort();
    out
}

/// A record that is not one of this version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed;

impl fmt::Display for Malformed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not an app network record of this crate's version")
    }
}

impl core::error::Error for Malformed {}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use alloc::string::ToString;
    use alloc::vec;
    use bramble_keys::SecretKey;
    use proptest::prelude::*;

    fn id(n: u8) -> NodeId {
        SecretKey::from_bytes(&[n; 32]).node_id()
    }

    fn v6(text: &str) -> Ipv6Addr {
        text.parse().unwrap()
    }

    /// SHA-256 values computed apart from this crate, for mesh `[7; 32]` and node `[9; 32]`.
    #[test]
    fn golden_addresses() {
        let p = prefix_of(&[7; 32]);
        assert_eq!(p.to_string(), "fd44:4174:2d57::/48");
        let s = subnet_of(&[7; 32], &[9; 32]);
        assert_eq!(s.to_string(), "fd44:4174:2d57:3046:d057:82f5::/96");
        assert_eq!(s.host(1), Some(v6("fd44:4174:2d57:3046:d057:82f5:0:1")));
        assert_eq!(
            s.host(0x1_0000),
            Some(v6("fd44:4174:2d57:3046:d057:82f5:1:0"))
        );
        assert!(p.contains(s.address()));
        // SHA-256("bramble-appnet entry tunnel" 0x00 · [9; 32]) starts 51 68 bb.
        assert_eq!(entry_id_of(&[9; 32]), 0x51_68bb);
        assert_eq!(entry_id_of(&[9; 32]), 5_335_227);
    }

    #[test]
    fn entry_tunnel_ids_are_tunnel_ids() {
        for n in 1..=200u8 {
            let t = entry_tunnel_id(&id(n));
            assert!((1..=MAX_TUNNEL_ID).contains(&t), "{n}: {t}");
            assert_eq!(t, entry_tunnel_id(&id(n)), "a function of the node id");
        }
    }

    #[test]
    fn golden_records() {
        let subnet = Prefix::new(v6("fd00:1:2:3:4:5::"), 96).unwrap();
        let net = Net::new(subnet, v6("fd00:1a::1:1")).unwrap();
        let mut want = vec![2, 96, 0xfd, 0, 0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 0, 0, 0];
        want.extend_from_slice(&[0xfd, 0, 0, 0x1a, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1]);
        want.push(0);
        assert_eq!(want.len(), 35);
        assert_eq!(net.encode(), want);
        assert_eq!(Net::decode(&want), Ok(net));
        // With the system address fd62:7261:6d00::1 and link port 7000.
        let system = SocketAddrV6::new(v6("fd62:7261:6d00::1"), 7000, 0, 0);
        let with = net.with_system(system).unwrap();
        *want.last_mut().unwrap() = 1;
        want.extend_from_slice(&[
            0xfd, 0x62, 0x72, 0x61, 0x6d, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1,
        ]);
        want.extend_from_slice(&[0x1b, 0x58]);
        assert_eq!(want.len(), 53);
        assert_eq!(with.encode(), want);
        assert_eq!(Net::decode(&want), Ok(with));
        assert_eq!(with.system(), Some(system));
        // Version 1 (34 bytes, no system address) is no longer read.
        let mut v1 = vec![1, 96, 0xfd, 0, 0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 0, 0, 0];
        v1.extend_from_slice(&[0xfd, 0, 0, 0x1a, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1]);
        assert_eq!(Net::decode(&v1), Err(Malformed));

        // Version 2: an endpoint placed by hand (no template), written in incarnation 3.
        let ep = Endpoint::new(Kind::Http, v6("fd00:1:2:3:4:5:0:100"), 80, 3).unwrap();
        let mut want = vec![2, 1, 0xfd, 0, 0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 0, 1, 0];
        want.extend_from_slice(&[0, 80]);
        want.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 3]);
        want.push(0);
        assert_eq!(want.len(), 29);
        assert_eq!(ep.encode(), want);
        assert_eq!(Endpoint::decode(&want), Ok(ep));
        // The reconciler's: the same, naming template 11…11.
        let managed = ep.with_template([0x11; 32]);
        *want.last_mut().unwrap() = 1;
        want.extend_from_slice(&[0x11; 32]);
        assert_eq!(want.len(), 61);
        assert_eq!(managed.encode(), want);
        assert_eq!(Endpoint::decode(&want), Ok(managed));
        // Version 1 (20 bytes) is no longer read.
        let mut v1 = vec![1, 1, 0xfd, 0, 0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 0, 1, 0];
        v1.extend_from_slice(&[0, 80]);
        assert_eq!(Endpoint::decode(&v1), Err(Malformed));
    }

    #[test]
    fn keys_belong_to_their_owner() {
        let owner = id(4);
        let k = net_key(&owner);
        assert_eq!(k, bramble_state::owned_key(&owner, b"net").unwrap());
        assert_eq!(net_owner(&k), Some(owner));
        assert_eq!(net_owner(&k[..k.len() - 1]), None);
        let app = Name::new("web").unwrap();
        let replica = Name::new("web-1").unwrap();
        let k = endpoint_key(&owner, &app, &replica);
        assert_eq!(
            k,
            bramble_state::owned_key(&owner, b"ep/web/web-1").unwrap()
        );
        assert_eq!(endpoint_of(&k), Some((owner, app.clone(), replica.clone())));
        assert_eq!(net_owner(&k), None);
        assert_eq!(endpoint_of(&net_key(&owner)), None);
        let bad = bramble_state::owned_key(&owner, b"ep/Web/web-1").unwrap();
        assert_eq!(endpoint_of(&bad), None, "upper case is no name");
        // The longest endpoint name fits the map's owned names.
        let long = Name::new(&"a".repeat(MAX_NAME)).unwrap();
        assert!(bramble_state::owned_key(&owner, &endpoint_name(&long, &long)).is_ok());
    }

    #[test]
    fn names_are_dns_labels() {
        for good in ["a", "web", "web-1", "0", &"x".repeat(63)] {
            assert!(Name::new(good).is_some(), "{good}");
        }
        for bad in ["", "-a", "a-", "Web", "a.b", "a_b", "a/b", &"x".repeat(64)] {
            assert!(Name::new(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn what_is_refused() {
        let subnet = Prefix::new(v6("fd00::"), 96).unwrap();
        assert!(Prefix::new(v6("fd00::1"), 96).is_none(), "host bits");
        assert!(Prefix::new(v6("fd00::"), 129).is_none());
        assert!(Net::new(subnet, v6("::")).is_none());
        assert!(Net::new(subnet, v6("ff02::1")).is_none());
        assert!(
            Net::new(subnet, v6("fd00::5")).is_none(),
            "inside its own subnet"
        );
        assert!(Endpoint::new(Kind::Http, v6("fd00::5"), 0, 1).is_none());
        assert!(Endpoint::new(Kind::Http, v6("::1"), 80, 1).is_none());
        let good = Net::new(subnet, v6("fd01::1")).unwrap().encode();
        let mut longer = good.clone();
        longer.push(0);
        let mut v3 = good.clone();
        v3[0] = 3;
        let mut marker = good.clone();
        *marker.last_mut().unwrap() = 2;
        let mut short = good.clone();
        *short.last_mut().unwrap() = 1;
        for bad in [
            &good[..good.len() - 1],
            &longer[..],
            &v3[..],
            &marker[..],
            &short[..],
            &[][..],
        ] {
            assert_eq!(Net::decode(bad), Err(Malformed), "{bad:?}");
        }
        // A system address outside the system prefix, the prefix itself, port 0, a scope.
        let net = Net::new(subnet, v6("fd01::1")).unwrap();
        for bad in [
            SocketAddrV6::new(v6("fd00:1a::1"), 7000, 0, 0),
            SocketAddrV6::new(v6("fd62:7261:6d00::"), 7000, 0, 0),
            SocketAddrV6::new(v6("fd62:7261:6d00::1"), 0, 0, 0),
            SocketAddrV6::new(v6("fd62:7261:6d00::1"), 7000, 0, 3),
        ] {
            assert_eq!(net.with_system(bad), None, "{bad}");
        }
        let mut outside = net
            .with_system(SocketAddrV6::new(v6("fd62:7261:6d00::1"), 7000, 0, 0))
            .unwrap()
            .encode();
        outside[36] = 0xfe;
        assert_eq!(Net::decode(&outside), Err(Malformed), "outside the prefix");
        let ep = Endpoint::new(Kind::Socket, v6("fd00::5"), 7, 1)
            .unwrap()
            .encode();
        let mut kind = ep.clone();
        kind[1] = 3;
        assert_eq!(Endpoint::decode(&kind), Err(Malformed));
        assert_eq!(Endpoint::decode(&ep[..ep.len() - 1]), Err(Malformed));
        // A template marker other than 0 or 1; 1 with no template; 0 with one after it.
        let mut marker = ep.clone();
        *marker.last_mut().unwrap() = 2;
        assert_eq!(Endpoint::decode(&marker), Err(Malformed));
        let mut short = ep.clone();
        *short.last_mut().unwrap() = 1;
        assert_eq!(Endpoint::decode(&short), Err(Malformed));
        let mut long = ep.clone();
        long.extend_from_slice(&[0; 32]);
        assert_eq!(Endpoint::decode(&long), Err(Malformed));
    }

    #[test]
    fn a_shared_subnet_is_routed_to_no_one() {
        let s = |t: &str| Prefix::new(v6(t), 96).unwrap();
        let net = |p: Prefix| Net::new(p, v6("fd99::1")).unwrap();
        let (a, b, c) = (id(1), id(2), id(3));
        assert!(conflicts(&[(a, net(s("fd00::"))), (b, net(s("fd01::")))]).is_empty());
        let mut both = vec![a, b];
        both.sort();
        assert_eq!(
            conflicts(&[
                (a, net(s("fd00::"))),
                (c, net(s("fd02::"))),
                (b, net(s("fd00::")))
            ]),
            both
        );
        // One prefix inside another is a conflict too.
        let wide = Net::new(Prefix::new(v6("fd00::"), 64).unwrap(), v6("fd99::1")).unwrap();
        assert_eq!(conflicts(&[(a, wide), (c, net(s("fd00::")))]).len(), 2);
    }

    #[test]
    fn a_shared_system_address_names_both_owners() {
        let s = |t: &str| Prefix::new(v6(t), 96).unwrap();
        let sys = |host: u16, port| {
            SocketAddrV6::new(v6(&alloc::format!("fd62:7261:6d00::{host:x}")), port, 0, 0)
        };
        let net = |p: Prefix, host, port| {
            Net::new(p, v6("fd99::1"))
                .unwrap()
                .with_system(sys(host, port))
                .unwrap()
        };
        let (a, b, c) = (id(1), id(2), id(3));
        let bare = Net::new(s("fd03::"), v6("fd99::1")).unwrap();
        assert!(
            system_conflicts(&[
                (a, net(s("fd00::"), 1, 7000)),
                (b, net(s("fd01::"), 2, 7000)),
                (c, bare)
            ])
            .is_empty()
        );
        // The same address on another port is still the same address.
        let mut both = vec![a, b];
        both.sort();
        assert_eq!(
            system_conflicts(&[
                (a, net(s("fd00::"), 1, 7000)),
                (c, net(s("fd02::"), 3, 7000)),
                (b, net(s("fd01::"), 1, 7001))
            ]),
            both
        );
    }

    proptest! {
        #[test]
        fn decoding_is_canonical_and_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..72)) {
            if let Ok(net) = Net::decode(&bytes) {
                prop_assert_eq!(net.encode(), bytes.clone());
            }
            if let Ok(ep) = Endpoint::decode(&bytes) {
                prop_assert_eq!(ep.encode(), bytes.clone());
            }
            let _ = endpoint_of(&bytes);
            let _ = net_owner(&bytes);
        }

        #[test]
        fn subnets_lie_in_their_mesh_and_hold_their_hosts(
            mesh in any::<[u8; 32]>(),
            node in any::<[u8; 32]>(),
            host in any::<u32>(),
        ) {
            let p = prefix_of(&mesh);
            let s = subnet_of(&mesh, &node);
            prop_assert_eq!(s.address().octets()[0], 0xfd);
            prop_assert!(p.contains(s.address()));
            prop_assert_eq!(s.len(), SUBNET_LEN);
            let h = s.host(host).unwrap();
            prop_assert!(s.contains(h));
            prop_assert!(Prefix::new(s.address(), s.len()).is_some());
        }

        #[test]
        fn records_round_trip(
            a in any::<[u8; 16]>(),
            len in 0u8..=128,
            t in any::<[u8; 16]>(),
            port in 1u16..,
            http in any::<bool>(),
            incarnation in any::<u64>(),
            template in proptest::option::of(any::<[u8; 32]>()),
        ) {
            let masked = Ipv6Addr::from_bits(u128::from_be_bytes(a) & mask(len));
            let subnet = Prefix::new(masked, len).unwrap();
            if let Some(net) = Net::new(subnet, Ipv6Addr::from(t)) {
                prop_assert_eq!(Net::decode(&net.encode()), Ok(net));
            }
            let kind = if http { Kind::Http } else { Kind::Socket };
            if let Some(mut ep) = Endpoint::new(kind, Ipv6Addr::from(t), port, incarnation) {
                if let Some(id) = template {
                    ep = ep.with_template(id);
                }
                prop_assert_eq!(Endpoint::decode(&ep.encode()), Ok(ep));
                prop_assert_eq!(ep.incarnation(), incarnation);
                prop_assert_eq!(ep.template(), template);
            }
        }
    }
}
