//! The glue: exports `bramble:meeting/peers`. Each peer is a [`Link`] on a UDP socket of its own
//! from the netstack the image composes it with, bound at the device's address (`ipv4`, the
//! netstack's own key) on a port the netstack picks; its STUN servers are
//! `app.bramble-peers.stun`, comma-separated, each `<address>:<port>` or `<name>:<port>` (a name
//! is looked up through the netstack, so the device's `dns`), none if unset; all are asked at
//! once; `app.bramble-peers.loopback`, if set, is the inside address at which the device reaches
//! its machine's loopback (`Link::loopback_at`). One task moves a peer, whatever `next` waits
//! (`drive.rs`). Time is the device's monotonic clock, the STUN transaction id the device's random
//! bytes. Its lines are on stdout: per server `peers-gathered server=<s> mapped=<address>
//! candidate=<line or same>` or `peers-ungathered server=<s> ...`, `peers-open` with what the
//! handshake cost, `peers-unlinked offered=<addresses> heard=<addresses> ...` when it ended without
//! a channel (with the words a person needs), and `peers-over`. Compiled for wasm only.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::cell::OnceCell;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::rc::Rc;
use std::time::{Duration, Instant};

use wasip3::clocks::monotonic_clock;
use wasip3::sockets::ip_name_lookup;
use wasip3::sockets::types::{
    IpAddress, IpAddressFamily, IpSocketAddress, Ipv4SocketAddress, Ipv6SocketAddress, UdpSocket,
};

use crate::drive::{Boxed, Datagram, Lookup, Place, Wire, unsaid};
use crate::{Event, Link};

wit_bindgen::generate!({
    inline: "package bramble:peers-device; world peers-device {
        import wasi:config/store@0.2.0-rc.1;
        export bramble:meeting/peers@0.1.0;
    }",
    path: "../bramble-meeting/wit",
    generate_all,
});

use exports::bramble::meeting::peers::{Event as WitEvent, Guest, GuestPeer};
use wasi::config::store as config;

/// The config key of the STUN server.
const STUN_KEY: &str = "app.bramble-peers.stun";
/// The config key of the inside address at which the device reaches its machine's loopback
/// (`Link::loopback_at`), set by the box's description; none: no translation.
const LOOPBACK_KEY: &str = "app.bramble-peers.loopback";

/// The device's clock as str0m's `Instant`s: one `Instant` taken at the first use, moved on by
/// the monotonic clock's marks.
struct Clock {
    base: Instant,
    mark: u64,
}

thread_local! {
    static CLOCK: OnceCell<Clock> = const { OnceCell::new() };
}

fn with_clock<R>(f: impl FnOnce(&Clock) -> R) -> R {
    CLOCK.with(|c| {
        f(c.get_or_init(|| Clock {
            base: Instant::now(),
            mark: monotonic_clock::now(),
        }))
    })
}

fn now() -> Instant {
    with_clock(|c| c.base + Duration::from_nanos(monotonic_clock::now().saturating_sub(c.mark)))
}

fn mark(at: Instant) -> u64 {
    with_clock(|c| {
        let after = at.saturating_duration_since(c.base).as_nanos();
        c.mark
            .saturating_add(u64::try_from(after).unwrap_or(u64::MAX))
    })
}

fn to_wit(a: SocketAddr) -> IpSocketAddress {
    match a {
        SocketAddr::V4(v) => {
            let [a, b, c, d] = v.ip().octets();
            IpSocketAddress::Ipv4(Ipv4SocketAddress {
                port: v.port(),
                address: (a, b, c, d),
            })
        }
        SocketAddr::V6(v) => {
            let [a, b, c, d, e, f, g, h] = v.ip().segments();
            IpSocketAddress::Ipv6(Ipv6SocketAddress {
                port: v.port(),
                flow_info: v.flowinfo(),
                address: (a, b, c, d, e, f, g, h),
                scope_id: v.scope_id(),
            })
        }
    }
}

fn to_std(a: IpSocketAddress) -> SocketAddr {
    match a {
        IpSocketAddress::Ipv4(v) => {
            let (a, b, c, d) = v.address;
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(a, b, c, d)), v.port)
        }
        IpSocketAddress::Ipv6(v) => {
            let (a, b, c, d, e, f, g, h) = v.address;
            SocketAddr::new(IpAddr::V6(Ipv6Addr::new(a, b, c, d, e, f, g, h)), v.port)
        }
    }
}

fn setting(key: &str) -> Option<String> {
    config::get(key).ok().flatten()
}

/// A STUN server as the setting names it.
enum Server {
    /// At an address.
    At(SocketAddr),
    /// A name to look up, and its port.
    Named(String, u16),
}

/// The STUN servers `app.bramble-peers.stun` names; an entry that is neither an address and a
/// port nor a name and a port is left out.
fn servers() -> Vec<Server> {
    let Some(value) = setting(STUN_KEY) else {
        return Vec::new();
    };
    value
        .split(',')
        .map(str::trim)
        .filter_map(|entry| {
            if let Ok(at) = entry.parse() {
                return Some(Server::At(at));
            }
            let (name, port) = entry.rsplit_once(':')?;
            let port: u16 = port.parse().ok().filter(|p| *p != 0)?;
            let named = !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
            named.then(|| Server::Named(name.to_owned(), port))
        })
        .collect()
}

fn from_wit(a: IpAddress) -> IpAddr {
    match a {
        IpAddress::Ipv4((a, b, c, d)) => IpAddr::V4(Ipv4Addr::new(a, b, c, d)),
        IpAddress::Ipv6((a, b, c, d, e, f, g, h)) => {
            IpAddr::V6(Ipv6Addr::new(a, b, c, d, e, f, g, h))
        }
    }
}

/// The first address of `name` in the family of `like`, at `port`, through the netstack's
/// lookup (the device's `dns`).
async fn look_up(name: String, port: u16, like: IpAddr) -> Option<SocketAddr> {
    let list = ip_name_lookup::resolve_addresses(name).await.ok()?;
    list.into_iter()
        .map(from_wit)
        .find(|a| a.is_ipv4() == like.is_ipv4())
        .map(|a| SocketAddr::new(a, port))
}

/// The device's IPv4 address: the netstack's `ipv4`, without its prefix length.
fn device_address() -> IpAddr {
    setting("ipv4")
        .and_then(|v| v.split('/').next().and_then(|a| a.parse().ok()))
        .unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
}

/// A socket bound at the device's address, and its address with the port the netstack gave.
fn socket() -> Option<(UdpSocket, SocketAddr)> {
    let ip = device_address();
    let family = if ip.is_ipv4() {
        IpAddressFamily::Ipv4
    } else {
        IpAddressFamily::Ipv6
    };
    let s = UdpSocket::create(family).ok()?;
    s.bind(to_wit(SocketAddr::new(ip, 0))).ok()?;
    let port = to_std(s.get_local_address().ok()?).port();
    Some((s, SocketAddr::new(ip, port)))
}

/// A link's place on this device: its socket, the device's clock and stdout.
struct Device(Rc<UdpSocket>);

impl Place for Device {
    fn now(&self) -> Instant {
        now()
    }

    fn say(&self, words: &str) {
        println!("{words}");
    }

    fn receive(&self) -> Boxed<Option<Datagram>> {
        let socket = self.0.clone();
        Box::pin(async move {
            let (data, from) = socket.receive().await.ok()?;
            Some((data, to_std(from)))
        })
    }

    fn send(&self, to: SocketAddr, bytes: Vec<u8>) -> Boxed<()> {
        let socket = self.0.clone();
        Box::pin(async move {
            let _ = socket.send(bytes, Some(to_wit(to))).await;
        })
    }

    fn wait_until(&self, at: Instant) -> Boxed<()> {
        Box::pin(monotonic_clock::wait_until(mark(at)))
    }
}

/// A new peer's link and place, and the names it has to look up.
fn made() -> Option<(Link, Device, Vec<Lookup>)> {
    let (socket, local) = socket()?;
    let servers = servers();
    let at: Vec<SocketAddr> = servers
        .iter()
        .filter_map(|s| match s {
            Server::At(a) => Some(*a),
            Server::Named(..) => None,
        })
        .collect();
    let mut id = [0u8; 12];
    let random = wasip3::random::random::get_random_bytes(12);
    for (b, r) in id.iter_mut().zip(random) {
        *b = r;
    }
    let mut link = Link::new(now(), local, &at, id).ok()?;
    if let Some(inside) = setting(LOOPBACK_KEY).and_then(|v| v.parse().ok()) {
        link.loopback_at(inside);
    }
    let mut lookups: Vec<Lookup> = Vec::new();
    for s in servers {
        if let Server::Named(name, port) = s {
            link.await_server();
            let lookup = Box::pin(look_up(name.clone(), port, local.ip()));
            lookups.push((format!("{name}:{port}"), lookup));
        }
    }
    Some((link, Device(Rc::new(socket)), lookups))
}

/// One peer connection.
struct OwnPeer(Wire<Device>);

impl GuestPeer for OwnPeer {
    fn new() -> Self {
        OwnPeer(Wire::new(made()))
    }

    fn describe(&self, offer: bool) {
        self.0.ask(|l| l.describe(offer));
    }

    fn set_remote(&self, offer: bool, sdp: String) {
        self.0.ask(|l| l.set_remote(offer, &sdp));
    }

    fn add_candidate(&self, candidate: String) {
        self.0.ask(|l| l.add_candidate(&candidate));
    }

    fn send(&self, channel: u16, text: bool, data: Vec<u8>) {
        self.0.ask(|l| {
            l.send(channel, text, &data);
        });
    }

    async fn next(&self) -> Option<WitEvent> {
        for words in unsaid() {
            println!("{words}");
        }
        self.0.next(wit_bindgen::spawn_local).await.map(to_event)
    }
}

fn to_event(e: Event) -> WitEvent {
    match e {
        Event::Description { offer, sdp } => WitEvent::Description((offer, sdp)),
        Event::Candidate(line) => WitEvent::Candidate(line),
        Event::ChannelOpen(c) => WitEvent::ChannelOpen(c),
        Event::Message {
            channel,
            text,
            data,
        } => WitEvent::Message((channel, text, data)),
    }
}

struct Peers;

impl Guest for Peers {
    type Peer = OwnPeer;
}

export!(Peers);
