//! The edge: a tunnel of frames between the box's fabric and other hosts, one Ethernet frame per
//! UDP datagram (decision 0051), and the hello by which hosts on one LAN find each other for it
//! (decision 0054).
//!
//! Each peer host is one edge port of the box's switch. A frame the switch sends out of edge
//! port `k` leaves as one datagram to peer `k`; a datagram from peer `k` enters the switch at
//! edge port `k`. The host reads nothing in a frame: which peer a frame goes to is the switch's
//! choice (it learns MACs), and a datagram from an address that is no peer is dropped and
//! counted. Nothing here needs a privilege: it is an ordinary UDP socket.
//!
//! **The hello.** Peers given with `--peer` take the first ports. With the hello on, the host
//! also sends `HELLO` from the tunnel's socket to a multicast group every `HELLO_EVERY`, and
//! listens on the group: a hello from an address that is not its own and not yet a peer makes
//! that address a peer on the next free one of `HEARD_PORTS` ports, and is answered with a
//! hello at once; a peer heard from by no hello for `HEARD_FOR` is forgotten and its port
//! freed. The hello says only that a frame tunnel listens at its source address: who is behind
//! it is the node's to say, over the tunnel, by mDNS. The host compares the hello's bytes and
//! reads its source address, nothing else.
//!
//! **What it lets in.** Any process that can send to the group can make itself a peer, and then
//! put frames on the box's switch (as any peer can: the tunnel is not authenticated, decision
//! 0053). So the hello, like the tunnel, stays on the loopback interface: [`Edge::open`]
//! refuses any other until the tunnel carries a key (R5).

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol, SockRef, Socket, Type};

use crate::host::Handle;
use crate::pace::Input;

/// The largest datagram read: an Ethernet frame of the fabric's MTU (1500 + 14) fits with room.
const MAX_DATAGRAM: usize = 65_535;

/// The hello's group: organisation-local scope (RFC 2365), chosen by decision 0054.
pub(crate) const HELLO_GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 98, 114);
/// The hello's port when `--hello` does not name one.
pub const HELLO_PORT: u16 = 7099;
/// The hello: these bytes, and only these.
pub(crate) const HELLO: &[u8] = b"bramble-tunnel 1";
/// How often a host says hello.
const HELLO_EVERY: Duration = Duration::from_secs(2);
/// How long a peer heard by hello stays a peer without another.
const HEARD_FOR: Duration = Duration::from_secs(10);
/// How many edge ports the peers heard by hello may take.
pub(crate) const HEARD_PORTS: usize = 16;

/// One edge port's peer: its address, and when it last said hello (`None`: given by `--peer`).
type Slot = Option<(SocketAddr, Option<Instant>)>;

/// The host's side of the edge: its socket and its peers, in edge port order.
pub struct Edge {
    socket: UdpSocket,
    slots: Arc<Mutex<Vec<Slot>>>,
}

/// Where the hello goes: the group's port, and the interface it is sent and heard on.
#[derive(Clone, Copy, Debug)]
pub struct Hello {
    /// The group's port.
    pub port: u16,
    /// The interface it is sent and heard on.
    pub interface: Ipv4Addr,
}

impl Edge {
    /// Binds `listen`, starts the thread that hands every datagram from a peer to the box of
    /// `inputs`, and with `hello`, the thread that says and hears it. Refuses an address, a peer
    /// or a hello interface other than the loopback: neither the tunnel nor the hello is
    /// authenticated (decisions 0053 and 0054).
    pub fn open(
        listen: SocketAddr,
        peers: Vec<SocketAddr>,
        hello: Option<Hello>,
        inputs: &Handle,
    ) -> Result<Edge, String> {
        if !listen.ip().is_loopback() || peers.iter().any(|p| !p.ip().is_loopback()) {
            return Err("--listen and --peer: the loopback address only".to_owned());
        }
        if hello.is_some_and(|h| !h.interface.is_loopback()) {
            return Err("--lan: the loopback address only".to_owned());
        }
        Edge::bind(listen, peers, hello, inputs.0.clone())
            .map_err(|e| format!("binding {listen}: {e}"))
    }

    fn bind(
        listen: SocketAddr,
        peers: Vec<SocketAddr>,
        hello: Option<Hello>,
        inputs: Sender<Input>,
    ) -> std::io::Result<Edge> {
        let socket = UdpSocket::bind(listen)?;
        let mut slots: Vec<Slot> = peers.into_iter().map(|p| Some((p, None))).collect();
        if hello.is_some() {
            slots.extend(std::iter::repeat_n(None, HEARD_PORTS));
        }
        let slots = Arc::new(Mutex::new(slots));
        let reader = socket.try_clone()?;
        let known = Arc::clone(&slots);
        let frames = inputs.clone();
        thread::Builder::new()
            .name("edge".to_owned())
            .spawn(move || {
                let mut buf = vec![0u8; MAX_DATAGRAM];
                loop {
                    let input = match reader.recv_from(&mut buf) {
                        Ok((n, from)) => match port_of(&known, from) {
                            Some(k) => Input::Frame(k, buf.get(..n).unwrap_or_default().to_vec()),
                            None => Input::Stray,
                        },
                        // On Windows a datagram to a peer that is not listening yet comes back
                        // as an error on the next receive (WSAECONNRESET): not fatal.
                        Err(_) => Input::Stray,
                    };
                    if frames.send(input).is_err() {
                        return;
                    }
                }
            })?;
        if let Some(hello) = hello {
            let group = group_socket(hello)?;
            let sender = socket.try_clone()?;
            let tunnel = SockRef::from(&sender);
            tunnel.set_multicast_if_v4(&hello.interface)?;
            tunnel.set_multicast_loop_v4(true)?;
            tunnel.set_multicast_ttl_v4(1)?;
            let own = socket.local_addr()?;
            let heard = Arc::clone(&slots);
            thread::Builder::new()
                .name("hello".to_owned())
                .spawn(move || say_and_hear(&group, &sender, hello.port, own, &heard, &inputs))?;
        }
        Ok(Edge { socket, slots })
    }

    /// How many edge ports: one per peer given, and [`HEARD_PORTS`] with the hello on.
    pub(crate) fn ports(&self) -> usize {
        self.slots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// The address the socket is bound to (its port, if the host chose one).
    pub fn local(&self) -> String {
        self.socket
            .local_addr()
            .map_or_else(|e| format!("?({e})"), |a| a.to_string())
    }

    /// Sends `frame` to the peer of edge port `k`. A send that fails, or a port with no peer, is
    /// a frame lost on the wire, as on any link; the caller counts it.
    pub(crate) fn send(&self, k: usize, frame: &[u8]) -> bool {
        let peer = self
            .slots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(k)
            .copied()
            .flatten();
        match peer {
            Some((peer, _)) => self.socket.send_to(frame, peer).is_ok(),
            None => false,
        }
    }
}

/// The edge port of the peer at `from`, if it is one.
fn port_of(slots: &Mutex<Vec<Slot>>, from: SocketAddr) -> Option<usize> {
    slots
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .position(|s| s.is_some_and(|(a, _)| a == from))
}

/// The group's socket: its port on the interface, shared with the other hosts on this machine
/// (`SO_REUSEADDR`), joined to the group there. On Windows it is bound to the interface's
/// address; elsewhere to the group's, which is how Linux and macOS deliver a group's datagrams.
fn group_socket(hello: Hello) -> std::io::Result<UdpSocket> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    let at = if cfg!(windows) {
        hello.interface
    } else {
        HELLO_GROUP
    };
    s.bind(&SocketAddrV4::new(at, hello.port).into())?;
    s.join_multicast_v4(&HELLO_GROUP, &hello.interface)?;
    s.set_read_timeout(Some(Duration::from_millis(500)))?;
    Ok(s.into())
}

/// Says hello every [`HELLO_EVERY`] from the tunnel's socket, takes every hello heard on the
/// group's socket, and forgets peers not heard for [`HEARD_FOR`]. Each change is a host line.
fn say_and_hear(
    group: &UdpSocket,
    tunnel: &UdpSocket,
    port: u16,
    own: SocketAddr,
    slots: &Mutex<Vec<Slot>>,
    lines: &Sender<Input>,
) {
    let to = SocketAddrV4::new(HELLO_GROUP, port);
    let mut next = Instant::now();
    let mut buf = [0u8; 64];
    loop {
        let now = Instant::now();
        if now >= next {
            let _ = tunnel.send_to(HELLO, to);
            next = now + HELLO_EVERY;
            let mut slots = slots.lock().unwrap_or_else(PoisonError::into_inner);
            for (k, slot) in slots.iter_mut().enumerate() {
                if let Some((peer, Some(last))) = *slot
                    && now.duration_since(last) > HEARD_FOR
                {
                    *slot = None;
                    let line = format!("host peer-gone peer={peer} port={k}");
                    if lines.send(Input::Say(line)).is_err() {
                        return;
                    }
                }
            }
        }
        let Ok((n, from)) = group.recv_from(&mut buf) else {
            continue;
        };
        if buf.get(..n) != Some(HELLO) || from == own {
            continue;
        }
        let mut slots = slots.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(slot) = slots.iter_mut().flatten().find(|(a, _)| *a == from) {
            if slot.1.is_some() {
                slot.1 = Some(Instant::now());
            }
            continue;
        }
        let line = match slots.iter().position(Option::is_none) {
            Some(k) => {
                if let Some(slot) = slots.get_mut(k) {
                    *slot = Some((from, Some(Instant::now())));
                }
                // Answered at once, so the other host takes this one as soon.
                next = Instant::now();
                format!("host peer-heard peer={from} port={k}")
            }
            None => format!("host peer-refused peer={from} reason=no-free-port"),
        };
        drop(slots);
        if lines.send(Input::Say(line)).is_err() {
            return;
        }
    }
}
