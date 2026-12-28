//! The kind `internet` (`spec/model.md`, section 4): the public addresses outside the mesh, and
//! nothing of the network a box is on. A resource of it is `<address>:<port>`, an IPv6 address in
//! brackets.
//!
//! A grant on every resource of the kind says "the Internet, not the LAN". So the kind itself holds
//! public addresses alone: an ask for any other is refused whoever asks and whatever was granted.
//! An address is judged, never a name: whoever connects resolves the name first, asks about the
//! address it got, and connects to that one.
//!
//! What is public is said by exclusion for IPv4, from the special-purpose registry (RFC 6890), and
//! for IPv6 by the global unicast range `2000::/3` but for its special parts. An IPv4 address
//! written inside an IPv6 one (mapped, compatible, 6to4, NAT64) is judged as the IPv4 address it is. A
//! machine's own networks can have public addresses too, IPv6 ones nearly always: the point states
//! them ([`Fact::Networks`]), and an IPv6 address is refused where it did not.

use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use crate::hook::Fact;

/// IPv4 addresses that are not public, and what they are.
const V4: [(Ipv4Addr, u8, &str); 15] = [
    (Ipv4Addr::new(0, 0, 0, 0), 8, "an unspecified address"),
    (Ipv4Addr::new(10, 0, 0, 0), 8, PRIVATE),
    (Ipv4Addr::new(100, 64, 0, 0), 10, "a shared address"),
    (Ipv4Addr::new(127, 0, 0, 0), 8, LOOPBACK),
    (Ipv4Addr::new(169, 254, 0, 0), 16, LINK_LOCAL),
    (Ipv4Addr::new(172, 16, 0, 0), 12, PRIVATE),
    (Ipv4Addr::new(192, 0, 0, 0), 24, RESERVED),
    (Ipv4Addr::new(192, 0, 2, 0), 24, DOCUMENTATION),
    (Ipv4Addr::new(192, 88, 99, 0), 24, RESERVED),
    (Ipv4Addr::new(192, 168, 0, 0), 16, PRIVATE),
    (Ipv4Addr::new(198, 18, 0, 0), 15, "a benchmarking address"),
    (Ipv4Addr::new(198, 51, 100, 0), 24, DOCUMENTATION),
    (Ipv4Addr::new(203, 0, 113, 0), 24, DOCUMENTATION),
    (Ipv4Addr::new(224, 0, 0, 0), 4, MULTICAST),
    (Ipv4Addr::new(240, 0, 0, 0), 4, RESERVED),
];

/// IPv6 addresses that are not public, and what they are; what is outside `2000::/3` and not here
/// is reserved.
const V6: [(Ipv6Addr, u8, &str); 9] = [
    (Ipv6Addr::UNSPECIFIED, 128, "an unspecified address"),
    (Ipv6Addr::LOCALHOST, 128, LOOPBACK),
    (v6(0xfc00, 0), 7, "a unique local address"),
    (v6(0xfe80, 0), 10, LINK_LOCAL),
    (v6(0xfec0, 0), 10, PRIVATE),
    (v6(0xff00, 0), 8, MULTICAST),
    // Teredo and the other special assignments (RFC 2928).
    (v6(0x2001, 0), 23, RESERVED),
    (v6(0x2001, 0xdb8), 32, DOCUMENTATION),
    (v6(0x3fff, 0), 20, DOCUMENTATION),
];

/// The IPv6 prefixes that hold an IPv4 address, and the byte it begins at: compatible, mapped,
/// NAT64 (RFC 6052) and 6to4 (RFC 3056).
const HOLDS_V4: [(Ipv6Addr, u8, usize); 4] = [
    (Ipv6Addr::UNSPECIFIED, 96, 12),
    (Ipv6Addr::new(0, 0, 0, 0, 0, 0xffff, 0, 0), 96, 12),
    (v6(0x64, 0xff9b), 96, 12),
    (v6(0x2002, 0), 16, 2),
];

const PRIVATE: &str = "a private address";
const LOOPBACK: &str = "a loopback address";
const LINK_LOCAL: &str = "a link-local address";
const MULTICAST: &str = "a multicast address";
const DOCUMENTATION: &str = "a documentation address";
const RESERVED: &str = "a reserved address";
const OWN: &str = "an address of the network this machine is on";
const UNKNOWN: &str = "an IPv6 address, and which networks this machine is on is not known";
const NO_ADDRESS: &str = "no address and port";

const fn v6(a: u16, b: u16) -> Ipv6Addr {
    Ipv6Addr::new(a, b, 0, 0, 0, 0, 0, 0)
}

/// Whether `ip` is in `net/len`, both of one family.
fn within(ip: IpAddr, net: IpAddr, len: u8) -> bool {
    // The bits that differ, from the first one on.
    let (differ, width) = match (ip, net) {
        (IpAddr::V4(a), IpAddr::V4(b)) => ((a.to_bits() ^ b.to_bits()).leading_zeros(), 32),
        (IpAddr::V6(a), IpAddr::V6(b)) => ((a.to_bits() ^ b.to_bits()).leading_zeros(), 128),
        _ => return false,
    };
    differ >= u32::from(len).min(width)
}

/// Why the address and port `id` is not on the Internet, if it is not.
pub(crate) fn shut(id: &str, facts: &[Fact<'_>]) -> Option<&'static str> {
    let Ok(at) = id.parse::<SocketAddr>() else {
        return Some(NO_ADDRESS);
    };
    let mut stated = facts.iter().filter_map(|f| match f {
        Fact::Networks(networks) => Some(*networks),
        _ => None,
    });
    let networks = stated.next().filter(|_| stated.next().is_none());
    if at.port() == 0 {
        return Some(NO_ADDRESS);
    }
    kind(at.ip(), networks)
}

fn kind(ip: IpAddr, networks: Option<&[(IpAddr, u8)]>) -> Option<&'static str> {
    let own = |ip| {
        networks
            .into_iter()
            .flatten()
            .any(|(net, len)| within(ip, *net, *len))
    };
    match ip {
        IpAddr::V4(_) => V4
            .iter()
            .find(|(net, len, _)| within(ip, (*net).into(), *len))
            .map(|(_, _, what)| *what)
            .or_else(|| own(ip).then_some(OWN)),
        IpAddr::V6(a) => {
            let special = |(net, len, _): &&(Ipv6Addr, u8, &str)| within(ip, (*net).into(), *len);
            if let Some((_, _, what)) = V6.iter().find(special) {
                return Some(what);
            }
            if own(ip) {
                return Some(OWN);
            }
            let held = HOLDS_V4
                .iter()
                .find(|(net, len, _)| within(ip, (*net).into(), *len));
            if let Some((_, _, from)) = held {
                let mut four = [0; 4];
                for (to, byte) in four.iter_mut().zip(a.octets().iter().skip(*from)) {
                    *to = *byte;
                }
                return kind(IpAddr::V4(four.into()), networks);
            }
            if !within(ip, v6(0x2000, 0).into(), 3) {
                return Some(RESERVED);
            }
            networks.is_none().then_some(UNKNOWN)
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use proptest::prelude::*;

    use super::*;

    fn at(ip: &str, networks: Option<&[(IpAddr, u8)]>) -> Option<&'static str> {
        kind(ip.parse().unwrap(), networks)
    }

    #[test]
    fn public_addresses_are_the_internet() {
        for ip in [
            "8.8.8.8",
            "9.255.255.255",
            "11.0.0.0",
            "100.63.255.255",
            "100.128.0.0",
            "172.15.255.255",
            "172.32.0.0",
            "192.167.255.255",
            "192.169.0.0",
            "223.255.255.255",
            "2606:4700::1111",
            "2a00::1",
            // IPv4 inside IPv6, public.
            "::ffff:8.8.8.8",
            "64:ff9b::8.8.8.8",
            "2002:808:808::1",
        ] {
            assert_eq!(at(ip, Some(&[])), None, "{ip}");
        }
    }

    #[test]
    fn everything_else_is_named_by_its_kind() {
        for (ip, what) in [
            ("0.0.0.0", "an unspecified address"),
            ("::", "an unspecified address"),
            ("10.1.2.3", PRIVATE),
            ("172.16.0.1", PRIVATE),
            ("172.31.255.255", PRIVATE),
            ("192.168.1.1", PRIVATE),
            ("fec0::1", PRIVATE),
            ("100.64.0.1", "a shared address"),
            ("100.127.255.255", "a shared address"),
            ("127.0.0.1", LOOPBACK),
            ("::1", LOOPBACK),
            ("169.254.1.1", LINK_LOCAL),
            ("fe80::1", LINK_LOCAL),
            ("fd00::1", "a unique local address"),
            ("224.0.0.251", MULTICAST),
            ("ff02::fb", MULTICAST),
            ("198.51.100.1", DOCUMENTATION),
            ("2001:db8::1", DOCUMENTATION),
            ("198.18.0.1", "a benchmarking address"),
            ("255.255.255.255", RESERVED),
            // Teredo, a NAT64 of a network's own, unassigned.
            ("2001:0:102:304::1", RESERVED),
            ("64:ff9b:1::1", RESERVED),
            ("4000::1", RESERVED),
            // The same IPv4 addresses inside IPv6 ones.
            ("::ffff:192.168.1.1", PRIVATE),
            ("::ffff:127.0.0.1", LOOPBACK),
            ("::192.168.1.1", PRIVATE),
            ("64:ff9b::10.0.0.1", PRIVATE),
            ("2002:c0a8:101::1", PRIVATE),
            ("2002:7f00:1::", LOOPBACK),
        ] {
            assert_eq!(at(ip, Some(&[])), Some(what), "{ip}");
        }
    }

    #[test]
    fn the_machines_own_networks_are_not_the_internet() {
        let own: [(IpAddr, u8); 2] = [
            ("2606:4700:aa::7".parse().unwrap(), 64),
            ("9.9.9.9".parse().unwrap(), 32),
        ];
        assert_eq!(at("2606:4700:aa::1", Some(&own)), Some(OWN));
        assert_eq!(at("2606:4700:aa:1::1", Some(&own)), None);
        assert_eq!(at("9.9.9.9", Some(&own)), Some(OWN));
        assert_eq!(at("::ffff:9.9.9.9", Some(&own)), Some(OWN));
        assert_eq!(at("9.9.9.8", Some(&own)), None);
        // Not known: IPv4's kinds still tell a LAN, IPv6's do not.
        assert_eq!(at("9.9.9.9", None), None);
        assert_eq!(at("2606:4700:aa::1", None), Some(UNKNOWN));
        // Stated twice is not known.
        let twice = [Fact::Networks(&[]), Fact::Networks(&own)];
        assert_eq!(shut("[2606:4700:aa::1]:443", &twice), Some(UNKNOWN));
    }

    #[test]
    fn an_address_and_a_port() {
        assert_eq!(shut("8.8.8.8:22", &[]), None);
        for id in ["8.8.8.8", "8.8.8.8:0", "api.example:443", "", "[::1]"] {
            assert_eq!(shut(id, &[]), Some(NO_ADDRESS), "{id}");
        }
    }

    proptest! {
        /// However an IPv4 address is written, it is judged the same.
        #[test]
        fn an_ipv4_address_inside_ipv6_is_judged_as_itself(bits: u32) {
            let four = Ipv4Addr::from_bits(bits);
            let [a, b, c, d] = four.octets().map(u16::from);
            let want = kind(four.into(), Some(&[]));
            for ip in [
                format!("::ffff:{four}"),
                format!("64:ff9b::{four}"),
                format!("2002:{:x}:{:x}::1", a << 8 | b, c << 8 | d),
            ] {
                prop_assert_eq!(at(&ip, Some(&[])), want, "{}", ip);
            }
        }
    }
}
