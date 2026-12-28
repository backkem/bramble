//! The glue: exports `wasi:cli/run@0.3.0` and runs wasmshim's node with the netstack's socket
//! extensions, its interfaces and the terminal's CPU. Compiled for wasm only.

// The bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::pin::Pin;
use std::rc::Rc;

use wasip3::sockets::ip_name_lookup;
use wasip3::sockets::types::{ErrorCode, IpAddress, IpAddressFamily, TcpSocket};
use wasmshim_linux::{Config, NetInterface};
use wasmshim_linux_node::NodeExt;
use wasmshim_linux_node::dns::Lookup;
use wasmshim_linux_node::net::{IcmpDatagram, IcmpSocket, SocketExt};

wasmnet_app_kit::app_bindings!();

use wasmnet::sockets_ext::{icmp, interfaces, tcp};

/// The node's extension points.
struct Terminal {
    /// The node's arguments, without `argv[0]`.
    args: Vec<String>,
}

impl NodeExt for Terminal {
    fn config(&self, cfg: &mut Config) {
        let cpu = crate::cpu(&self.args);
        if let Some(ns) = cpu.ns_per_insn {
            cfg.ps_per_insn = ns.saturating_mul(1000);
        }
        if let Some(q) = cpu.quantum {
            cfg.quantum = q;
        }
    }

    fn socket_ext(&self) -> Option<Rc<dyn SocketExt>> {
        Some(Rc::new(Netstack))
    }

    fn composed(&self) -> bool {
        true
    }
}

fn ip(a: IpAddress) -> IpAddr {
    match a {
        IpAddress::Ipv4((a, b, c, d)) => IpAddr::V4(Ipv4Addr::new(a, b, c, d)),
        IpAddress::Ipv6((a, b, c, d, e, f, g, h)) => {
            IpAddr::V6(Ipv6Addr::new(a, b, c, d, e, f, g, h))
        }
    }
}

/// What wasmnet's netstack adds to `wasi:sockets`, as wasmshim's node asks for it.
struct Netstack;

impl SocketExt for Netstack {
    fn abort(&self, socket: &TcpSocket) {
        tcp::abort(socket);
    }

    fn set_no_delay(&self, socket: &TcpSocket, on: bool) {
        // The node accepts the option whatever the provider says, as Linux does.
        let _ = tcp::set_no_delay(socket, on);
    }

    fn icmp_create(
        &self,
        family: IpAddressFamily,
    ) -> Option<Result<Rc<dyn IcmpSocket>, ErrorCode>> {
        Some(icmp::IcmpSocket::create(family).map(|s| Rc::new(Icmp(s)) as Rc<dyn IcmpSocket>))
    }

    /// What netlink, `/proc/net` and the interface ioctls report (`ifconfig`, `route`): the
    /// netstack's ports, as `wasmnet:sockets-ext/interfaces` lists them.
    fn interfaces(&self) -> Option<Vec<NetInterface>> {
        Some(
            interfaces::list_interfaces()
                .into_iter()
                .filter(|i| !i.name.is_empty() && i.name.len() <= 15 && i.name != "lo")
                .map(|i| NetInterface {
                    mac: crate::mac(i.hardware_address.as_deref()),
                    mtu: i.mtu,
                    addrs: i
                        .addresses
                        .iter()
                        .map(|a| (ip(a.address), a.prefix_length))
                        .collect(),
                    name: i.name,
                })
                .collect(),
        )
    }

    /// The node's DNS stub asks the netstack's resolver: its hosts table, its DNS servers, and
    /// one-shot multicast DNS for a `.local` name.
    fn resolve(&self, name: &str) -> Option<Pin<Box<dyn Future<Output = Lookup>>>> {
        let name = name.to_owned();
        Some(Box::pin(async move {
            match ip_name_lookup::resolve_addresses(name).await {
                Ok(addrs) => Lookup::Addresses(addrs.into_iter().map(ip).collect()),
                Err(ip_name_lookup::ErrorCode::NameUnresolvable) => Lookup::NoSuchName,
                Err(_) => Lookup::Failed,
            }
        }))
    }
}

/// One of the netstack's ICMP echo sockets: a guest's unprivileged ping socket.
struct Icmp(icmp::IcmpSocket);

impl IcmpSocket for Icmp {
    fn bind(&self, local: IpAddress, identifier: u16) -> Result<(), ErrorCode> {
        self.0.bind(local, identifier)
    }

    fn identifier(&self) -> Result<u16, ErrorCode> {
        self.0.get_identifier()
    }

    fn set_unicast_hop_limit(&self, value: u8) -> Result<(), ErrorCode> {
        self.0.set_unicast_hop_limit(value)
    }

    fn receive_datagram(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<IcmpDatagram, ErrorCode>> + '_>> {
        Box::pin(async move {
            let d = self.0.receive_datagram().await?;
            Ok(IcmpDatagram {
                data: d.data,
                remote_address: d.remote_address,
                hop_limit: d.hop_limit,
            })
        })
    }

    fn send(
        &self,
        data: Vec<u8>,
        remote: Option<IpAddress>,
    ) -> Pin<Box<dyn Future<Output = Result<(), ErrorCode>> + '_>> {
        Box::pin(self.0.send(data, remote))
    }
}

struct App;

impl exports::wasi::cli::run::Guest for App {
    async fn run() -> Result<(), ()> {
        let args = wasip3::cli::environment::get_arguments()
            .into_iter()
            .skip(1)
            .collect();
        wasmshim_linux_node::run(Rc::new(Terminal { args })).await
    }
}

export!(App);
