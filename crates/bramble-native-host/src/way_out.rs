//! The box's real way out (decision 0067, sections 12.2a and 13): the host's own sockets, granted
//! to the box's router alone, whose uplink carries flows out; and the outside waker that wakes the
//! paced loop when a socket answers.
//!
//! `--way-out <destinations>` says what the grant allows, comma-separated, and nothing is allowed
//! that it does not name:
//!
//! - `any`: every public address (IPv4 but for the private, shared, loopback, link-local,
//!   benchmarking, multicast and reserved ranges; IPv6's global unicast range, `2000::/3`), and
//!   the host's name lookup;
//! - `loopback`: the machine's own `127.0.0.1` and `::1`, reached from inside at
//!   `bramble_box::HOST_LOOPBACK` (services on the machine itself, often without authentication
//!   because of it: only when asked for by name);
//! - an address and a length (`203.0.113.0/24`, `2001:db8::/32`): that prefix, even a private one;
//! - `none`: nothing, not even names (the uplink journals each refusal).
//!
//! The router's egress rules are the node's (`bramble_box::UPLINK_RULES`); a flow leaves only when
//! both its rule and this grant let it. The grant also decides whom a socket hears: a datagram
//! from an address it does not allow never reaches the box.
//!
//! **Peers** (decision 0067, section 11.10) are at addresses nobody knows before the meeting, so
//! their UDP goes wherever the grant reaches: with `any`, public addresses; the box's own LAN
//! only when its prefix is named (`any,192.168.1.0/24`); the loopback only by name.
//! `--stun <host>:<port>` adds that server: at an address, that address and port alone.

use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::task::Wake;
use std::thread::{self, ThreadId};

use wasmnet_host::HostSockets;
use wasmnet_host::sim::ext::{DeviceExt, DeviceSetup, NetworkExtension};

use crate::pace::Input;

/// What `--way-out` granted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grant {
    /// The prefixes the router may reach.
    pub(crate) allow: Vec<(IpAddr, u8)>,
    /// It may use the host's name lookup.
    pub(crate) names: bool,
    /// The machine's own loopback was named.
    pub(crate) loopback: bool,
    /// A prefix outside the public ranges was named (other than the loopback): one of the
    /// machine's own networks, a LAN, where its peers may be.
    pub(crate) own_network: bool,
    /// The STUN server `--stun` names (decision 0067, section 11.10). At an address, that
    /// address and port are granted and nothing more of it; by name, the grant's other
    /// destinations decide where its address may be (`any`: a public one).
    pub(crate) stun: Option<bramble_box::Stun>,
}

/// IPv4 ranges `any` leaves out (RFC 6890's special-purpose ranges that are not global).
const NOT_PUBLIC_V4: [(Ipv4Addr, u8); 11] = [
    (Ipv4Addr::new(0, 0, 0, 0), 8),
    (Ipv4Addr::new(10, 0, 0, 0), 8),
    (Ipv4Addr::new(100, 64, 0, 0), 10),
    (Ipv4Addr::new(127, 0, 0, 0), 8),
    (Ipv4Addr::new(169, 254, 0, 0), 16),
    (Ipv4Addr::new(172, 16, 0, 0), 12),
    (Ipv4Addr::new(192, 0, 0, 0), 24),
    (Ipv4Addr::new(192, 168, 0, 0), 16),
    (Ipv4Addr::new(198, 18, 0, 0), 15),
    (Ipv4Addr::new(224, 0, 0, 0), 4),
    (Ipv4Addr::new(240, 0, 0, 0), 4),
];

/// The prefixes that cover the IPv4 space but `out`: the space split in halves until each half
/// is wholly in or wholly out.
fn complement_v4(out: &[(Ipv4Addr, u8)]) -> Vec<(IpAddr, u8)> {
    fn within(net: u32, len: u8, (o, olen): (Ipv4Addr, u8)) -> bool {
        // `net/len` lies inside `o/olen`.
        len >= olen && u64::from(net ^ u32::from(o)) >> (32 - u32::from(olen)) == 0
    }
    fn overlaps(net: u32, len: u8, (o, olen): (Ipv4Addr, u8)) -> bool {
        let shorter = u32::from(len.min(olen));
        u64::from(net ^ u32::from(o)) >> (32 - shorter) == 0
    }
    fn split(net: u32, len: u8, out: &[(Ipv4Addr, u8)], into: &mut Vec<(IpAddr, u8)>) {
        if out.iter().any(|o| within(net, len, *o)) {
            return;
        }
        if !out.iter().any(|o| overlaps(net, len, *o)) || len == 32 {
            into.push((IpAddr::V4(Ipv4Addr::from(net)), len));
            return;
        }
        let half = 1u32 << (31 - u32::from(len));
        split(net, len + 1, out, into);
        split(net | half, len + 1, out, into);
    }
    let mut into = Vec::new();
    split(0, 0, out, &mut into);
    into
}

/// Whether the prefix `net/len` lies wholly in the public ranges `any` grants.
fn public(net: IpAddr, len: u8) -> bool {
    match net {
        IpAddr::V4(net) => !NOT_PUBLIC_V4.iter().any(|(o, olen)| {
            let shorter = u32::from(len.min(*olen));
            shorter == 0 || u64::from(u32::from(net) ^ u32::from(*o)) >> (32 - shorter) == 0
        }),
        IpAddr::V6(net) => len >= 3 && net.segments()[0] >> 13 == 1,
    }
}

/// The grant `--way-out`'s value names.
pub fn grant(value: &str) -> Result<Grant, String> {
    let mut g = Grant::default();
    let words: Vec<&str> = value.split(',').map(str::trim).collect();
    if words == ["none"] {
        return Ok(g);
    }
    for word in words {
        match word {
            "any" => {
                g.allow.extend(complement_v4(&NOT_PUBLIC_V4));
                g.allow
                    .push((IpAddr::V6(Ipv6Addr::new(0x2000, 0, 0, 0, 0, 0, 0, 0)), 3));
            }
            "loopback" => {
                g.loopback = true;
                g.allow.push((IpAddr::V4(Ipv4Addr::LOCALHOST), 32));
                g.allow.push((IpAddr::V6(Ipv6Addr::LOCALHOST), 128));
            }
            prefix => {
                let parsed = prefix.split_once('/').and_then(|(a, l)| {
                    let a: IpAddr = a.parse().ok()?;
                    let l: u8 = l.parse().ok()?;
                    (l <= if a.is_ipv4() { 32 } else { 128 }).then_some((a, l))
                });
                let (net, len) = parsed.ok_or_else(|| {
                    format!(
                        "--way-out: {prefix:?} is not `any`, `loopback`, `none` or an address/length"
                    )
                })?;
                g.own_network |= !public(net, len) && !net.is_loopback();
                g.allow.push((net, len));
            }
        }
    }
    g.names = true;
    Ok(g)
}

/// A port no program listens at on `127.0.0.1` nor on `::1`, for `--localhost 0`: the box's router
/// asks for the same port of both, which the system's own choice, made for one, does not give. It
/// is let go here and taken by the router a moment later.
pub(crate) fn free_port() -> Result<u16, String> {
    let any = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
    for _ in 0..16 {
        let four = TcpListener::bind(any).map_err(|e| format!("no free port: {e}"))?;
        let port = four.local_addr().map_err(|e| e.to_string())?.port();
        let six = TcpListener::bind((Ipv6Addr::LOCALHOST, port));
        // A machine without `::1` has nobody there.
        if !matches!(six, Err(e) if e.kind() == ErrorKind::AddrInUse) {
            return Ok(port);
        }
    }
    Err("no port free on both 127.0.0.1 and ::1".to_owned())
}

impl Grant {
    /// The grant as wasmnet's host takes it, and for `browser` a listener at that port of
    /// `127.0.0.1` and of `::1`, which take connections from the loopback alone (decision 0092).
    pub(crate) fn sockets(&self, browser: Option<u16>) -> HostSockets {
        let mut sockets = self
            .allow
            .iter()
            .fold(HostSockets::new(), |s, (net, len)| s.allow(*net, *len));
        if let Some(bramble_box::Stun::At(a)) = &self.stun {
            sockets = sockets.allow_ports(IpAddr::V4(*a.ip()), 32, a.port()..=a.port());
        }
        if let Some(port) = browser {
            sockets = sockets
                .listen((Ipv4Addr::LOCALHOST, port).into())
                .listen((Ipv6Addr::LOCALHOST, port).into());
        }
        sockets.name_lookup(self.names)
    }

    /// The box's peers on this machine reach it at the loopback (decision 0067, section 11.13):
    /// the grant names the loopback and none of the machine's own networks. Without a LAN named,
    /// the machine's address on its network (what the uplink otherwise answers) is one the grant
    /// refuses to hear, so the box offers the loopback instead (`127.0.0.1`, through its alias);
    /// with a LAN named, a browser on this machine reaches the box at its LAN address as well.
    pub(crate) fn peers_at_loopback(&self) -> bool {
        self.loopback && !self.own_network
    }

    /// Flows to the loopback's inside address go to the machine's own: the loopback was named,
    /// or the STUN server is there.
    pub(crate) fn host_loopback(&self) -> bool {
        self.loopback
            || matches!(&self.stun, Some(bramble_box::Stun::At(a)) if a.ip().is_loopback())
    }
}

/// The STUN server `--stun` names, for a box that meets.
pub fn stun(value: &str) -> Result<bramble_box::Stun, String> {
    bramble_box::Stun::parse(value).ok_or_else(|| {
        format!(
            "--stun: {value:?} is not <host>:<port>, a STUN server's IPv4 address or name and \
             its port (stun.example.org:3478)"
        )
    })
}

/// Gives the host's sockets, as granted, to the box's router alone: the device the node makes
/// under the name `bramble-box` gives it. Every other device keeps the deterministic linker,
/// which serves no sockets.
pub(crate) struct ToRouter {
    pub(crate) router: String,
    pub(crate) sockets: HostSockets,
}

impl NetworkExtension for ToRouter {
    fn device_setup(&mut self, setup: &DeviceSetup<'_>, ext: &mut DeviceExt) {
        if setup.name == self.router {
            ext.insert(self.sockets.clone());
        }
    }
}

/// The certificate authorities of a PEM file, as `app.bramble-http-client.roots` takes them:
/// each certificate's base64, comma-separated.
pub fn roots(file: &Path) -> Result<String, String> {
    let text =
        std::fs::read_to_string(file).map_err(|e| format!("--roots {}: {e}", file.display()))?;
    pem_roots(&text).map_err(|e| format!("--roots {}: {e}", file.display()))
}

/// The certificate authorities of PEM text, as [`roots`] gives a file's: for a host that holds
/// them built in rather than in a file (the node app's testing-ground build, decision 0089).
pub fn pem_roots(text: &str) -> Result<String, String> {
    let mut all = Vec::new();
    let mut body: Option<String> = None;
    for line in text.lines().map(str::trim) {
        match (line, body.as_mut()) {
            ("-----BEGIN CERTIFICATE-----", None) => body = Some(String::new()),
            ("-----END CERTIFICATE-----", Some(_)) => all.extend(body.take()),
            (l, Some(b)) => b.push_str(l),
            _ => {}
        }
    }
    let ok = |b: &String| {
        !b.is_empty()
            && b.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'='))
    };
    if all.is_empty() || !all.iter().all(ok) {
        return Err("no certificate in PEM form".to_owned());
    }
    Ok(all.join(","))
}

/// The network's outside waker: a device's socket answered on another thread, so the paced loop
/// runs now. One wake is queued at a time, and none for what a device woke on the loop's own
/// thread while the network ran: the network polls it again before that run ends.
pub(crate) struct Woken {
    queued: AtomicBool,
    running: AtomicBool,
    /// The loop's thread.
    home: ThreadId,
    inputs: Sender<Input>,
}

impl Woken {
    /// Of the loop on this thread.
    pub(crate) fn new(inputs: Sender<Input>) -> Arc<Woken> {
        Arc::new(Woken {
            queued: AtomicBool::new(false),
            running: AtomicBool::new(false),
            home: thread::current().id(),
            inputs,
        })
    }

    /// The loop took the wake: the next one is queued again.
    pub(crate) fn taken(&self) {
        self.queued.store(false, Ordering::SeqCst);
    }

    /// The loop, on its thread, begins or ends a run of the network.
    pub(crate) fn running(&self, now: bool) {
        self.running.store(now, Ordering::SeqCst);
    }
}

impl Wake for Woken {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if self.running.load(Ordering::SeqCst) && thread::current().id() == self.home {
            return;
        }
        if !self.queued.swap(true, Ordering::SeqCst) {
            let _ = self.inputs.send(Input::Woken);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a device wakes on the loop's thread while the network runs makes no run of its own; what
    /// another thread wakes then does, and so does what is woken between runs.
    #[test]
    fn a_run_is_not_woken_by_itself() {
        let (inputs, queued) = std::sync::mpsc::channel();
        let woken = Woken::new(inputs);
        let count = || queued.try_iter().count();
        woken.running(true);
        woken.wake_by_ref();
        assert_eq!(count(), 0);
        thread::scope(|s| s.spawn(|| woken.wake_by_ref()).join()).unwrap();
        assert_eq!(count(), 1);
        woken.taken();
        woken.running(false);
        woken.wake_by_ref();
        assert_eq!(count(), 1);
    }

    #[test]
    fn a_free_port_is_free_at_both_addresses() {
        let port = free_port().expect("a port");
        let _four = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).expect("free");
        let six = TcpListener::bind((Ipv6Addr::LOCALHOST, port));
        assert!(!matches!(six, Err(e) if e.kind() == ErrorKind::AddrInUse));
    }

    fn v4(a: &str) -> u32 {
        u32::from(a.parse::<Ipv4Addr>().unwrap())
    }

    fn covered(g: &Grant, a: &str) -> bool {
        let a = v4(a);
        g.allow.iter().any(|(net, len)| match net {
            IpAddr::V4(n) => {
                *len == 0 || (u64::from(a ^ u32::from(*n)) >> (32 - u32::from(*len))) == 0
            }
            IpAddr::V6(_) => false,
        })
    }

    #[test]
    fn any_is_every_public_address_and_no_other() {
        let g = grant("any").unwrap();
        assert!(g.names && !g.loopback);
        for public in [
            "1.1.1.1",
            "8.8.8.8",
            "93.184.216.34",
            "223.255.255.255",
            "11.0.0.0",
        ] {
            assert!(covered(&g, public), "{public}");
        }
        for not in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.1.1",
            "172.16.0.1",
            "172.31.255.255",
            "169.254.169.254",
            "100.64.0.1",
            "198.18.0.1",
            "0.0.0.0",
            "224.0.0.251",
            "255.255.255.255",
        ] {
            assert!(!covered(&g, not), "{not}");
        }
        // Each address is in at most one prefix.
        for a in ["1.1.1.1", "172.15.255.255", "172.32.0.0", "198.17.255.255"] {
            let n = g
                .allow
                .iter()
                .filter(|(net, len)| match net {
                    IpAddr::V4(net) => {
                        *len == 0
                            || (u64::from(v4(a) ^ u32::from(*net)) >> (32 - u32::from(*len))) == 0
                    }
                    IpAddr::V6(_) => false,
                })
                .count();
            assert_eq!(n, 1, "{a}");
        }
    }

    /// Peers are offered the loopback when it is named and no LAN is (section 11.13).
    #[test]
    fn peers_are_at_the_loopback_when_it_is_named_and_no_lan_is() {
        for at in [
            "loopback",
            "any,loopback",
            "loopback,any",
            "any,loopback,203.0.113.0/24",
        ] {
            assert!(grant(at).unwrap().peers_at_loopback(), "{at}");
        }
        for not in [
            "any",
            "none",
            "loopback,10.0.0.0/8",
            "any,loopback,192.168.1.0/24",
            "any,loopback,172.20.0.0/16",
            "any,loopback,100.64.0.0/10",
            "any,loopback,fd00::/8",
            "any,192.168.1.0/24",
        ] {
            assert!(!grant(not).unwrap().peers_at_loopback(), "{not}");
        }
        assert!(super::public("203.0.113.0".parse().unwrap(), 24));
        assert!(!super::public("192.168.1.0".parse().unwrap(), 24));
        assert!(!super::public("0.0.0.0".parse().unwrap(), 0));
        assert!(super::public("2001:db8::".parse().unwrap(), 32));
        assert!(!super::public("fd00::".parse().unwrap(), 8));
    }

    /// The line a visitor types for a browser on the same machine and a relay on the Internet,
    /// `--meet <relay> --way-out any,loopback` (section 11.13): the relay's public address, the
    /// name lookup, the loopback (its alias, and peers offered there), and not the LAN.
    #[test]
    fn any_and_loopback_is_the_relay_the_loopback_and_no_lan() {
        let g = grant("any,loopback").unwrap();
        let reaches = |to: &str| g.sockets(None).allows(to.parse().unwrap());
        assert!(g.names);
        assert!(reaches("203.0.113.7:443") && reaches("[2001:db8::7]:443"));
        assert!(reaches("127.0.0.1:40000"));
        for refused in ["192.168.1.20:50000", "10.89.7.2:50000", "172.20.0.5:50000"] {
            assert!(!reaches(refused), "{refused}");
        }
        assert!(g.host_loopback() && g.peers_at_loopback());
    }

    #[test]
    fn the_grant_is_what_the_value_names() {
        assert_eq!(grant("none").unwrap(), Grant::default());
        let lo = grant("loopback").unwrap();
        assert!(lo.loopback && lo.names);
        assert!(covered(&lo, "127.0.0.1") && !covered(&lo, "127.0.0.2"));
        let one = grant("203.0.113.0/24,loopback").unwrap();
        assert!(covered(&one, "203.0.113.9") && covered(&one, "127.0.0.1"));
        assert!(!covered(&one, "203.0.114.1"));
        for bad in ["", "all", "10.0.0.0/33", "10.0.0.0", "none,any"] {
            assert!(grant(bad).is_err(), "{bad:?}");
        }
    }

    /// What a box that meets reaches and hears for its peers, case by case (decision 0067,
    /// section 11.10): the host's grant as wasmnet's host applies it.
    #[test]
    fn what_a_box_that_meets_reaches_for_its_peers() {
        let reaches = |value: &str, stun: Option<&str>, to: &str| {
            let mut g = grant(value).unwrap();
            g.stun = stun.map(|s| super::stun(s).unwrap());
            g.sockets(None).allows(to.parse().unwrap())
        };
        // `--meet` alone: public addresses, not the LAN, not the loopback.
        assert!(reaches("any", None, "203.0.113.7:50000"));
        assert!(reaches("any", None, "[2001:db8::7]:50000"));
        for refused in ["192.168.1.20:50000", "10.0.0.5:50000", "127.0.0.1:3478"] {
            assert!(!reaches("any", None, refused), "{refused}");
        }
        // The LAN named: that prefix, and no other private one.
        let lan = "any,192.168.1.0/24";
        assert!(reaches(lan, None, "192.168.1.20:50000"));
        assert!(reaches(lan, None, "203.0.113.7:50000"));
        assert!(!reaches(lan, None, "192.168.2.20:50000"));
        assert!(!reaches(lan, None, "10.0.0.5:50000"));
        // The loopback named: the machine's own, every port.
        assert!(reaches("loopback", None, "127.0.0.1:40000"));
        assert!(!reaches("loopback", None, "203.0.113.7:50000"));
        // A STUN server at an address: that address and port alone, even on the loopback or the
        // LAN, and only in the box router's sense of the loopback when the server is there.
        assert!(reaches("any", Some("127.0.0.1:3478"), "127.0.0.1:3478"));
        assert!(!reaches("any", Some("127.0.0.1:3478"), "127.0.0.1:3479"));
        assert!(reaches("any", Some("192.168.1.2:3478"), "192.168.1.2:3478"));
        assert!(!reaches(
            "any",
            Some("192.168.1.2:3478"),
            "192.168.1.3:3478"
        ));
        // By name: nothing added; where it leads, the rest of the grant decides.
        assert!(!reaches("any", Some("localhost:3478"), "127.0.0.1:3478"));
        let mut g = grant("any").unwrap();
        g.stun = Some(super::stun("127.0.0.1:3478").unwrap());
        assert!(g.host_loopback() && !g.peers_at_loopback());
        g.stun = Some(super::stun("stun.example.org:3478").unwrap());
        assert!(!g.host_loopback());
        for bad in ["stun.example.org", "[::1]:3478", "203.0.113.7:0"] {
            assert!(super::stun(bad).is_err(), "{bad}");
        }
    }
}
