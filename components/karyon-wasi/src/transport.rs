//! karyon's [`Transport`] over `wasi:sockets` TCP, for a WASI 0.3 component.
//!
//! # What it adapts
//!
//! karyon dials and listens through [`Transport`] and reads and writes through
//! [`ByteStream`]: `AsyncRead + AsyncWrite + Send + Sync + Unpin`, in tokio's flavour of the I/O
//! traits (karyon's `tokio` feature). `wasi:sockets` gives a `tcp-socket` resource whose bytes
//! flow through two component-model streams, read and written with futures that take the
//! stream by `&mut` and a buffer by value. Those types are `Send + Sync`, so `dial`, `listen`
//! and `accept` call the bindings directly. For the bytes, this adapter keeps the poll-based
//! I/O traits away from the component-model streams:
//!
//! * each connection is an in-memory pipe ([`tokio::io::duplex`]); karyon gets one end as its
//!   [`ByteStream`];
//! * a **pump**, a task of the component's own (`wit_bindgen::spawn_local`), owns the socket
//!   and the other end of the pipe and copies bytes both ways with plain `async` code.
//!
//! The price is one copy per byte and a buffer of [`PIPE_BYTES`] each way. A `ByteStream` that
//! drives the stream futures itself, from `poll_read` and `poll_write`, would save both; it is
//! more code and was not needed to answer the spike's questions.
//!
//! Closing follows TCP. When karyon drops its stream, the pump reads the end of the pipe,
//! closes the socket's send stream (a FIN once everything written is out) and stops reading.
//! When the peer's FIN arrives, the pump shuts the pipe and karyon reads the end of stream.
//!
//! # What it assumes
//!
//! * **One thread, and the component's task context.** `dial` and `accept` start the pump with
//!   `spawn_local`, so they must be polled inside the component-model task that runs the
//!   component (for example in a karyon task on
//!   [`LocalRuntime`](crate::runtime::LocalRuntime), driven from the `run` export). Every pump
//!   ends with its connection.
//! * **No OS poller.** Every wait is a component-model wait; the host wakes the task.
//! * **Endpoints are `tcp://<ip>:<port>`.** No name resolution.
//! * **No TLS or peer authentication.** `peer_certificates` stays karyon's default (`None`).
//!   Wrap the transport in [`crate::auth::Authenticated`] for the proof of node ids.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};
use std::pin::{Pin, pin};
use std::task::{Context, Poll};

use async_trait::async_trait;
use karyon_net::transport::{Transport, TransportListener};
use karyon_net::{Addr, ByteStream, Endpoint, Error, Result};
use tokio::io::{
    AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, DuplexStream, ReadBuf, duplex,
};
use tokio::sync::Mutex;
use wasip3::sockets::types::{
    ErrorCode, IpAddressFamily, IpSocketAddress, Ipv4SocketAddress, Ipv6SocketAddress, TcpSocket,
};
use wit_bindgen::{StreamReader, StreamResult};

/// Bytes the in-memory pipe of each connection holds in each direction.
pub const PIPE_BYTES: usize = 64 * 1024;

/// Bytes a pump moves in one read.
const CHUNK: usize = 16 * 1024;

/// TCP over `wasi:sockets`, for `tcp://<ip>:<port>` endpoints. See the module docs.
#[derive(Clone, Copy, Debug, Default)]
pub struct WasiTcp;

#[async_trait]
impl Transport for WasiTcp {
    fn supports(&self, endpoint: &Endpoint) -> bool {
        socket_addr(endpoint).is_some()
    }

    async fn dial(&self, endpoint: &Endpoint) -> Result<Box<dyn ByteStream>> {
        let to = socket_addr(endpoint).ok_or_else(|| unsupported(endpoint))?;
        let socket = TcpSocket::create(family(to)).map_err(|e| wasi_error("create", e))?;
        no_delay(&socket);
        socket
            .connect(to_wit(to))
            .await
            .map_err(|e| wasi_error("connect", e))?;
        let local = socket
            .get_local_address()
            .map_err(|e| wasi_error("local address", e))?;
        Ok(Box::new(start_pump(socket, to, to_std(local))))
    }

    async fn listen(&self, endpoint: &Endpoint) -> Result<Box<dyn TransportListener>> {
        let at = socket_addr(endpoint).ok_or_else(|| unsupported(endpoint))?;
        let socket = TcpSocket::create(family(at)).map_err(|e| wasi_error("create", e))?;
        socket.bind(to_wit(at)).map_err(|e| wasi_error("bind", e))?;
        // Inherited by every socket it accepts.
        no_delay(&socket);
        let incoming = socket.listen().map_err(|e| wasi_error("listen", e))?;
        let local = socket
            .get_local_address()
            .map_err(|e| wasi_error("local address", e))?;
        Ok(Box::new(WasiTcpListener {
            _socket: socket,
            incoming: Mutex::new(incoming),
            local: to_std(local),
        }))
    }
}

/// A listening socket. Dropping it closes the socket.
struct WasiTcpListener {
    /// The listening socket; kept so that it lives as long as its stream of connections.
    _socket: TcpSocket,
    incoming: Mutex<StreamReader<TcpSocket>>,
    local: SocketAddr,
}

#[async_trait]
impl TransportListener for WasiTcpListener {
    async fn accept(&self) -> Result<Box<dyn ByteStream>> {
        let socket = self
            .incoming
            .lock()
            .await
            .next()
            .await
            .ok_or(Error::ConnectionClosed)?;
        let peer = socket
            .get_remote_address()
            .map_err(|e| wasi_error("remote address", e))?;
        Ok(Box::new(start_pump(socket, to_std(peer), self.local)))
    }

    fn local_endpoint(&self) -> Result<Endpoint> {
        Ok(Endpoint::new_tcp_addr(self.local))
    }
}

/// karyon's end of one connection's pipe.
struct PipeStream {
    pipe: DuplexStream,
    peer: SocketAddr,
    local: SocketAddr,
}

impl ByteStream for PipeStream {
    fn peer_endpoint(&self) -> Option<Endpoint> {
        Some(Endpoint::new_tcp_addr(self.peer))
    }

    fn local_endpoint(&self) -> Option<Endpoint> {
        Some(Endpoint::new_tcp_addr(self.local))
    }
}

impl AsyncRead for PipeStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.pipe).poll_read(cx, buf)
    }
}

impl AsyncWrite for PipeStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.pipe).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.pipe).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.pipe).poll_shutdown(cx)
    }
}

/// Gives a connected socket its pipe and its pump; returns karyon's end.
fn start_pump(socket: TcpSocket, peer: SocketAddr, local: SocketAddr) -> PipeStream {
    let (ours, theirs) = duplex(PIPE_BYTES);
    wit_bindgen::spawn_local(pump(socket, ours));
    PipeStream {
        pipe: theirs,
        peer,
        local,
    }
}

/// Copies bytes between `socket` and karyon's pipe, both ways, until both directions are
/// closed. See the module docs for how a close travels.
async fn pump(socket: TcpSocket, pipe: DuplexStream) {
    let (mut from_peer, _peer_done) = socket.receive();
    let (mut to_peer, to_peer_reader) = wasip3::wit_stream::new::<u8>();
    let sent = socket.send(to_peer_reader);
    let (mut from_karyon, mut to_karyon) = tokio::io::split(pipe);

    let inbound = async move {
        loop {
            let (status, chunk) = from_peer.read(Vec::with_capacity(CHUNK)).await;
            match status {
                StreamResult::Complete(_) => {
                    if !chunk.is_empty() && to_karyon.write_all(&chunk).await.is_err() {
                        // karyon dropped its stream: stop reading (SHUT_RD).
                        break;
                    }
                }
                StreamResult::Cancelled => {}
                // The peer's FIN, or the connection failed: karyon reads the end of stream.
                StreamResult::Dropped => break,
            }
        }
        let _ = to_karyon.shutdown().await;
    };
    let outbound = async move {
        let mut buf = vec![0u8; CHUNK];
        loop {
            match from_karyon.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let Some(bytes) = buf.get(..n) else { break };
                    if !to_peer.write_all(bytes.to_vec()).await.is_empty() {
                        break;
                    }
                }
            }
        }
        // Our FIN, once everything written so far is out.
        drop(to_peer);
        let _ = sent.await;
    };
    join(inbound, outbound).await;
    drop(socket);
}

/// Runs two futures to completion in one task, polling both on every wake.
async fn join<A: Future<Output = ()>, B: Future<Output = ()>>(a: A, b: B) {
    let (mut a, mut b) = (pin!(a), pin!(b));
    let (mut a_done, mut b_done) = (false, false);
    std::future::poll_fn(move |cx| {
        a_done = a_done || a.as_mut().poll(cx).is_ready();
        b_done = b_done || b.as_mut().poll(cx).is_ready();
        if a_done && b_done {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
}

/// The socket address of a `tcp://<ip>:<port>` endpoint.
fn socket_addr(endpoint: &Endpoint) -> Option<SocketAddr> {
    match endpoint {
        Endpoint::Tcp(Addr::Ip(ip), port) => Some(SocketAddr::new(*ip, *port)),
        _ => None,
    }
}

fn unsupported(endpoint: &Endpoint) -> Error {
    Error::UnsupportedEndpoint(endpoint.to_string())
}

/// A `wasi:sockets` error as karyon's, with the nearest `io::ErrorKind`.
fn wasi_error(what: &str, e: ErrorCode) -> Error {
    use io::ErrorKind as K;
    let kind = match &e {
        ErrorCode::AccessDenied => K::PermissionDenied,
        ErrorCode::NotSupported => K::Unsupported,
        ErrorCode::InvalidArgument => K::InvalidInput,
        ErrorCode::OutOfMemory => K::OutOfMemory,
        ErrorCode::Timeout => K::TimedOut,
        ErrorCode::AddressNotBindable => K::AddrNotAvailable,
        ErrorCode::AddressInUse => K::AddrInUse,
        ErrorCode::RemoteUnreachable => K::HostUnreachable,
        ErrorCode::ConnectionRefused => K::ConnectionRefused,
        ErrorCode::ConnectionBroken => K::BrokenPipe,
        ErrorCode::ConnectionReset => K::ConnectionReset,
        ErrorCode::ConnectionAborted => K::ConnectionAborted,
        _ => K::Other,
    };
    Error::IO(io::Error::new(kind, format!("wasi tcp {what}: {e:?}")))
}

/// `wasmnet:sockets-ext/tcp`: `TCP_NODELAY`, which WASI 0.3 lacks. It borrows `wasip3`'s socket
/// type, so it takes the sockets this module makes. The one wasmnet-specific import of a
/// component that uses this transport; served by the netstack that serves its sockets.
#[allow(unsafe_code, missing_docs, unreachable_pub)]
mod ext {
    wit_bindgen::generate!({
        inline: "package bramble:karyon-wasi; world no-delay { import wasmnet:sockets-ext/tcp@0.1.0; }",
        path: ["../../wit/deps/clocks", "../../wit/deps/sockets", "../../wit/deps/sockets-ext"],
        with: {
            "wasi:sockets/types@0.3.0": wasip3::sockets::types,
            "wasi:clocks/types@0.3.0": wasip3::clocks::types,
            "wasmnet:sockets-ext/tcp@0.1.0": generate,
        },
    });
}

/// Turns Nagle's algorithm off on `socket`: a link carries small frames, and with Nagle on one
/// waits behind an unacknowledged segment for the peer's delayed ACK (decision 0021). A
/// failure leaves the socket as it was, which still works: it is reported once, on stderr.
fn no_delay(socket: &TcpSocket) {
    static REPORTED: std::sync::Once = std::sync::Once::new();
    if let Err(e) = ext::wasmnet::sockets_ext::tcp::set_no_delay(socket, true) {
        REPORTED.call_once(|| eprintln!("karyon-wasi: TCP_NODELAY not set: {e:?}"));
    }
}

fn family(a: SocketAddr) -> IpAddressFamily {
    if a.is_ipv4() {
        IpAddressFamily::Ipv4
    } else {
        IpAddressFamily::Ipv6
    }
}

/// A `std::net` socket address as a `wasi:sockets` one.
fn to_wit(a: SocketAddr) -> IpSocketAddress {
    match a {
        SocketAddr::V4(v4) => {
            let [a, b, c, d] = v4.ip().octets();
            IpSocketAddress::Ipv4(Ipv4SocketAddress {
                port: v4.port(),
                address: (a, b, c, d),
            })
        }
        SocketAddr::V6(v6) => {
            let [a, b, c, d, e, f, g, h] = v6.ip().segments();
            IpSocketAddress::Ipv6(Ipv6SocketAddress {
                port: v6.port(),
                flow_info: v6.flowinfo(),
                address: (a, b, c, d, e, f, g, h),
                scope_id: v6.scope_id(),
            })
        }
    }
}

/// A `wasi:sockets` socket address as a `std::net` one.
fn to_std(a: IpSocketAddress) -> SocketAddr {
    match a {
        IpSocketAddress::Ipv4(v4) => {
            let (a, b, c, d) = v4.address;
            SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(a, b, c, d), v4.port))
        }
        IpSocketAddress::Ipv6(v6) => {
            let (a, b, c, d, e, f, g, h) = v6.address;
            let ip = Ipv6Addr::new(a, b, c, d, e, f, g, h);
            SocketAddr::V6(SocketAddrV6::new(ip, v6.port, v6.flow_info, v6.scope_id))
        }
    }
}
