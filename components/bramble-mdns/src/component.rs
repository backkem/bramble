//! The glue: exports `bramble:node/discovery` (world `bramble:node/mdns-provider`) over one IPv4
//! UDP socket on port 5353 joined to 224.0.0.251. Compiled for wasm only.
//!
//! Nothing runs until the node first calls: the socket is opened then. A waiting `changes`
//! call is where the provider works (it answers, asks, and runs the browser's timers until the
//! boxes heard change); `advertise` announces on the same socket meanwhile, twice a second
//! apart. Both calls share one [`Lan`] in the instance's memory and never hold it across a wait.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::future::poll_fn;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::pin;
use std::rc::Rc;
use std::task::Poll;

use wasip3::clocks::monotonic_clock;
use wasip3::sockets::types::{
    ErrorCode, IpAddress, IpAddressFamily, IpSocketAddress, Ipv4SocketAddress, Ipv6SocketAddress,
    UdpSocket,
};
use wasmnet_wire::dns::{MDNS_PORT, MDNS_V4, Message};

use crate::{ANNOUNCE_INTERVAL_NS, Advert, Change, Dest, Lan, Packet, address_from_config, group};

mod bindings {
    wit_bindgen::generate!({
        world: "bramble:node/mdns-provider@0.1.0",
        path: "../../wit",
        with: {
            "wasi:sockets/types@0.3.0": wasip3::sockets::types,
            "wasi:clocks/types@0.3.0": wasip3::clocks::types,
        },
        generate_all,
    });
}

use bindings::exports::bramble::node::discovery;
use bindings::wasi::config::store;
use bindings::wasmnet::sockets_ext::multicast;

/// The provider's state: the socket and the logic, made at the first call.
struct Provider {
    socket: Rc<UdpSocket>,
    lan: Lan,
}

thread_local! {
    static PROVIDER: RefCell<Option<Provider>> = const { RefCell::new(None) };
}

/// The mDNS socket: port 5353 on IPv4, joined to the group, hop limit 255, loopback off.
fn open_socket() -> Result<UdpSocket, String> {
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

/// The socket, opening it and making the state at the first call.
fn socket() -> Result<Rc<UdpSocket>, String> {
    PROVIDER.with(|p| {
        let mut p = p.borrow_mut();
        if let Some(p) = p.as_ref() {
            return Ok(Rc::clone(&p.socket));
        }
        let pairs = store::get_all().map_err(|e| format!("config: {e:?}"))?;
        let address = address_from_config(&pairs)?;
        let socket = Rc::new(open_socket()?);
        let seed = wasip3::random::insecure::get_insecure_random_u64();
        *p = Some(Provider {
            socket: Rc::clone(&socket),
            lan: Lan::new(address, seed),
        });
        Ok(socket)
    })
}

/// Runs `f` on the state; the caller has made it with [`socket`].
fn with_lan<T>(f: impl FnOnce(&mut Lan) -> T) -> Option<T> {
    PROVIDER.with(|p| p.borrow_mut().as_mut().map(|p| f(&mut p.lan)))
}

fn to_wit(a: SocketAddr) -> IpSocketAddress {
    match a {
        SocketAddr::V4(a) => {
            let [x, y, z, w] = a.ip().octets();
            IpSocketAddress::Ipv4(Ipv4SocketAddress {
                port: a.port(),
                address: (x, y, z, w),
            })
        }
        SocketAddr::V6(a) => {
            let [x0, x1, x2, x3, x4, x5, x6, x7] = a.ip().segments();
            IpSocketAddress::Ipv6(Ipv6SocketAddress {
                port: a.port(),
                flow_info: a.flowinfo(),
                address: (x0, x1, x2, x3, x4, x5, x6, x7),
                scope_id: a.scope_id(),
            })
        }
    }
}

fn to_std(a: IpSocketAddress) -> SocketAddr {
    match a {
        IpSocketAddress::Ipv4(a) => {
            let (x, y, z, w) = a.address;
            SocketAddr::from((Ipv4Addr::new(x, y, z, w), a.port))
        }
        IpSocketAddress::Ipv6(a) => {
            let (x0, x1, x2, x3, x4, x5, x6, x7) = a.address;
            SocketAddr::from((Ipv6Addr::new(x0, x1, x2, x3, x4, x5, x6, x7), a.port))
        }
    }
}

async fn send(socket: &UdpSocket, message: &Message, to: SocketAddr) {
    // A send that fails is a datagram lost on the LAN; mDNS asks again.
    let _ = socket.send(message.encode(), Some(to_wit(to))).await;
}

async fn send_all(socket: &UdpSocket, packets: Vec<Packet>) {
    for p in packets {
        let to = match p.to {
            Dest::Group => group(),
            Dest::Unicast(a) => a,
        };
        send(socket, &p.message, to).await;
    }
}

fn to_advert(a: discovery::Advert) -> Result<Advert, String> {
    let node: [u8; 32] = a
        .node
        .try_into()
        .map_err(|_| "advert: a node id is 32 bytes".to_owned())?;
    let mesh = match a.mesh {
        Some(m) => {
            Some(<[u8; 32]>::try_from(m).map_err(|_| "advert: a mesh id is 32 bytes".to_owned())?)
        }
        None => None,
    };
    Ok(Advert {
        node,
        port: a.port,
        mesh,
    })
}

#[allow(unreachable_patterns)] // `Change` may grow.
fn to_change(c: Change) -> Option<discovery::Change> {
    Some(match c {
        Change::Found(f) => discovery::Change::Found(discovery::Found {
            node: f.node.to_vec(),
            mesh: f.mesh.map(|m| m.to_vec()),
            address: match f.address {
                SocketAddr::V4(a) => {
                    let [x, y, z, w] = a.ip().octets();
                    discovery::Address::Ipv4((x, y, z, w))
                }
                SocketAddr::V6(a) => {
                    let [x0, x1, x2, x3, x4, x5, x6, x7] = a.ip().segments();
                    discovery::Address::Ipv6((x0, x1, x2, x3, x4, x5, x6, x7))
                }
            },
            port: f.address.port(),
        }),
        Change::Gone(node) => discovery::Change::Gone(node.to_vec()),
        _ => return None,
    })
}

struct Discovery;

impl discovery::Guest for Discovery {
    async fn advertise(advert: Option<discovery::Advert>) -> Result<(), String> {
        let advert = advert.map(to_advert).transpose()?;
        let socket = socket()?;
        let messages = with_lan(|lan| lan.advertise(advert.clone())).unwrap_or_default();
        if messages.is_empty() {
            return Ok(());
        }
        for m in &messages {
            send(&socket, m, group()).await;
        }
        // §8.3: the second announcement a second later, if the advert is still this one.
        monotonic_clock::wait_for(ANNOUNCE_INTERVAL_NS).await;
        let again = with_lan(|lan| {
            if lan.advert() == advert.as_ref() {
                lan.announcement()
            } else {
                None
            }
        })
        .flatten();
        if let Some(m) = again {
            send(&socket, &m, group()).await;
        }
        Ok(())
    }

    async fn changes() -> Result<Vec<discovery::Change>, String> {
        let socket = socket()?;
        with_lan(|lan| lan.browse(monotonic_clock::now()));
        loop {
            let ready = with_lan(Lan::take_changes).unwrap_or_default();
            if !ready.is_empty() {
                return Ok(ready.into_iter().filter_map(to_change).collect());
            }
            let deadline = with_lan(|lan| lan.next_deadline()).flatten();
            let woke = {
                let mut receiving = pin!(socket.receive());
                let mut timer = deadline.map(|t| Box::pin(monotonic_clock::wait_until(t)));
                poll_fn(|cx| {
                    if let Poll::Ready(got) = receiving.as_mut().poll(cx) {
                        return Poll::Ready(Some(got));
                    }
                    if let Some(t) = timer.as_mut()
                        && t.as_mut().poll(cx).is_ready()
                    {
                        return Poll::Ready(None);
                    }
                    Poll::Pending
                })
                .await
            };
            let now = monotonic_clock::now();
            let packets = match woke {
                Some(Ok((data, from))) => {
                    with_lan(|lan| lan.on_packet(now, to_std(from), &data)).unwrap_or_default()
                }
                Some(Err(e)) => return Err(format!("mdns receive: {e:?}")),
                None => with_lan(|lan| lan.tick(now)).unwrap_or_default(),
            };
            send_all(&socket, packets).await;
        }
    }
}

bindings::export!(Discovery with_types_in bindings);
