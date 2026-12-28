//! The glue: the exported sockets over the netstack's. Compiled for wasm only.

// The bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::future::{Future, poll_fn};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::task::{Poll, Waker};

use wasip3::clocks::monotonic_clock;
use wasip3::sockets::types as net;
use wit_bindgen::{FutureReader, StreamReader, StreamResult, StreamWriter};

use crate::ask::{self, Failed};

mod bindings {
    wit_bindgen::generate!({
        inline: "package bramble:tcp-out-world;
            world tcp-out {
                import wasi:sockets/types@0.3.0;
                import wasi:config/store@0.2.0-rc.1;
                import wasmnet:sockets-ext/tcp@0.1.0;
                export wasi:sockets/types@0.3.0;
                export bramble:tcp-out/tasks@0.1.0;
            }",
        path: ["../../wit/deps/clocks", "../../wit/deps/sockets", "../../wit/deps/sockets-ext", "../../wit/deps/config", "wit"],
        with: {
            "wasi:sockets/types@0.3.0": wasip3::sockets::types,
            "wasi:clocks/types@0.3.0": wasip3::clocks::types,
        },
        generate_all,
    });
}

use bindings::exports::bramble::tcp_out::tasks;
use bindings::exports::wasi::sockets::types::{
    self, Duration, ErrorCode, IpAddressFamily, IpSocketAddress, Ipv4SocketAddress,
    Ipv6SocketAddress, TcpSocket,
};
use bindings::wasi::config::store;
use bindings::wasmnet::sockets_ext::tcp;
use bindings::{wit_future, wit_stream};

/// Where the node takes a device's requests out.
const OUT: &str = "app.bramble.out";
/// How long the node may take to answer, in nanoseconds: longer than it waits for the way out.
const ANSWER: u64 = 60_000_000_000;
/// The most bytes copied at once.
const CHUNK: usize = 64 * 1024;

type Job = Pin<Box<dyn Future<Output = ()>>>;
type Done = Result<(), ErrorCode>;

thread_local! {
    /// Work handed over by the sockets' plain calls, and what wakes the task that does it.
    static JOBS: RefCell<Vec<Job>> = const { RefCell::new(Vec::new()) };
    static WAKER: RefCell<Option<Waker>> = const { RefCell::new(None) };
    /// The next port of a UDP socket nobody hears.
    static PORT: Cell<u16> = const { Cell::new(49_152) };
}

/// Hands `job` to `tasks.run`.
fn later(job: impl Future<Output = ()> + 'static) {
    JOBS.with(|j| j.borrow_mut().push(Box::pin(job)));
    if let Some(w) = WAKER.with(|w| w.borrow_mut().take()) {
        w.wake();
    }
}

struct Out;

impl tasks::Guest for Out {
    async fn run() {
        poll_fn(|cx| {
            WAKER.with(|w| *w.borrow_mut() = Some(cx.waker().clone()));
            for job in JOBS.with(|j| std::mem::take(&mut *j.borrow_mut())) {
                wit_bindgen::spawn_local(job);
            }
            Poll::<()>::Pending
        })
        .await;
    }
}

// ---- the two sides' types ----

fn error(e: net::ErrorCode) -> ErrorCode {
    use net::ErrorCode as N;
    match e {
        N::AccessDenied => ErrorCode::AccessDenied,
        N::NotSupported => ErrorCode::NotSupported,
        N::InvalidArgument => ErrorCode::InvalidArgument,
        N::OutOfMemory => ErrorCode::OutOfMemory,
        N::Timeout => ErrorCode::Timeout,
        N::InvalidState => ErrorCode::InvalidState,
        N::AddressNotBindable => ErrorCode::AddressNotBindable,
        N::AddressInUse => ErrorCode::AddressInUse,
        N::RemoteUnreachable => ErrorCode::RemoteUnreachable,
        N::ConnectionRefused => ErrorCode::ConnectionRefused,
        N::ConnectionBroken => ErrorCode::ConnectionBroken,
        N::ConnectionReset => ErrorCode::ConnectionReset,
        N::ConnectionAborted => ErrorCode::ConnectionAborted,
        N::DatagramTooLarge => ErrorCode::DatagramTooLarge,
        N::Other(why) => ErrorCode::Other(why),
    }
}

fn failed(f: Failed) -> ErrorCode {
    match f {
        Failed::Refused => ErrorCode::AccessDenied,
        Failed::Unreachable => ErrorCode::RemoteUnreachable,
        Failed::Late => ErrorCode::Timeout,
        Failed::NoNode => ErrorCode::ConnectionRefused,
    }
}

fn family_in(f: IpAddressFamily) -> net::IpAddressFamily {
    match f {
        IpAddressFamily::Ipv4 => net::IpAddressFamily::Ipv4,
        IpAddressFamily::Ipv6 => net::IpAddressFamily::Ipv6,
    }
}

fn address_in(a: IpSocketAddress) -> net::IpSocketAddress {
    match a {
        IpSocketAddress::Ipv4(a) => net::IpSocketAddress::Ipv4(net::Ipv4SocketAddress {
            port: a.port,
            address: a.address,
        }),
        IpSocketAddress::Ipv6(a) => net::IpSocketAddress::Ipv6(net::Ipv6SocketAddress {
            port: a.port,
            flow_info: a.flow_info,
            address: a.address,
            scope_id: a.scope_id,
        }),
    }
}

fn address_out(a: net::IpSocketAddress) -> IpSocketAddress {
    match a {
        net::IpSocketAddress::Ipv4(a) => IpSocketAddress::Ipv4(Ipv4SocketAddress {
            port: a.port,
            address: a.address,
        }),
        net::IpSocketAddress::Ipv6(a) => IpSocketAddress::Ipv6(Ipv6SocketAddress {
            port: a.port,
            flow_info: a.flow_info,
            address: a.address,
            scope_id: a.scope_id,
        }),
    }
}

fn std_address(a: IpSocketAddress) -> SocketAddr {
    match a {
        IpSocketAddress::Ipv4(v4) => {
            let (a, b, c, d) = v4.address;
            SocketAddr::new(Ipv4Addr::new(a, b, c, d).into(), v4.port)
        }
        IpSocketAddress::Ipv6(v6) => {
            let (a, b, c, d, e, f, g, h) = v6.address;
            SocketAddr::new(Ipv6Addr::new(a, b, c, d, e, f, g, h).into(), v6.port)
        }
    }
}

/// `f`, or none once `ANSWER` has passed.
async fn in_time<T>(f: impl Future<Output = T>) -> Option<T> {
    let late = monotonic_clock::wait_until(monotonic_clock::now().saturating_add(ANSWER));
    let (mut f, mut late) = (pin!(f), pin!(late));
    poll_fn(|cx| match f.as_mut().poll(cx) {
        Poll::Ready(v) => Poll::Ready(Some(v)),
        Poll::Pending => late.as_mut().poll(cx).map(|()| None),
    })
    .await
}

// ---- TCP ----

type NetDone = FutureReader<Result<(), net::ErrorCode>>;

/// A tunnel the node opened: the connection to it, past the `CONNECT`'s answer. Each direction is
/// taken once, by the program's `send` and `receive`.
struct Tunnel {
    to: IpSocketAddress,
    sending: Option<(StreamWriter<u8>, NetDone)>,
    receiving: Option<(Vec<u8>, StreamReader<u8>, NetDone)>,
}

/// A TCP socket of the program's: the netstack's own, until it connects.
pub(crate) struct Tcp {
    family: IpAddressFamily,
    socket: RefCell<Rc<net::TcpSocket>>,
    tunnel: RefCell<Option<Tunnel>>,
}

impl Tcp {
    fn of(family: IpAddressFamily, socket: net::TcpSocket) -> Tcp {
        Tcp {
            family,
            socket: RefCell::new(Rc::new(socket)),
            tunnel: RefCell::new(None),
        }
    }

    fn socket(&self) -> Rc<net::TcpSocket> {
        self.socket.borrow().clone()
    }
}

/// A connection to the node, and the tunnel for `to` on it; the connection alone if `to` is the node.
async fn tunnel(to: IpSocketAddress) -> Result<(net::TcpSocket, Tunnel), ErrorCode> {
    let at = std_address(to);
    if !ask::named(at.ip()) || at.port() == 0 {
        return Err(ErrorCode::InvalidArgument);
    }
    let node = store::get(OUT)
        .ok()
        .flatten()
        .and_then(|v| bramble_http_wire::proxy_address(&v).ok())
        .ok_or(ErrorCode::RemoteUnreachable)?;
    let itself = ask::is_node(at, node);
    let node = if itself {
        SocketAddr::new(node.ip(), at.port())
    } else {
        node
    };
    let (family, node) = match node.ip() {
        IpAddr::V4(a) => {
            let [a, b, c, d] = a.octets();
            let address = net::Ipv4SocketAddress {
                port: node.port(),
                address: (a, b, c, d),
            };
            (
                net::IpAddressFamily::Ipv4,
                net::IpSocketAddress::Ipv4(address),
            )
        }
        IpAddr::V6(a) => {
            let [a, b, c, d, e, f, g, h] = a.segments();
            let address = net::Ipv6SocketAddress {
                port: node.port(),
                flow_info: 0,
                address: (a, b, c, d, e, f, g, h),
                scope_id: 0,
            };
            (
                net::IpAddressFamily::Ipv6,
                net::IpSocketAddress::Ipv6(address),
            )
        }
    };
    let socket = net::TcpSocket::create(family).map_err(error)?;
    socket.connect(node).await.map_err(error)?;
    // A key typed goes out as it is typed.
    let _ = tcp::set_no_delay(&socket, true);
    let (mut tx, reader) = wasip3::wit_stream::new::<u8>();
    let sent = socket.send(reader);
    let (mut rx, received) = socket.receive();
    if !itself && !tx.write_all(ask::head(at)).await.is_empty() {
        return Err(failed(Failed::NoNode));
    }
    let (mut buf, mut ended) = (Vec::new(), false);
    let used = loop {
        if itself {
            break 0;
        }
        if let Some(answer) = ask::opened(&buf, ended) {
            break answer.map_err(failed)?;
        }
        let (result, data) = rx.read(Vec::with_capacity(4096)).await;
        buf.extend(data);
        ended = !matches!(result, StreamResult::Complete(_));
    };
    let first = buf.split_off(used);
    Ok((
        socket,
        Tunnel {
            to,
            sending: Some((tx, sent)),
            receiving: Some((first, rx, received)),
        },
    ))
}

/// Copies until either side ends.
async fn copy(from: &mut StreamReader<u8>, to: &mut StreamWriter<u8>) {
    loop {
        let (result, data) = from.read(Vec::with_capacity(CHUNK)).await;
        if !data.is_empty() && !to.write_all(data).await.is_empty() {
            return;
        }
        if !matches!(result, StreamResult::Complete(_)) {
            return;
        }
    }
}

/// A future of the exported type that `job` completes.
fn done(job: impl Future<Output = Done> + 'static) -> FutureReader<Done> {
    let (writer, reader) = wit_future::new::<Done>(|| Err(ErrorCode::ConnectionAborted));
    later(async move {
        let _ = writer.write(job.await).await;
    });
    reader
}

fn at_once(result: Done) -> FutureReader<Done> {
    done(std::future::ready(result))
}

impl types::GuestTcpSocket for Tcp {
    fn create(family: IpAddressFamily) -> Result<TcpSocket, ErrorCode> {
        let socket = net::TcpSocket::create(family_in(family)).map_err(error)?;
        Ok(TcpSocket::new(Tcp::of(family, socket)))
    }

    fn bind(&self, local: IpSocketAddress) -> Result<(), ErrorCode> {
        self.socket().bind(address_in(local)).map_err(error)
    }

    async fn connect(&self, remote: IpSocketAddress) -> Result<(), ErrorCode> {
        if self.tunnel.borrow().is_some() || self.socket().get_is_listening() {
            return Err(ErrorCode::InvalidState);
        }
        let (socket, opened) = in_time(tunnel(remote))
            .await
            .unwrap_or(Err(ErrorCode::Timeout))?;
        // The netstack's own socket goes, with whatever it was bound to.
        *self.socket.borrow_mut() = Rc::new(socket);
        *self.tunnel.borrow_mut() = Some(opened);
        Ok(())
    }

    fn listen(&self) -> Result<StreamReader<TcpSocket>, ErrorCode> {
        let mut incoming = self.socket().listen().map_err(error)?;
        let (mut writer, reader) = wit_stream::new::<TcpSocket>();
        let family = self.family;
        // The listener lasts as long as the program reads what it accepts.
        let listener = self.socket();
        later(async move {
            while let Some(socket) = incoming.next().await {
                let its = TcpSocket::new(Tcp::of(family, socket));
                if writer.write_one(its).await.is_some() {
                    break;
                }
            }
            drop(listener);
        });
        Ok(reader)
    }

    fn send(&self, mut data: StreamReader<u8>) -> FutureReader<Done> {
        let socket = self.socket();
        let mut tunnel = self.tunnel.borrow_mut();
        let Some(tunnel) = tunnel.as_mut() else {
            let sent = socket.send(data);
            return done(async move {
                let _open = socket;
                sent.await.map_err(error)
            });
        };
        let Some((mut tx, sent)) = tunnel.sending.take() else {
            return at_once(Err(ErrorCode::InvalidState));
        };
        done(async move {
            let _open = socket;
            copy(&mut data, &mut tx).await;
            drop(tx);
            sent.await.map_err(error)
        })
    }

    fn receive(&self) -> (StreamReader<u8>, FutureReader<Done>) {
        let socket = self.socket();
        let mut tunnel = self.tunnel.borrow_mut();
        let Some(tunnel) = tunnel.as_mut() else {
            let (data, received) = socket.receive();
            let end = done(async move {
                let _open = socket;
                received.await.map_err(error)
            });
            return (data, end);
        };
        let (mut writer, reader) = wit_stream::new::<u8>();
        let Some((first, mut rx, received)) = tunnel.receiving.take() else {
            return (reader, at_once(Err(ErrorCode::InvalidState)));
        };
        let end = done(async move {
            let _open = socket;
            if !first.is_empty() && !writer.write_all(first).await.is_empty() {
                return Ok(());
            }
            copy(&mut rx, &mut writer).await;
            drop((writer, rx));
            received.await.map_err(error)
        });
        (reader, end)
    }

    fn get_local_address(&self) -> Result<IpSocketAddress, ErrorCode> {
        self.socket()
            .get_local_address()
            .map(address_out)
            .map_err(error)
    }

    fn get_remote_address(&self) -> Result<IpSocketAddress, ErrorCode> {
        if let Some(tunnel) = self.tunnel.borrow().as_ref() {
            return Ok(tunnel.to);
        }
        self.socket()
            .get_remote_address()
            .map(address_out)
            .map_err(error)
    }

    fn get_is_listening(&self) -> bool {
        self.socket().get_is_listening()
    }

    fn get_address_family(&self) -> IpAddressFamily {
        self.family
    }

    fn set_listen_backlog_size(&self, value: u64) -> Result<(), ErrorCode> {
        self.socket().set_listen_backlog_size(value).map_err(error)
    }

    fn get_keep_alive_enabled(&self) -> Result<bool, ErrorCode> {
        self.socket().get_keep_alive_enabled().map_err(error)
    }

    fn set_keep_alive_enabled(&self, value: bool) -> Result<(), ErrorCode> {
        self.socket().set_keep_alive_enabled(value).map_err(error)
    }

    fn get_keep_alive_idle_time(&self) -> Result<Duration, ErrorCode> {
        self.socket().get_keep_alive_idle_time().map_err(error)
    }

    fn set_keep_alive_idle_time(&self, value: Duration) -> Result<(), ErrorCode> {
        self.socket().set_keep_alive_idle_time(value).map_err(error)
    }

    fn get_keep_alive_interval(&self) -> Result<Duration, ErrorCode> {
        self.socket().get_keep_alive_interval().map_err(error)
    }

    fn set_keep_alive_interval(&self, value: Duration) -> Result<(), ErrorCode> {
        self.socket().set_keep_alive_interval(value).map_err(error)
    }

    fn get_keep_alive_count(&self) -> Result<u32, ErrorCode> {
        self.socket().get_keep_alive_count().map_err(error)
    }

    fn set_keep_alive_count(&self, value: u32) -> Result<(), ErrorCode> {
        self.socket().set_keep_alive_count(value).map_err(error)
    }

    fn get_hop_limit(&self) -> Result<u8, ErrorCode> {
        self.socket().get_hop_limit().map_err(error)
    }

    fn set_hop_limit(&self, value: u8) -> Result<(), ErrorCode> {
        self.socket().set_hop_limit(value).map_err(error)
    }

    fn get_receive_buffer_size(&self) -> Result<u64, ErrorCode> {
        self.socket().get_receive_buffer_size().map_err(error)
    }

    fn set_receive_buffer_size(&self, value: u64) -> Result<(), ErrorCode> {
        self.socket().set_receive_buffer_size(value).map_err(error)
    }

    fn get_send_buffer_size(&self) -> Result<u64, ErrorCode> {
        self.socket().get_send_buffer_size().map_err(error)
    }

    fn set_send_buffer_size(&self, value: u64) -> Result<(), ErrorCode> {
        self.socket().set_send_buffer_size(value).map_err(error)
    }
}

// ---- UDP, which goes nowhere ----

/// A UDP socket nobody hears and that hears nobody.
pub(crate) struct Udp {
    family: IpAddressFamily,
    local: Cell<Option<IpSocketAddress>>,
    remote: Cell<Option<IpSocketAddress>>,
    hops: Cell<u8>,
    /// The sizes of its two buffers, as asked for.
    buffers: Cell<(u64, u64)>,
}

impl types::GuestUdpSocket for Udp {
    fn create(family: IpAddressFamily) -> Result<types::UdpSocket, ErrorCode> {
        Ok(types::UdpSocket::new(Udp {
            family,
            local: Cell::new(None),
            remote: Cell::new(None),
            hops: Cell::new(64),
            buffers: Cell::new((65_536, 65_536)),
        }))
    }

    fn bind(&self, local: IpSocketAddress) -> Result<(), ErrorCode> {
        if self.local.get().is_some() {
            return Err(ErrorCode::InvalidState);
        }
        let port = |asked: u16| match asked {
            0 => PORT.with(|p| p.replace(p.get().checked_add(1).unwrap_or(49_152))),
            n => n,
        };
        self.local.set(Some(match local {
            IpSocketAddress::Ipv4(a) => IpSocketAddress::Ipv4(Ipv4SocketAddress {
                port: port(a.port),
                ..a
            }),
            IpSocketAddress::Ipv6(a) => IpSocketAddress::Ipv6(Ipv6SocketAddress {
                port: port(a.port),
                ..a
            }),
        }));
        Ok(())
    }

    fn connect(&self, remote: IpSocketAddress) -> Result<(), ErrorCode> {
        self.remote.set(Some(remote));
        Ok(())
    }

    fn disconnect(&self) -> Result<(), ErrorCode> {
        self.remote.set(None);
        Ok(())
    }

    async fn send(&self, _data: Vec<u8>, _to: Option<IpSocketAddress>) -> Result<(), ErrorCode> {
        Err(ErrorCode::AccessDenied)
    }

    async fn receive(&self) -> Result<(Vec<u8>, IpSocketAddress), ErrorCode> {
        std::future::pending().await
    }

    fn get_local_address(&self) -> Result<IpSocketAddress, ErrorCode> {
        self.local.get().ok_or(ErrorCode::InvalidState)
    }

    fn get_remote_address(&self) -> Result<IpSocketAddress, ErrorCode> {
        self.remote.get().ok_or(ErrorCode::InvalidState)
    }

    fn get_address_family(&self) -> IpAddressFamily {
        self.family
    }

    fn get_unicast_hop_limit(&self) -> Result<u8, ErrorCode> {
        Ok(self.hops.get())
    }

    fn set_unicast_hop_limit(&self, value: u8) -> Result<(), ErrorCode> {
        self.hops.set(value);
        Ok(())
    }

    fn get_receive_buffer_size(&self) -> Result<u64, ErrorCode> {
        Ok(self.buffers.get().0)
    }

    fn set_receive_buffer_size(&self, value: u64) -> Result<(), ErrorCode> {
        self.buffers.set((value, self.buffers.get().1));
        Ok(())
    }

    fn get_send_buffer_size(&self) -> Result<u64, ErrorCode> {
        Ok(self.buffers.get().1)
    }

    fn set_send_buffer_size(&self, value: u64) -> Result<(), ErrorCode> {
        self.buffers.set((self.buffers.get().0, value));
        Ok(())
    }
}

impl types::Guest for Out {
    type TcpSocket = Tcp;
    type UdpSocket = Udp;
}

bindings::export!(Out with_types_in bindings);
