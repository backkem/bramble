//! The glue: exports `wasi:cli/run@0.3.0` (world `wasmnet:app/app`), answers mDNS on one IPv4
//! UDP socket joined to 224.0.0.251, and relays every TCP connection it accepts to its box's
//! layer 7 router. Compiled for wasm only.
//!
//! One component-model task. `run` polls the accept stream, the mDNS socket, the responder's
//! next deadline and every relay; nothing is spawned. A relay hands each side's receive stream to
//! the other side's send, so the netstack moves the bytes and the front never reads them.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::future::{IntoFuture as _, poll_fn};
use std::net::{Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::task::Poll;

use wasip3::clocks::monotonic_clock;
use wasip3::sockets::types::{
    ErrorCode, IpAddress, IpAddressFamily, IpSocketAddress, TcpSocket, UdpSocket,
};
use wasmnet_app_kit::{to_std, to_wit};
use wasmnet_wire::dns::{MDNS_PORT, MDNS_V4};
use wit_bindgen::StreamReader;

use crate::{APP, Dest, Note, Packet, Responder, Settings, group};

wasmnet_app_kit::app_bindings!();

use wasi::config::store;
use wasmnet::sockets_ext::multicast;

/// The listen backlog asked of the netstack (it honours up to 64).
const BACKLOG: u64 = 64;
/// The most connections relayed at once; past it a new one is closed at once.
const MAX_RELAYS: usize = 256;
/// How long connecting to the box's router may take, in ns.
const CONNECT_NS: u64 = 3_000_000_000;

fn emit(notes: Vec<Note>) {
    for (kind, fields) in notes {
        let fields: Vec<(&str, String)> = fields
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect();
        event(kind, &fields);
    }
}

/// The mDNS socket: port 5353 on IPv4, joined to the group, hop limit 255, loopback off.
fn open_mdns() -> Result<UdpSocket, String> {
    let err = |what: &str, e: ErrorCode| format!("mdns {what}: {e:?}");
    let s = UdpSocket::create(IpAddressFamily::Ipv4).map_err(|e| err("create", e))?;
    s.bind(to_wit(SocketAddr::from((Ipv4Addr::UNSPECIFIED, MDNS_PORT))))
        .map_err(|e| err("bind", e))?;
    let [a, b, c, d] = MDNS_V4.octets();
    multicast::join_multicast_group(&s, IpAddress::Ipv4((a, b, c, d)), 1)
        .map_err(|e| err("join", e))?;
    multicast::set_multicast_hop_limit(&s, 255).map_err(|e| err("hop limit", e))?;
    multicast::set_multicast_loopback(&s, false).map_err(|e| err("loopback", e))?;
    multicast::set_multicast_interface(&s, 1).map_err(|e| err("interface", e))?;
    s.set_unicast_hop_limit(255)
        .map_err(|e| err("unicast hop limit", e))?;
    Ok(s)
}

/// The TCP listener for visitors.
fn listen(port: u16) -> Result<(TcpSocket, StreamReader<TcpSocket>), String> {
    let at = SocketAddr::from((Ipv4Addr::UNSPECIFIED, port));
    let listener =
        TcpSocket::create(IpAddressFamily::Ipv4).map_err(|e| format!("create: {e:?}"))?;
    listener
        .set_listen_backlog_size(BACKLOG)
        .map_err(|e| format!("backlog: {e:?}"))?;
    listener
        .bind(to_wit(at))
        .map_err(|e| format!("bind {at}: {e:?}"))?;
    let incoming = listener.listen().map_err(|e| format!("listen: {e:?}"))?;
    Ok((listener, incoming))
}

async fn send_all(socket: &UdpSocket, packets: Vec<Packet>) {
    for p in packets {
        let to = match p.to {
            Dest::Group => group(),
            Dest::Unicast(a) => a,
        };
        // A send that fails (no route to a querier) is the querier's loss, not the front's.
        let _ = socket.send(p.message.encode(), Some(to_wit(to))).await;
    }
}

/// Waits until `ns` from now.
async fn sleep_ns(ns: u64) {
    monotonic_clock::wait_until(monotonic_clock::now().saturating_add(ns)).await;
}

/// Connects to the box's router within [`CONNECT_NS`].
async fn connect(to: SocketAddr) -> Result<TcpSocket, String> {
    let family = if to.is_ipv4() {
        IpAddressFamily::Ipv4
    } else {
        IpAddressFamily::Ipv6
    };
    let socket = TcpSocket::create(family).map_err(|e| format!("{e:?}"))?;
    let mut connecting = Box::pin(socket.connect(to_wit(to)));
    let mut timer = Box::pin(sleep_ns(CONNECT_NS));
    let done = poll_fn(|cx| {
        if let Poll::Ready(r) = connecting.as_mut().poll(cx) {
            return Poll::Ready(Some(r));
        }
        if timer.as_mut().poll(cx).is_ready() {
            return Poll::Ready(None);
        }
        Poll::Pending
    })
    .await;
    drop(connecting);
    match done {
        Some(Ok(())) => Ok(socket),
        Some(Err(e)) => Err(format!("{e:?}")),
        None => Err("timeout".to_owned()),
    }
}

/// Relays one visitor's connection to the box's router until both directions have ended.
async fn relay(visitor: TcpSocket, from: SocketAddr, to: SocketAddr) {
    let upstream = match connect(to).await {
        Ok(s) => s,
        Err(reason) => {
            event(
                "front-relay-failed",
                &[("from", from.to_string()), ("reason", reason)],
            );
            return;
        }
    };
    let (from_visitor, visitor_done) = visitor.receive();
    let (from_router, router_done) = upstream.receive();
    let up = upstream.send(from_visitor).into_future();
    let down = visitor.send(from_router).into_future();
    let mut up = Box::pin(up);
    let mut down = Box::pin(down);
    let (mut up_done, mut down_done) = (false, false);
    poll_fn(|cx| {
        if !up_done && up.as_mut().poll(cx).is_ready() {
            up_done = true;
        }
        if !down_done && down.as_mut().poll(cx).is_ready() {
            down_done = true;
        }
        if up_done && down_done {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    drop((visitor_done, router_done));
}

type Relay = Pin<Box<dyn Future<Output = ()>>>;
type Accepting = Pin<Box<dyn Future<Output = (StreamReader<TcpSocket>, Option<TcpSocket>)>>>;
type Receiving<'a> =
    Pin<Box<dyn Future<Output = Result<(Vec<u8>, IpSocketAddress), ErrorCode>> + 'a>>;

fn accept_next(mut incoming: StreamReader<TcpSocket>) -> Accepting {
    Box::pin(async move {
        let next = incoming.next().await;
        (incoming, next)
    })
}

enum Wake {
    Accepted(StreamReader<TcpSocket>, Option<TcpSocket>),
    Datagram(Result<(Vec<u8>, IpSocketAddress), ErrorCode>),
    Timer,
}

async fn serve() -> Result<(), String> {
    let pairs = store::get_all().map_err(|e| format!("config: {e:?}"))?;
    let settings = Settings::from_config(pairs)?;
    let mdns = open_mdns()?;
    let (listener, incoming) = listen(settings.listen)?;
    event(
        "front-listening",
        &[
            (
                "address",
                SocketAddr::from((settings.address, settings.listen)).to_string(),
            ),
            ("relay", settings.relay.to_string()),
            ("names", settings.names.join(",")),
        ],
    );
    let mut responder = Responder::new(settings.address, &settings.names, monotonic_clock::now());
    let mut accepting: Option<Accepting> = Some(accept_next(incoming));
    let mut receiving: Receiving<'_> = Box::pin(mdns.receive());
    let mut relays: Vec<Relay> = Vec::new();
    loop {
        let deadline = responder.next_deadline();
        let mut timer = deadline.map(|t| Box::pin(monotonic_clock::wait_until(t)));
        let wake = poll_fn(|cx| {
            relays.retain_mut(|r| r.as_mut().poll(cx).is_pending());
            if let Some(a) = accepting.as_mut()
                && let Poll::Ready((incoming, next)) = a.as_mut().poll(cx)
            {
                accepting = None;
                return Poll::Ready(Wake::Accepted(incoming, next));
            }
            if let Poll::Ready(d) = receiving.as_mut().poll(cx) {
                return Poll::Ready(Wake::Datagram(d));
            }
            if let Some(t) = timer.as_mut()
                && t.as_mut().poll(cx).is_ready()
            {
                return Poll::Ready(Wake::Timer);
            }
            Poll::Pending
        })
        .await;
        drop(timer);
        let now = monotonic_clock::now();
        let (packets, notes) = match wake {
            Wake::Accepted(incoming, Some(visitor)) => {
                accepting = Some(accept_next(incoming));
                if relays.len() < MAX_RELAYS {
                    let from = visitor
                        .get_remote_address()
                        .map(to_std)
                        .unwrap_or_else(|_| SocketAddr::from(([0, 0, 0, 0], 0)));
                    relays.push(Box::pin(relay(visitor, from, settings.relay)));
                }
                continue;
            }
            Wake::Accepted(_, None) => {
                drop(listener);
                return Err("the accept stream ended".to_owned());
            }
            Wake::Datagram(got) => {
                receiving = Box::pin(mdns.receive());
                match got {
                    Ok((data, from)) => responder.on_packet(now, to_std(from), &data),
                    Err(e) => return Err(format!("mdns receive: {e:?}")),
                }
            }
            Wake::Timer => responder.tick(now),
        };
        emit(notes);
        send_all(&mdns, packets).await;
    }
}

struct Front;

impl exports::wasi::cli::run::Guest for Front {
    async fn run() -> Result<(), ()> {
        serve().await.map_err(|reason| {
            event("front-error", &[("reason", format!("{APP}: {reason}"))]);
        })
    }
}

export!(Front);
