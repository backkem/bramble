//! The networks this machine is on, which its box's access core leaves out of the Internet
//! (decision 0096): each an address of the machine and the length of its network's prefix.
//!
//! Read from `/proc/net`, so on Linux alone; elsewhere they are not known, and the core lets no
//! IPv6 address then. Read when the box starts: a machine that moves to another network says so at
//! its box's next start.

use std::net::{Ipv4Addr, Ipv6Addr};

/// The networks, or `None` where this system does not say.
pub(crate) fn of_this_machine() -> Option<Vec<String>> {
    let read = |file: &str| std::fs::read_to_string(format!("/proc/net/{file}")).ok();
    // The kernel's table of its own addresses, and its routes, for the IPv4 networks.
    let (trie, routes) = (read("fib_trie")?, read("route")?);
    // A kernel without IPv6 has no such file.
    let six = read("if_inet6").unwrap_or_default();
    Some(networks(&trie, &routes, &six))
}

fn networks(trie: &str, routes: &str, six: &str) -> Vec<String> {
    let mut all = Vec::new();
    // `|-- 192.168.1.7`, and below it `/32 host LOCAL`: an address of the machine's own.
    let mut last = None;
    for line in trie.lines().map(str::trim) {
        if let Some(a) = line.strip_prefix("|-- ") {
            last = a.parse::<Ipv4Addr>().ok();
        } else if line == "/32 host LOCAL" {
            all.extend(last.map(|a| format!("{a}/32")));
        }
    }
    // `Iface Destination Gateway Flags RefCnt Use Metric Mask ...`, the addresses in hex, their
    // bytes in the machine's order: a route with no gateway leads to a network it is on.
    for line in routes.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let hex = |n: usize| {
            let text = fields.get(n).filter(|t| t.len() == 8)?;
            Some(Ipv4Addr::from(
                u32::from_str_radix(text, 16).ok()?.to_ne_bytes(),
            ))
        };
        if let (Some(to), Some(Ipv4Addr::UNSPECIFIED), Some(mask)) = (hex(1), hex(2), hex(7))
            && mask != Ipv4Addr::UNSPECIFIED
        {
            all.push(format!("{to}/{}", mask.to_bits().leading_ones()));
        }
    }
    // `<32 hex digits> <index> <prefix length, hex> <scope> <flags> <name>`.
    for line in six.lines() {
        let mut fields = line.split_whitespace();
        let address = fields.next().and_then(|a| u128::from_str_radix(a, 16).ok());
        let len = fields.nth(1).and_then(|l| u8::from_str_radix(l, 16).ok());
        if let (Some(a), Some(len)) = (address, len) {
            all.push(format!("{}/{len}", Ipv6Addr::from_bits(a)));
        }
    }
    all.sort();
    all.dedup();
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_linux_says_of_them() {
        let trie = "Main:\n  +-- 0.0.0.0/0 3 0 5\n     |-- 0.0.0.0\n        /0 universe UNICAST\n\
                    \x20    |-- 9.9.9.9\n        /32 host LOCAL\n     |-- 9.9.9.255\n\
                    \x20       /32 link BROADCAST\n";
        // As this machine writes them.
        let hex = |a: [u8; 4]| format!("{:08X}", u32::from_ne_bytes(a));
        let routes = format!(
            "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\n\
             eth0\t{none}\t{gateway}\t0003\t0\t0\t0\t{none}\t0\t0\t0\n\
             eth0\t{net}\t{none}\t0001\t0\t0\t0\t{mask}\t0\t0\t0\n",
            none = hex([0; 4]),
            gateway = hex([9, 9, 9, 1]),
            net = hex([9, 9, 9, 0]),
            mask = hex([255, 255, 255, 0]),
        );
        let six = "20010db8000000000000000000000007 02 40 00 80     eth0\n\
                   00000000000000000000000000000001 01 80 10 80       lo\n";
        assert_eq!(
            networks(trie, &routes, six),
            ["2001:db8::7/64", "9.9.9.0/24", "9.9.9.9/32", "::1/128"]
        );
        assert!(networks("", "", "").is_empty());
        assert!(networks("|-- x\n/32 host LOCAL", "a\nb c d", "zz 1").is_empty());
    }

    #[test]
    fn known_on_linux_alone() {
        assert_eq!(of_this_machine().is_some(), cfg!(target_os = "linux"));
    }
}
