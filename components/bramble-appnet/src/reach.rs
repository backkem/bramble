//! Where a box can be reached from other sites (decision 0025): its **reach record**, and the id
//! of the tunnel between two boxes.
//!
//! ```text
//!  key    0x00 · node id · "reach"
//!  reach  = version (u8, 1) · count (u8, 1 to 4) · outer × count
//!  outer  = kind (u8: 1 given, 2 reflexive) · family (u8: 4 or 6) · address (4 or 16 bytes)
//!           · port (u16, BE)
//! ```
//!
//! Each `outer` is an endpoint of the box's router as it is seen from outside its site: **given**
//! by the box's owner (a port forward or a public address: any box can reach it), or
//! **reflexive**, as another box's router saw it answer a check (reachable once both ends have
//! checked each other through their routers' translation: hole punching). Canonical: the
//! endpoints strictly ascending by kind, family, address and port; no port 0, no unspecified,
//! loopback, multicast or broadcast address, no IPv4-mapped IPv6 address (that is family 4);
//! nothing after the last. Decoding refuses anything else and never panics.
//!
//! ```
//! use bramble_appnet::{Outer, Reach};
//!
//! let reach = Reach::new(&[(Outer::Reflexive, "203.0.113.2:6081".parse().unwrap())]).unwrap();
//! assert_eq!(reach.encode(), [1, 1, 2, 4, 203, 0, 113, 2, 0x17, 0xc1]);
//! assert_eq!(Reach::decode(&reach.encode()), Ok(reach.clone()));
//! assert!(!reach.reachable(), "reflexive only: reached after a punch, not by anyone");
//! ```

use alloc::vec::Vec;
use core::net::{IpAddr, SocketAddr};

use bramble_membership::NodeId;
use sha2::{Digest, Sha256};

use crate::{Malformed, owned, split_owned};

/// The only version of the reach record this crate writes and reads.
pub const REACH_VERSION: u8 = 1;

/// The name of a box's reach record after its owner's prefix.
pub const REACH: &[u8] = b"reach";

/// The most endpoints a reach record names.
pub const MAX_OUTER: usize = 4;

/// The domain of the hash that draws the id of the tunnel between two boxes.
const PAIR_DOMAIN: &[u8] = b"bramble-appnet pair tunnel\0";

/// How a box's endpoint outside its site is known.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[non_exhaustive]
pub enum Outer {
    /// Its owner gave it (config `outer`): a port forward or a public address, which any box can
    /// reach. A box with one can relay for others.
    Given,
    /// Another box's router saw it, answering a check: reached once both ends have checked each
    /// other.
    Reflexive,
}

impl Outer {
    fn byte(self) -> u8 {
        match self {
            Outer::Given => 1,
            Outer::Reflexive => 2,
        }
    }

    fn of(byte: u8) -> Option<Self> {
        match byte {
            1 => Some(Outer::Given),
            2 => Some(Outer::Reflexive),
            _ => None,
        }
    }
}

/// Where a box can be reached from other sites: 1 to [`MAX_OUTER`] endpoints, each given or
/// reflexive, in canonical order.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Reach {
    outer: Vec<(Outer, SocketAddr)>,
}

/// Whether `e` can be an outer endpoint: port not 0; address not unspecified, loopback,
/// multicast or broadcast, not IPv4-mapped; no IPv6 flow label or scope.
fn is_outer(e: &SocketAddr) -> bool {
    if e.port() == 0 {
        return false;
    }
    match e {
        SocketAddr::V4(v4) => {
            let a = v4.ip();
            !a.is_unspecified() && !a.is_loopback() && !a.is_multicast() && !a.is_broadcast()
        }
        SocketAddr::V6(v6) => {
            let a = v6.ip();
            !a.is_unspecified()
                && !a.is_loopback()
                && !a.is_multicast()
                && a.to_ipv4_mapped().is_none()
                && v6.flowinfo() == 0
                && v6.scope_id() == 0
        }
    }
}

/// The order of the record: kind, family, address bytes, port.
fn sort_key(o: &(Outer, SocketAddr)) -> (u8, u8, Vec<u8>, u16) {
    let (family, bytes) = family_and_bytes(&o.1.ip());
    (o.0.byte(), family, bytes, o.1.port())
}

fn family_and_bytes(ip: &IpAddr) -> (u8, Vec<u8>) {
    match ip {
        IpAddr::V4(a) => (4, a.octets().to_vec()),
        IpAddr::V6(a) => (6, a.octets().to_vec()),
    }
}

impl Reach {
    /// A record of these endpoints, in any order; `None` if there are none, more than
    /// [`MAX_OUTER`], one twice, or one that cannot be an outer endpoint.
    pub fn new(outer: &[(Outer, SocketAddr)]) -> Option<Self> {
        if outer.is_empty() || outer.len() > MAX_OUTER || !outer.iter().all(|(_, e)| is_outer(e)) {
            return None;
        }
        let mut sorted = outer.to_vec();
        sorted.sort_by_key(sort_key);
        let distinct = sorted
            .windows(2)
            .all(|w| matches!(w, [a, b] if sort_key(a) != sort_key(b)));
        distinct.then_some(Reach { outer: sorted })
    }

    /// The endpoints, in the record's order.
    pub fn outer(&self) -> &[(Outer, SocketAddr)] {
        &self.outer
    }

    /// Whether any box can reach this one: it names a given endpoint.
    pub fn reachable(&self) -> bool {
        self.outer.iter().any(|(k, _)| *k == Outer::Given)
    }

    /// Whether the two boxes are seen at one address from outside: behind one router, so at one
    /// site, where they share a LAN and need no tunnel between them.
    pub fn same_place(&self, other: &Reach) -> bool {
        self.outer
            .iter()
            .any(|(_, a)| other.outer.iter().any(|(_, b)| a.ip() == b.ip()))
    }

    /// The record's bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(2 + MAX_OUTER * 20);
        out.push(REACH_VERSION);
        out.push(u8::try_from(self.outer.len()).unwrap_or(0));
        for (kind, e) in &self.outer {
            let (family, bytes) = family_and_bytes(&e.ip());
            out.push(kind.byte());
            out.push(family);
            out.extend_from_slice(&bytes);
            out.extend_from_slice(&e.port().to_be_bytes());
        }
        out
    }

    /// Reads a record. Refuses another version, a count of 0 or over [`MAX_OUTER`], an unknown
    /// kind or family, a length that is not exact, endpoints out of order or twice, and what
    /// [`Reach::new`] refuses.
    pub fn decode(bytes: &[u8]) -> Result<Self, Malformed> {
        let [version, count, body @ ..] = bytes else {
            return Err(Malformed);
        };
        let mut rest: &[u8] = body;
        if *version != REACH_VERSION {
            return Err(Malformed);
        }
        let mut outer = Vec::new();
        for _ in 0..*count {
            let [kind, family, tail @ ..] = rest else {
                return Err(Malformed);
            };
            let kind = Outer::of(*kind).ok_or(Malformed)?;
            let (ip, tail) = match family {
                4 => {
                    let (a, tail) = tail.split_first_chunk::<4>().ok_or(Malformed)?;
                    (IpAddr::from(*a), tail)
                }
                6 => {
                    let (a, tail) = tail.split_first_chunk::<16>().ok_or(Malformed)?;
                    (IpAddr::from(*a), tail)
                }
                _ => return Err(Malformed),
            };
            let (port, tail) = tail.split_first_chunk::<2>().ok_or(Malformed)?;
            outer.push((kind, SocketAddr::new(ip, u16::from_be_bytes(*port))));
            rest = tail;
        }
        if !rest.is_empty() {
            return Err(Malformed);
        }
        let reach = Reach::new(&outer).ok_or(Malformed)?;
        // Canonical: given in the record's own order.
        if reach.outer != outer {
            return Err(Malformed);
        }
        Ok(reach)
    }
}

/// The key of `owner`'s reach record in the shared map: `0x00`, its node id, `reach`.
pub fn reach_key(owner: &NodeId) -> Vec<u8> {
    owned(owner, REACH)
}

/// The node whose reach record lives under `key`, if `key` is a reach key.
pub fn reach_owner(key: &[u8]) -> Option<NodeId> {
    let (owner, name) = split_owned(key)?;
    (name == REACH).then_some(owner)
}

/// The id of the tunnel between the boxes `a` and `b` (decision 0025), the same at both ends:
/// the first 24 bits of SHA-256 over a domain, the lower node id and the higher, as a big-endian
/// number; 1 if they are all zero.
pub fn pair_tunnel_id(a: &NodeId, b: &NodeId) -> u32 {
    let (low, high) = if a.as_bytes() <= b.as_bytes() {
        (a, b)
    } else {
        (b, a)
    };
    pair_id_of(low.as_bytes(), high.as_bytes())
}

pub(crate) fn pair_id_of(low: &[u8; 32], high: &[u8; 32]) -> u32 {
    let h = Sha256::new()
        .chain_update(PAIR_DOMAIN)
        .chain_update(low)
        .chain_update(high)
        .finalize();
    let id = h
        .iter()
        .take(3)
        .fold(0u32, |id, b| (id << 8) | u32::from(*b));
    id.max(1)
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use alloc::vec;
    use bramble_membership::SecretKey;
    use proptest::prelude::*;

    fn id(n: u8) -> NodeId {
        SecretKey::from_bytes(&[n; 32]).node_id()
    }

    fn sa(text: &str) -> SocketAddr {
        text.parse().unwrap()
    }

    #[test]
    fn golden_record() {
        // Given in any order; written in the record's: given before reflexive, IPv4 before IPv6.
        let reach = Reach::new(&[
            (Outer::Reflexive, sa("[2001:db8::2]:6081")),
            (Outer::Given, sa("203.0.113.1:6081")),
            (Outer::Reflexive, sa("198.51.100.7:40000")),
        ])
        .unwrap();
        let mut want = vec![1, 3];
        want.extend_from_slice(&[1, 4, 203, 0, 113, 1, 0x17, 0xc1]);
        want.extend_from_slice(&[2, 4, 198, 51, 100, 7, 0x9c, 0x40]);
        want.extend_from_slice(&[
            2, 6, 0x20, 0x01, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2,
        ]);
        want.extend_from_slice(&[0x17, 0xc1]);
        assert_eq!(want.len(), 38);
        assert_eq!(reach.encode(), want);
        assert_eq!(Reach::decode(&want), Ok(reach.clone()));
        assert!(reach.reachable());
        assert_eq!(reach.outer()[0], (Outer::Given, sa("203.0.113.1:6081")));
    }

    #[test]
    fn what_is_refused() {
        let good = sa("203.0.113.1:6081");
        assert!(Reach::new(&[]).is_none(), "nothing to say");
        assert!(Reach::new(&[(Outer::Given, good); 2]).is_none(), "twice");
        assert!(Reach::new(&[(Outer::Reflexive, good); 5]).is_none());
        for bad in [
            "203.0.113.1:0",
            "0.0.0.0:6081",
            "127.0.0.1:6081",
            "224.0.0.1:6081",
            "255.255.255.255:6081",
            "[::]:6081",
            "[::1]:6081",
            "[ff02::1]:6081",
            "[::ffff:203.0.113.1]:6081",
        ] {
            assert!(Reach::new(&[(Outer::Given, sa(bad))]).is_none(), "{bad}");
        }
        let one = Reach::new(&[(Outer::Given, good)]).unwrap().encode();
        let mut v2 = one.clone();
        v2[0] = 2;
        let mut none = one.clone();
        none[1] = 0;
        let mut kind = one.clone();
        kind[2] = 3;
        let mut family = one.clone();
        family[3] = 5;
        let mut longer = one.clone();
        longer.push(0);
        // Two endpoints out of order.
        let two = Reach::new(&[
            (Outer::Given, good),
            (Outer::Reflexive, sa("203.0.113.2:1")),
        ])
        .unwrap()
        .encode();
        let mut swapped = vec![1, 2];
        swapped.extend_from_slice(&two[10..]);
        swapped.extend_from_slice(&two[2..10]);
        assert_eq!(Reach::decode(&two).map(|r| r.outer().len()), Ok(2));
        for bad in [
            &one[..one.len() - 1],
            &longer[..],
            &v2[..],
            &none[..],
            &kind[..],
            &family[..],
            &swapped[..],
            &[][..],
        ] {
            assert_eq!(Reach::decode(bad), Err(Malformed), "{bad:?}");
        }
    }

    #[test]
    fn one_address_from_outside_is_one_place() {
        let a = Reach::new(&[(Outer::Reflexive, sa("203.0.113.2:6081"))]).unwrap();
        let b = Reach::new(&[(Outer::Reflexive, sa("203.0.113.2:1024"))]).unwrap();
        let c = Reach::new(&[(Outer::Given, sa("203.0.113.1:6081"))]).unwrap();
        assert!(a.same_place(&b), "behind one router");
        assert!(!a.same_place(&c));
        assert!(c.reachable() && !a.reachable());
    }

    #[test]
    fn keys_belong_to_their_owner() {
        let owner = id(4);
        let k = reach_key(&owner);
        assert_eq!(k, bramble_state::owned_key(&owner, b"reach").unwrap());
        assert_eq!(reach_owner(&k), Some(owner));
        assert_eq!(reach_owner(&crate::net_key(&owner)), None);
        assert_eq!(crate::net_owner(&k), None);
    }

    /// SHA-256 values computed apart from this crate.
    #[test]
    fn golden_pair_id() {
        // SHA-256("bramble-appnet pair tunnel" 0x00 · [1; 32] · [2; 32]) starts 08 55 68.
        assert_eq!(pair_id_of(&[1; 32], &[2; 32]), 0x08_5568);
    }

    #[test]
    fn a_pair_has_one_id_whichever_end_asks() {
        for n in 1..=50u8 {
            let (a, b) = (id(n), id(n.wrapping_add(100)));
            let t = pair_tunnel_id(&a, &b);
            assert_eq!(t, pair_tunnel_id(&b, &a));
            assert!((1..=crate::MAX_TUNNEL_ID).contains(&t));
        }
    }

    fn any_outer() -> impl Strategy<Value = (Outer, SocketAddr)> {
        (
            any::<bool>(),
            any::<bool>(),
            any::<[u8; 4]>(),
            any::<[u8; 16]>(),
            any::<u16>(),
        )
            .prop_map(|(given, v4, a4, a6, port)| {
                let kind = if given {
                    Outer::Given
                } else {
                    Outer::Reflexive
                };
                let ip = if v4 {
                    IpAddr::from(a4)
                } else {
                    IpAddr::from(a6)
                };
                (kind, SocketAddr::new(ip, port))
            })
    }

    proptest! {
        #[test]
        fn decoding_is_canonical_and_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..90)) {
            if let Ok(r) = Reach::decode(&bytes) {
                prop_assert_eq!(r.encode(), bytes.clone());
            }
            let _ = reach_owner(&bytes);
        }

        #[test]
        fn records_round_trip(outer in proptest::collection::vec(any_outer(), 0..6)) {
            if let Some(r) = Reach::new(&outer) {
                prop_assert_eq!(Reach::decode(&r.encode()), Ok(r.clone()));
                prop_assert_eq!(r.outer().len(), outer.len());
                // Any order of the same endpoints is the same record.
                let mut reversed = outer.clone();
                reversed.reverse();
                prop_assert_eq!(Reach::new(&reversed), Some(r));
            }
        }
    }
}
