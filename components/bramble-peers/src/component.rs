//! The glue: exports `bramble:meeting/peers`. Each peer is a [`Link`] on a UDP socket of its own
//! from the netstack the image composes it with, bound at the device's address (`ipv4`, the
//! netstack's own key) on a port the netstack picks; its STUN servers are
//! `app.bramble-peers.stun`, comma-separated, each `<address>:<port>` or `<name>:<port>` (a name
//! is looked up through the netstack, so the device's `dns`), none if unset; all are asked at
//! once; `app.bramble-peers.loopback`, if set, is the inside address at which the device reaches
//! its machine's loopback (`Link::loopback_at`). A peer is driven from its own `next`, which the meeting always has pending: the socket's
//! next datagram, a name's lookup, the link's deadline and its datagrams to send, one at a time.
//! Time is the device's monotonic clock, the STUN transaction id the device's random bytes. Writes
//! its lines on stdout: per server `peers-gathered server=<s> mapped=<address> candidate=<line or
//! same>` or `peers-ungathered server=<s> ...`, `peers-open` with what the handshake cost,
//! `peers-unlinked offered=<addresses> heard=<addresses> ...` when it ended without a channel
//! (with the words a person needs), and `peers-over`. Compiled for wasm only.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::cell::{OnceCell, RefCell};
use std::future::{Future, poll_fn};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use wasip3::clocks::monotonic_clock;
use wasip3::sockets::ip_name_lookup;
use wasip3::sockets::types::{
    ErrorCode, IpAddress, IpAddressFamily, IpSocketAddress, Ipv4SocketAddress, Ipv6SocketAddress,
    UdpSocket,
};

use crate::{Event, Link, Note};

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

type Boxed<T> = Pin<Box<dyn Future<Output = T>>>;
/// A datagram received, or why not.
type Received = Result<(Vec<u8>, IpSocketAddress), ErrorCode>;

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

/// Addresses as a line says them: comma-separated, or `none`.
fn listed(addresses: &[SocketAddr]) -> String {
    if addresses.is_empty() {
        return "none".to_owned();
    }
    let all: Vec<String> = addresses.iter().map(SocketAddr::to_string).collect();
    all.join(",")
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

/// One peer: its link, its socket and what is in flight on them.
#[derive(Default)]
struct State {
    link: Option<Link>,
    socket: Option<Rc<UdpSocket>>,
    receiving: Option<Boxed<Received>>,
    sending: Option<Boxed<()>>,
    timer: Option<(Instant, Boxed<()>)>,
    /// Names of STUN servers being looked up.
    lookups: Vec<(String, Boxed<Option<SocketAddr>>)>,
    waker: Option<Waker>,
    opened: bool,
}

impl State {
    fn wake(&mut self) {
        if let Some(w) = self.waker.take() {
            w.wake();
        }
    }
}

/// One peer connection.
struct Wire(Rc<RefCell<State>>);

/// What a dropped peer had in flight: its calls on the socket and the clock, its lookups, the
/// socket.
type InFlight = (
    Option<Boxed<Received>>,
    Option<Boxed<()>>,
    Option<(Instant, Boxed<()>)>,
    Vec<(String, Boxed<Option<SocketAddr>>)>,
    Option<Rc<UdpSocket>>,
);

thread_local! {
    /// What dropped peers had in flight, until a peer's `next` drops it. A resource's drop is a
    /// synchronous call, and dropping a call still in flight there cancels it, which blocks when
    /// the callee has not finished: the component model traps (`cannot block a synchronous task
    /// before returning`). `next` is an asynchronous call, where cancelling may wait (decision
    /// 0067, section 11.13).
    static DROPPED: RefCell<Vec<InFlight>> = const { RefCell::new(Vec::new()) };
    /// The words of links dropped without a channel, to be said by a peer's `next`: writing to
    /// stdout may wait too.
    static UNSAID: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

impl Drop for Wire {
    fn drop(&mut self) {
        if let Ok(mut s) = self.0.try_borrow_mut() {
            let in_flight = (
                s.receiving.take(),
                s.sending.take(),
                s.timer.take(),
                std::mem::take(&mut s.lookups),
                s.socket.take(),
            );
            // Given up by the meeting before it ended by itself: said once, as an end is.
            if let Some(link) = s.link.take()
                && link.opened().is_none()
            {
                UNSAID.with_borrow_mut(|u| u.push(unlinked(&link)));
            }
            DROPPED.with_borrow_mut(|d| d.push(in_flight));
        }
    }
}

impl Wire {
    fn with(&self, f: impl FnOnce(&mut Link)) {
        let mut s = self.0.borrow_mut();
        if let Some(link) = s.link.as_mut() {
            f(link);
        }
        s.wake();
    }
}

impl GuestPeer for Wire {
    fn new() -> Self {
        let mut state = State::default();
        if let Some((socket, local)) = socket() {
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
            state.link = Link::new(now(), local, &at, id).ok();
            if let Some(link) = state.link.as_mut() {
                if let Some(inside) = setting(LOOPBACK_KEY).and_then(|v| v.parse().ok()) {
                    link.loopback_at(inside);
                }
                for s in servers {
                    if let Server::Named(name, port) = s {
                        link.await_server();
                        let lookup = Box::pin(look_up(name.clone(), port, local.ip()));
                        state.lookups.push((format!("{name}:{port}"), lookup));
                    }
                }
            }
            state.socket = Some(Rc::new(socket));
        }
        Wire(Rc::new(RefCell::new(state)))
    }

    fn describe(&self, offer: bool) {
        self.with(|l| l.describe(offer));
    }

    fn set_remote(&self, offer: bool, sdp: String) {
        self.with(|l| l.set_remote(offer, &sdp));
    }

    fn add_candidate(&self, candidate: String) {
        self.with(|l| l.add_candidate(&candidate));
    }

    fn send(&self, channel: u16, text: bool, data: Vec<u8>) {
        self.with(|l| {
            l.send(channel, text, &data);
        });
    }

    async fn next(&self) -> Option<WitEvent> {
        // Here, in an asynchronous call, what dropped peers had in flight may be cancelled.
        drop(DROPPED.with_borrow_mut(std::mem::take));
        for words in UNSAID.with_borrow_mut(std::mem::take) {
            println!("{words}");
        }
        let state = self.0.clone();
        poll_fn(move |cx| poll_next(&state, cx)).await
    }
}

/// What a link that ended, or was dropped, without a channel says: what each side offered, and
/// why that may be.
fn unlinked(link: &Link) -> String {
    let why = if link.heard().is_empty() {
        "it heard no address it can use: a browser offers only an mDNS name, and is learnt from \
         its checks, which reach the box only from an address its grant names (--way-out: \
         `loopback` for a browser on this machine, the LAN's prefix for one on the LAN)"
    } else {
        "no pair of these candidates worked before the link ended. Behind routers that each give \
         every destination a port of its own, at both ends, a link needs a relay server (TURN), \
         which a box does not have; an address the box's grant does not name (--way-out) is \
         neither reached nor heard"
    };
    format!(
        "peers-unlinked offered={} heard={}: {why}",
        listed(link.offered()),
        listed(link.heard())
    )
}

fn counters(c: crate::Counters) -> String {
    format!(
        "sent={} sent-bytes={} received={} received-bytes={}",
        c.sent, c.sent_bytes, c.received, c.received_bytes
    )
}

/// Drives the peer until it has an event, or until nothing can move without a wake.
fn poll_next(state: &Rc<RefCell<State>>, cx: &mut Context<'_>) -> Poll<Option<WitEvent>> {
    let mut guard = state.borrow_mut();
    let s = &mut *guard;
    loop {
        let Some(link) = s.link.as_mut() else {
            return Poll::Ready(None);
        };
        while let Some(note) = link.poll_note() {
            match note {
                Note::Reflexive {
                    server,
                    mapped,
                    candidate,
                } => println!(
                    "peers-gathered server={server} mapped={mapped} candidate={}",
                    candidate.map_or_else(|| "same".to_owned(), |l| l.replace(' ', "_"))
                ),
                Note::Silent { server } => println!(
                    "peers-ungathered server={server} tries={}: no answer; the link does \
                     without it",
                    crate::STUN_TRIES
                ),
            }
        }
        if let Some(e) = link.poll_event() {
            if matches!(e, Event::ChannelOpen(_)) && !s.opened {
                s.opened = true;
                if let Some((after, c)) = link.opened() {
                    println!("peers-open after-ms={} {}", after.as_millis(), counters(c));
                }
            }
            return Poll::Ready(Some(match e {
                Event::Description { offer, sdp } => WitEvent::Description((offer, sdp)),
                Event::Candidate(line) => WitEvent::Candidate(line),
                Event::ChannelOpen(c) => WitEvent::ChannelOpen(c),
                Event::Message {
                    channel,
                    text,
                    data,
                } => WitEvent::Message((channel, text, data)),
            }));
        }
        if link.is_over() {
            if link.opened().is_none() {
                println!("{}", unlinked(link));
            }
            println!("peers-over {}", counters(link.counters()));
            s.link = None;
            return Poll::Ready(None);
        }
        let mut moved = false;
        let mut i = 0;
        while let Some((name, lookup)) = s.lookups.get_mut(i) {
            if let Poll::Ready(found) = lookup.as_mut().poll(cx) {
                match found {
                    Some(at) => println!("peers-looked-up server={name} address={at}"),
                    None => println!(
                        "peers-ungathered server={name} lookup=failed: the name found no \
                         address; the link does without it"
                    ),
                }
                link.server_known(found);
                // The lookup is over: its finished future goes.
                drop(s.lookups.remove(i));
                moved = true;
            } else {
                i += 1;
            }
        }
        if s.sending.is_none()
            && let Some(socket) = s.socket.clone()
            && let Some((to, bytes)) = link.poll_transmit()
        {
            s.sending = Some(Box::pin(async move {
                // A datagram the stack cannot send now is lost, as on any network.
                let _ = socket.send(bytes, Some(to_wit(to))).await;
            }));
        }
        if let Some(f) = s.sending.as_mut()
            && f.as_mut().poll(cx).is_ready()
        {
            s.sending = None;
            moved = true;
        }
        if s.receiving.is_none()
            && let Some(socket) = s.socket.clone()
        {
            s.receiving = Some(Box::pin(async move { socket.receive().await }));
        }
        if let Some(f) = s.receiving.as_mut()
            && let Poll::Ready(r) = f.as_mut().poll(cx)
        {
            s.receiving = None;
            moved = true;
            match r {
                Ok((data, from)) => link.receive(now(), to_std(from), &data),
                // A socket that fails receives no more; ICE gives the link up in time.
                Err(_) => s.socket = None,
            }
        }
        let deadline = link.deadline();
        if s.timer.as_ref().is_none_or(|(at, _)| deadline < *at) {
            s.timer = Some((
                deadline,
                Box::pin(monotonic_clock::wait_until(mark(deadline))),
            ));
        }
        if let Some((_, f)) = s.timer.as_mut()
            && f.as_mut().poll(cx).is_ready()
        {
            s.timer = None;
            link.timeout(now());
            moved = true;
        }
        if !moved {
            s.waker = Some(cx.waker().clone());
            return Poll::Pending;
        }
    }
}

struct Peers;

impl Guest for Peers {
    type Peer = Wire;
}

export!(Peers);
