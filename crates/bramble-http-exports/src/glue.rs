//! The glue: `wasi:http/types` and `wasi:http/client` 0.3.0 and `bramble:http/websocket`, over
//! the codec and one connection per request or WebSocket, which the component's [`Way`] opens.
//! Compiled for wasm only.
//!
//! What of `wasi:http/types` is here (decision 0067, section 13.2's addendum): fields, requests,
//! responses and their bodies, whole. A request's body is read to its end (at most
//! [`bounds::LARGE_BODY`]: only the node's traffic meets this crate in `bramble-http-client`, and
//! the node holds a device's to its rule's bound) before anything is sent; an answer is read
//! whole (at most [`bounds::ANSWER_BODY`]) before `send` returns, and its body is then written
//! into the response's stream by a task of `send`'s that outlives its return. Request options:
//! `first-byte-timeout` and `between-bytes-timeout` up to 600 s, which lengthen the exchange's
//! deadline (decision 0075, section 3); `connect-timeout` answers `not-supported`. Refused:
//! trailers on a request (refused as an internal error), trailers on an answer (dropped: the
//! future gives none), and anything but `http` and `https`.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::future::{Future, poll_fn};
use core::marker::PhantomData;
use core::net::SocketAddr;
use core::pin::pin;
use core::task::Poll;

use wasip3::clocks::monotonic_clock;
use wasip3::sockets::types::{
    ErrorCode as SocketError, IpAddressFamily, IpSocketAddress, Ipv4SocketAddress,
    Ipv6SocketAddress, TcpSocket,
};
use wit_bindgen::{FutureReader, FutureWriter, StreamReader, StreamResult, StreamWriter};

use bramble_http_wire::{
    Answer, Asked, Failure, Fault, Form, Message as WsMessage, Received, Receiver,
    Scheme as OurScheme, Target, bounds,
};

/// The bindings of the world the two interfaces are exported from (`bramble-http-out`'s WIT),
/// with the macro that exports them from a component: `bindings::export!(T with_types_in
/// bramble_http_exports::bindings)`, `T` an [`Exports`].
#[allow(missing_docs)]
pub mod bindings {
    wit_bindgen::generate!({
        world: "bramble:http-out/http-out@0.1.0",
        path: "../../components/bramble-http-out/wit",
        with: {
            "wasi:sockets/types@0.3.0": wasip3::sockets::types,
            "wasi:clocks/types@0.3.0": wasip3::clocks::types,
            "wasi:clocks/monotonic-clock@0.3.0": wasip3::clocks::monotonic_clock,
            "wasi:random/random@0.3.0": wasip3::random::random,
        },
        pub_export_macro: true,
        default_bindings_module: "bramble_http_exports::bindings",
        generate_all,
    });
}

use bindings::exports::bramble::http::tunnel::{
    self, Connection as TunnelConnection, OpenError as TunnelOpenError,
};
pub use bindings::exports::bramble::http::websocket::OpenError;
use bindings::exports::bramble::http::websocket::{self, Connection, Message};
use bindings::exports::wasi::http::client;
pub use bindings::exports::wasi::http::types::ErrorCode;
use bindings::exports::wasi::http::types::{
    self, Fields, HeaderError, Method, Request, RequestOptions, RequestOptionsError, Response,
    Scheme,
};
use bindings::{wit_future, wit_stream};

use crate::wait::{REQUEST_NS, exchange_ns, settable};

/// How long connecting may take, in ns.
const CONNECT_NS: u64 = 10_000_000_000;
/// What one read from the connection asks for.
const READ: usize = 16 * 1024;

type Trailers = Fields;
type TrailersFuture = FutureReader<Result<Option<Trailers>, ErrorCode>>;
type DoneFuture = FutureReader<Result<(), ErrorCode>>;

fn internal(words: &str) -> ErrorCode {
    ErrorCode::InternalError(Some(words.to_owned()))
}

/// This client's failure in `wasi:http`'s words.
pub fn error_code(f: &Failure) -> ErrorCode {
    match f {
        Failure::BadUrl => ErrorCode::HttpRequestUriInvalid,
        Failure::BadMethod => ErrorCode::HttpRequestMethodInvalid,
        Failure::BadField(_) | Failure::ForbiddenField(_) | Failure::BadProtocol => {
            ErrorCode::HttpRequestDenied
        }
        Failure::HeadTooLarge => ErrorCode::HttpRequestHeaderSectionSize(None),
        Failure::BodyTooLarge => ErrorCode::HttpRequestBodySize(None),
        Failure::BadProxy => ErrorCode::ConfigurationError,
        Failure::AnswerHeadTooLarge => ErrorCode::HttpResponseHeaderSectionSize(None),
        Failure::AnswerBodyTooLarge => ErrorCode::HttpResponseBodySize(None),
        Failure::TransferCoding => ErrorCode::HttpResponseTransferCoding(None),
        Failure::CutShort => ErrorCode::HttpResponseIncomplete,
        Failure::Refused(_) | Failure::BadUpgrade(_) => ErrorCode::HttpUpgradeFailed,
        Failure::MessageTooLarge => ErrorCode::InternalError(Some("a message too large".into())),
        Failure::Malformed(_) => ErrorCode::HttpProtocolError,
        _ => ErrorCode::InternalError(None),
    }
}

/// A socket's failure in `wasi:http`'s words.
pub fn socket_error(e: SocketError) -> ErrorCode {
    match e {
        SocketError::ConnectionRefused => ErrorCode::ConnectionRefused,
        SocketError::Timeout => ErrorCode::ConnectionTimeout,
        SocketError::ConnectionReset | SocketError::ConnectionAborted => {
            ErrorCode::ConnectionTerminated
        }
        SocketError::RemoteUnreachable => ErrorCode::DestinationUnavailable,
        other => internal(&format!("socket: {other:?}")),
    }
}

/// Runs `f` until it ends or `ns` pass; `None` at the deadline.
async fn within<T>(ns: u64, f: impl Future<Output = T>) -> Option<T> {
    let mut f = pin!(f);
    let mut timer = pin!(monotonic_clock::wait_until(
        monotonic_clock::now().saturating_add(ns)
    ));
    poll_fn(|cx| {
        if let Poll::Ready(v) = f.as_mut().poll(cx) {
            return Poll::Ready(Some(v));
        }
        if timer.as_mut().poll(cx).is_ready() {
            return Poll::Ready(None);
        }
        Poll::Pending
    })
    .await
}

fn random<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    for (o, r) in out
        .iter_mut()
        .zip(wasip3::random::random::get_random_bytes(N as u64))
    {
        *o = r;
    }
    out
}

/// An address in `wasi:sockets`' words.
pub fn to_wit(a: SocketAddr) -> IpSocketAddress {
    match a {
        SocketAddr::V4(v4) => {
            let [a, b, c, d] = v4.ip().octets();
            IpSocketAddress::Ipv4(Ipv4SocketAddress {
                port: v4.port(),
                address: (a, b, c, d),
            })
        }
        SocketAddr::V6(v6) => {
            let s = v6.ip().segments();
            IpSocketAddress::Ipv6(Ipv6SocketAddress {
                port: v6.port(),
                flow_info: 0,
                address: (s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]),
                scope_id: 0,
            })
        }
    }
}

/// How a component's requests leave it: where each connection goes, and how a request names
/// its target there. `bramble-http-out` goes to one forward proxy in absolute form;
/// `bramble-http-client` to the server itself, in origin form, with TLS for `https:`.
pub trait Way: 'static {
    /// How a request names its target on the connection [`Way::open`] gives.
    const FORM: Form;
    /// Opens the connection a request or a WebSocket to `target` is carried on.
    fn open(target: &Target) -> impl Future<Output = Result<Conn, ErrorCode>>;
    /// Carries one request, whole, and reads its answer whole. By default on a connection of its
    /// own that [`Way::open`] gives, its head in [`Way::FORM`]; a way whose host makes the
    /// request itself (`bramble-http-fetch`: the page's `fetch`) hands it over instead.
    fn exchange(request: Whole) -> impl Future<Output = Result<Answer, ErrorCode>> {
        async move {
            let Whole {
                method,
                target,
                fields,
                body,
            } = request;
            let head = bramble_http_wire::request_head_within(
                Self::FORM,
                &method,
                &target,
                &fields,
                body.len(),
                bounds::LARGE_BODY,
            )
            .map_err(|f| error_code(&f))?;
            let asked = if method == "HEAD" {
                Asked::Head
            } else {
                Asked::Request
            };
            let mut wire = Self::open(&target).await?;
            let mut out = head;
            out.extend_from_slice(&body);
            wire.write(out).await?;
            wire.answer(asked).await.map(|(a, _)| a)
        }
    }
    /// Opens a WebSocket whose messages the host carries whole (`bramble-http-fetch`: the page's
    /// `WebSocket`), in place of one framed here over a connection [`Way::open`] gives. By
    /// default `None`: the frames are this crate's.
    fn socket(
        url: String,
        protocols: Vec<String>,
    ) -> impl Future<Output = Option<Result<Rc<dyn HostSocket>, OpenError>>> {
        let _ = (url, protocols);
        async { None }
    }
    /// Opens a tunnel's connection to `host` and `port` (decision 0091), and nowhere else; `None`
    /// where this way opens none (`bramble-http-fetch`: a tab has no TCP). By default `None`.
    fn tunnel(host: String, port: u16) -> impl Future<Output = Option<Result<Conn, ErrorCode>>> {
        let _ = (host, port);
        async { None }
    }
}

/// A boxed future, as a [`HostSocket`]'s calls give them.
pub type Later<T> = core::pin::Pin<Box<dyn Future<Output = T>>>;

/// A WebSocket whose host carries its messages whole ([`Way::socket`]): the calls of
/// `bramble:http/websocket`'s `connection`, the frames and the handshake the host's own.
pub trait HostSocket {
    /// The subprotocol the server chose, if any.
    fn protocol(&self) -> Option<String>;
    /// Sends one message; fails once the connection is closed.
    fn send(&self, message: WsMessage) -> Later<Result<(), ErrorCode>>;
    /// The next message, whole; none once the connection has closed.
    fn receive(&self) -> Later<Option<WsMessage>>;
    /// The close code and reason, once either end closed it.
    fn closed(&self) -> Option<(u16, String)>;
    /// Closes it with `code` and `reason`.
    fn close(&self, code: u16, reason: String) -> Later<()>;
}

/// One request as a [`Way`] carries it: checked, its body read to its end.
pub struct Whole {
    /// Its method, as sent (`GET`).
    pub method: String,
    /// Where it goes.
    pub target: Target,
    /// Its fields, in order, names as the caller gave them.
    pub fields: Vec<(String, Vec<u8>)>,
    /// Its body, whole: at most [`bounds::LARGE_BODY`] bytes.
    pub body: Vec<u8>,
}

/// TLS as bytes in and bytes out, for a connection whose scheme asks for it ([`Conn::secure`]):
/// what a component's TLS library is behind, so that this crate does no I/O of TLS's own.
pub trait Seal {
    /// Takes `cipher` from the peer; gives the plain bytes it carried (none while handshaking).
    fn open(&mut self, cipher: &[u8]) -> Result<Vec<u8>, ErrorCode>;
    /// Seals `plain` for the peer, to be taken with [`Seal::take`].
    fn seal(&mut self, plain: &[u8]) -> Result<(), ErrorCode>;
    /// The records waiting to be sent.
    fn take(&mut self) -> Vec<u8>;
    /// Whether the handshake is still under way.
    fn handshaking(&self) -> bool;
}

type Shared = Rc<RefCell<Box<dyn Seal>>>;

/// One TCP connection, with TLS if [`Conn::secure`] made it so: its socket, the stream that sends
/// on it, the stream it receives from.
pub struct Conn {
    _socket: TcpSocket,
    tx: StreamWriter<u8>,
    _sending: FutureReader<Result<(), SocketError>>,
    /// Taken out by a WebSocket, which reads while it writes.
    rx: Option<Incoming>,
    _receiving: FutureReader<Result<(), SocketError>>,
    seal: Option<Shared>,
}

/// The receiving half of a [`Conn`].
struct Incoming {
    rx: StreamReader<u8>,
    seal: Option<Shared>,
    /// Plain bytes opened during the handshake and not read yet.
    early: Vec<u8>,
}

impl Incoming {
    /// The next plain bytes; empty once the peer closed its side or its records failed.
    async fn next(&mut self) -> Vec<u8> {
        if !self.early.is_empty() {
            return core::mem::take(&mut self.early);
        }
        loop {
            let bytes = read_some(&mut self.rx).await;
            let Some(seal) = &self.seal else {
                return bytes;
            };
            if bytes.is_empty() {
                return bytes;
            }
            match seal.borrow_mut().open(&bytes) {
                Ok(plain) if plain.is_empty() => continue,
                Ok(plain) => return plain,
                Err(_) => return Vec::new(),
            }
        }
    }
}

impl Conn {
    /// A TCP connection to `to`, made within 10 s.
    pub async fn connect(to: SocketAddr) -> Result<Conn, ErrorCode> {
        let family = if to.is_ipv4() {
            IpAddressFamily::Ipv4
        } else {
            IpAddressFamily::Ipv6
        };
        let socket = TcpSocket::create(family).map_err(socket_error)?;
        match within(CONNECT_NS, socket.connect(to_wit(to))).await {
            Some(Ok(())) => {}
            Some(Err(e)) => return Err(socket_error(e)),
            None => return Err(ErrorCode::ConnectionTimeout),
        }
        let (tx, tx_reader) = wasip3::wit_stream::new::<u8>();
        let sending = socket.send(tx_reader);
        let (rx, receiving) = socket.receive();
        Ok(Conn {
            _socket: socket,
            tx,
            _sending: sending,
            rx: Some(Incoming {
                rx,
                seal: None,
                early: Vec::new(),
            }),
            _receiving: receiving,
            seal: None,
        })
    }

    /// The same connection through `seal`, its handshake done: every byte written after is
    /// sealed, every byte read opened.
    pub async fn secure(mut self, seal: Box<dyn Seal>) -> Result<Conn, ErrorCode> {
        let seal: Shared = Rc::new(RefCell::new(seal));
        let mut incoming = self.rx.take().ok_or(ErrorCode::ConnectionTerminated)?;
        loop {
            let out = seal.borrow_mut().take();
            if !out.is_empty() {
                self.write_raw(out).await?;
            }
            if !seal.borrow().handshaking() {
                break;
            }
            let bytes = read_some(&mut incoming.rx).await;
            if bytes.is_empty() {
                return Err(ErrorCode::TlsProtocolError);
            }
            let plain = seal.borrow_mut().open(&bytes)?;
            incoming.early.extend_from_slice(&plain);
        }
        incoming.seal = Some(seal.clone());
        self.rx = Some(incoming);
        self.seal = Some(seal);
        Ok(self)
    }

    /// This connection to a forward proxy made a tunnel to `host` and `port` (decision 0091):
    /// its `CONNECT` written and a `2xx` read within [`REQUEST_NS`]; the bytes after its head are
    /// the tunnel's first. Any other answer fails, `http-request-denied`.
    pub async fn connect_through(mut self, host: &str, port: u16) -> Result<Conn, ErrorCode> {
        let head = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
        let exchange = async {
            self.write(head.into_bytes()).await?;
            self.answer(Asked::Tunnel).await
        };
        let (answer, rest) = within(REQUEST_NS, exchange)
            .await
            .unwrap_or(Err(ErrorCode::ConnectionReadTimeout))?;
        if !(200..300).contains(&answer.status) {
            return Err(ErrorCode::HttpRequestDenied);
        }
        if let Some(rx) = self.rx.as_mut() {
            let mut early = rest;
            early.extend_from_slice(&core::mem::take(&mut rx.early));
            rx.early = early;
        }
        Ok(self)
    }

    async fn write_raw(&mut self, bytes: Vec<u8>) -> Result<(), ErrorCode> {
        let rest = self.tx.write_all(bytes).await;
        if rest.is_empty() {
            Ok(())
        } else {
            Err(ErrorCode::ConnectionTerminated)
        }
    }

    async fn write(&mut self, bytes: Vec<u8>) -> Result<(), ErrorCode> {
        let bytes = match &self.seal {
            None => bytes,
            Some(seal) => {
                let mut seal = seal.borrow_mut();
                seal.seal(&bytes)?;
                seal.take()
            }
        };
        self.write_raw(bytes).await
    }

    /// The next bytes; empty once the peer closed its side.
    async fn read(&mut self) -> Vec<u8> {
        match self.rx.as_mut() {
            Some(rx) => rx.next().await,
            None => Vec::new(),
        }
    }

    /// Reads until the answer at the start is whole: the answer and the bytes after it.
    async fn answer(
        &mut self,
        asked: Asked,
    ) -> Result<(bramble_http_wire::Answer, Vec<u8>), ErrorCode> {
        let mut buf = Vec::new();
        let mut ended = false;
        loop {
            match bramble_http_wire::answer(&buf, ended, asked) {
                Ok(Some((a, used))) => {
                    let rest = buf.get(used..).unwrap_or_default().to_vec();
                    return Ok((a, rest));
                }
                Ok(None) => {}
                Err(f) => return Err(error_code(&f)),
            }
            let more = self.read().await;
            if more.is_empty() {
                ended = true;
            }
            buf.extend_from_slice(&more);
        }
    }
}

/// The next bytes of a stream; empty once it ended.
async fn read_some(rx: &mut StreamReader<u8>) -> Vec<u8> {
    let (result, data) = rx.read(Vec::with_capacity(READ)).await;
    match result {
        StreamResult::Complete(_) => data,
        _ => Vec::new(),
    }
}

// ---- fields ----

/// Fields, shared between a request or response and the handles of them it gives out.
#[derive(Default)]
struct FieldList {
    entries: Vec<(String, Vec<u8>)>,
}

/// A `fields` resource: its list and whether this handle may change it.
pub struct OurFields {
    list: Rc<RefCell<FieldList>>,
    immutable: bool,
}

impl OurFields {
    fn shared(list: Rc<RefCell<FieldList>>) -> Fields {
        Fields::new(OurFields {
            list,
            immutable: true,
        })
    }

    fn check(&self, name: &str) -> Result<(), HeaderError> {
        if self.immutable {
            return Err(HeaderError::Immutable);
        }
        if !bramble_http_wire::valid_field_name(name) {
            return Err(HeaderError::InvalidSyntax);
        }
        Ok(())
    }
}

fn check_value(v: &[u8]) -> Result<(), HeaderError> {
    if bramble_http_wire::valid_field_value(v) {
        Ok(())
    } else {
        Err(HeaderError::InvalidSyntax)
    }
}

impl types::GuestFields for OurFields {
    fn new() -> Self {
        OurFields {
            list: Rc::default(),
            immutable: false,
        }
    }

    fn from_list(entries: Vec<(String, Vec<u8>)>) -> Result<Fields, HeaderError> {
        for (n, v) in &entries {
            if !bramble_http_wire::valid_field_name(n) {
                return Err(HeaderError::InvalidSyntax);
            }
            check_value(v)?;
        }
        Ok(Fields::new(OurFields {
            list: Rc::new(RefCell::new(FieldList { entries })),
            immutable: false,
        }))
    }

    fn get(&self, name: String) -> Vec<Vec<u8>> {
        self.list
            .borrow()
            .entries
            .iter()
            .filter(|(n, _)| n.eq_ignore_ascii_case(&name))
            .map(|(_, v)| v.clone())
            .collect()
    }

    fn has(&self, name: String) -> bool {
        self.list
            .borrow()
            .entries
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case(&name))
    }

    fn set(&self, name: String, value: Vec<Vec<u8>>) -> Result<(), HeaderError> {
        self.check(&name)?;
        for v in &value {
            check_value(v)?;
        }
        let mut list = self.list.borrow_mut();
        list.entries.retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
        list.entries
            .extend(value.into_iter().map(|v| (name.clone(), v)));
        Ok(())
    }

    fn delete(&self, name: String) -> Result<(), HeaderError> {
        self.check(&name)?;
        self.list
            .borrow_mut()
            .entries
            .retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
        Ok(())
    }

    fn get_and_delete(&self, name: String) -> Result<Vec<Vec<u8>>, HeaderError> {
        self.check(&name)?;
        let values = types::GuestFields::get(self, name.clone());
        types::GuestFields::delete(self, name)?;
        Ok(values)
    }

    fn append(&self, name: String, value: Vec<u8>) -> Result<(), HeaderError> {
        self.check(&name)?;
        check_value(&value)?;
        self.list.borrow_mut().entries.push((name, value));
        Ok(())
    }

    fn copy_all(&self) -> Vec<(String, Vec<u8>)> {
        self.list.borrow().entries.clone()
    }

    fn clone(&self) -> Fields {
        Fields::new(OurFields {
            list: Rc::new(RefCell::new(FieldList {
                entries: self.list.borrow().entries.clone(),
            })),
            immutable: false,
        })
    }
}

/// Takes a `fields` handle's list for a request or response: the handle given up, its list kept.
fn take_list(fields: Fields) -> Rc<RefCell<FieldList>> {
    fields.into_inner::<OurFields>().list
}

// ---- request options: two timeouts ----

/// Request options: `first-byte-timeout` and `between-bytes-timeout`, each up to 600 s, which
/// lengthen the whole exchange's deadline ([`exchange_ns`]); `connect-timeout` is refused, and
/// connecting keeps its 10 s.
#[derive(Default)]
pub struct OurOptions {
    first_byte: Cell<Option<u64>>,
    between_bytes: Cell<Option<u64>>,
}

impl OurOptions {
    /// The deadline of an exchange made with these options, in ns.
    fn exchange_ns(&self) -> u64 {
        exchange_ns(self.first_byte.get(), self.between_bytes.get())
    }
}

fn set_timeout(cell: &Cell<Option<u64>>, ns: Option<u64>) -> Result<(), RequestOptionsError> {
    if !settable(ns) {
        return Err(RequestOptionsError::NotSupported);
    }
    cell.set(ns);
    Ok(())
}

impl types::GuestRequestOptions for OurOptions {
    fn new() -> Self {
        OurOptions::default()
    }
    fn get_connect_timeout(&self) -> Option<u64> {
        None
    }
    fn set_connect_timeout(&self, _: Option<u64>) -> Result<(), RequestOptionsError> {
        Err(RequestOptionsError::NotSupported)
    }
    fn get_first_byte_timeout(&self) -> Option<u64> {
        self.first_byte.get()
    }
    fn set_first_byte_timeout(&self, ns: Option<u64>) -> Result<(), RequestOptionsError> {
        set_timeout(&self.first_byte, ns)
    }
    fn get_between_bytes_timeout(&self) -> Option<u64> {
        self.between_bytes.get()
    }
    fn set_between_bytes_timeout(&self, ns: Option<u64>) -> Result<(), RequestOptionsError> {
        set_timeout(&self.between_bytes, ns)
    }
    fn clone(&self) -> RequestOptions {
        RequestOptions::new(OurOptions {
            first_byte: Cell::new(self.first_byte.get()),
            between_bytes: Cell::new(self.between_bytes.get()),
        })
    }
}

// ---- requests and responses ----

/// A body as it waits to be read: the caller's stream and trailers, or nothing.
struct Body {
    contents: RefCell<Option<StreamReader<u8>>>,
    trailers: RefCell<Option<TrailersFuture>>,
}

impl Body {
    fn new(contents: Option<StreamReader<u8>>, trailers: Option<TrailersFuture>) -> Body {
        Body {
            contents: RefCell::new(contents),
            trailers: RefCell::new(trailers),
        }
    }

    /// Hands the body out once: its stream (empty if it has none) and its trailers.
    fn consume(&self) -> Result<(StreamReader<u8>, TrailersFuture), ()> {
        let contents = self.contents.borrow_mut().take();
        let trailers = self.trailers.borrow_mut().take();
        let trailers = match trailers {
            Some(t) => t,
            None => return Err(()),
        };
        let contents = contents.unwrap_or_else(|| {
            let (writer, reader) = wit_stream::new::<u8>();
            drop(writer);
            reader
        });
        Ok((contents, trailers))
    }
}

/// A `request` resource.
pub struct OurRequest {
    method: RefCell<Method>,
    path: RefCell<Option<String>>,
    scheme: RefCell<Option<Scheme>>,
    authority: RefCell<Option<String>>,
    headers: Rc<RefCell<FieldList>>,
    body: Body,
    /// Its options: two timeouts, or none.
    options: OurOptions,
    /// Where the outcome of sending the body goes; dropped (`Ok`) once sent.
    done: RefCell<Option<FutureWriter<Result<(), ErrorCode>>>>,
}

impl types::GuestRequest for OurRequest {
    fn new(
        headers: Fields,
        contents: Option<StreamReader<u8>>,
        trailers: TrailersFuture,
        options: Option<RequestOptions>,
    ) -> (Request, DoneFuture) {
        let options = options
            .map(|o| o.into_inner::<OurOptions>())
            .unwrap_or_default();
        let (done, done_reader) = wit_future::new::<Result<(), ErrorCode>>(|| Ok(()));
        let request = OurRequest {
            method: RefCell::new(Method::Get),
            path: RefCell::new(None),
            scheme: RefCell::new(None),
            authority: RefCell::new(None),
            headers: take_list(headers),
            body: Body::new(contents, Some(trailers)),
            options,
            done: RefCell::new(Some(done)),
        };
        (Request::new(request), done_reader)
    }

    fn get_method(&self) -> Method {
        self.method.borrow().clone()
    }
    fn set_method(&self, method: Method) -> Result<(), ()> {
        if let Method::Other(m) = &method
            && !bramble_http_wire::valid_field_name(m)
        {
            return Err(());
        }
        *self.method.borrow_mut() = method;
        Ok(())
    }
    fn get_path_with_query(&self) -> Option<String> {
        self.path.borrow().clone()
    }
    fn set_path_with_query(&self, path: Option<String>) -> Result<(), ()> {
        if let Some(p) = &path
            && Target::new(OurScheme::Http, "x", p).is_err()
        {
            return Err(());
        }
        *self.path.borrow_mut() = path;
        Ok(())
    }
    fn get_scheme(&self) -> Option<Scheme> {
        self.scheme.borrow().clone()
    }
    fn set_scheme(&self, scheme: Option<Scheme>) -> Result<(), ()> {
        if matches!(scheme, Some(Scheme::Other(_))) {
            return Err(());
        }
        *self.scheme.borrow_mut() = scheme;
        Ok(())
    }
    fn get_authority(&self) -> Option<String> {
        self.authority.borrow().clone()
    }
    fn set_authority(&self, authority: Option<String>) -> Result<(), ()> {
        if let Some(a) = &authority
            && Target::new(OurScheme::Http, a, "/").is_err()
        {
            return Err(());
        }
        *self.authority.borrow_mut() = authority;
        Ok(())
    }
    fn get_options(&self) -> Option<RequestOptions> {
        Some(types::GuestRequestOptions::clone(&self.options))
    }
    fn get_headers(&self) -> Fields {
        OurFields::shared(self.headers.clone())
    }
    fn consume_body(this: Request, res: DoneFuture) -> (StreamReader<u8>, TrailersFuture) {
        drop(res);
        let this = this.into_inner::<OurRequest>();
        this.body.consume().unwrap_or_else(|()| empty_body())
    }
}

/// A body with no bytes and no trailers.
fn empty_body() -> (StreamReader<u8>, TrailersFuture) {
    let (writer, reader) = wit_stream::new::<u8>();
    drop(writer);
    let (trailers, trailers_reader) =
        wit_future::new::<Result<Option<Trailers>, ErrorCode>>(|| Ok(None));
    drop(trailers);
    (reader, trailers_reader)
}

/// A `response` resource.
pub struct OurResponse {
    status: Cell<u16>,
    headers: Rc<RefCell<FieldList>>,
    body: Body,
    _done: Option<FutureWriter<Result<(), ErrorCode>>>,
}

impl types::GuestResponse for OurResponse {
    fn new(
        headers: Fields,
        contents: Option<StreamReader<u8>>,
        trailers: TrailersFuture,
    ) -> (Response, DoneFuture) {
        let (done, done_reader) = wit_future::new::<Result<(), ErrorCode>>(|| Ok(()));
        let response = OurResponse {
            status: Cell::new(200),
            headers: take_list(headers),
            body: Body::new(contents, Some(trailers)),
            _done: Some(done),
        };
        (Response::new(response), done_reader)
    }
    fn get_status_code(&self) -> u16 {
        self.status.get()
    }
    fn set_status_code(&self, status: u16) -> Result<(), ()> {
        if !(100..=599).contains(&status) {
            return Err(());
        }
        self.status.set(status);
        Ok(())
    }
    fn get_headers(&self) -> Fields {
        OurFields::shared(self.headers.clone())
    }
    fn consume_body(this: Response, res: DoneFuture) -> (StreamReader<u8>, TrailersFuture) {
        drop(res);
        let this = this.into_inner::<OurResponse>();
        this.body.consume().unwrap_or_else(|()| empty_body())
    }
}

impl<W: Way> types::Guest for Exports<W> {
    type Fields = OurFields;
    type Request = OurRequest;
    type RequestOptions = OurOptions;
    type Response = OurResponse;
}

// ---- the client ----

/// Reads a body stream to its end, at most `bounds::LARGE_BODY` bytes.
async fn read_body(mut contents: StreamReader<u8>) -> Result<Vec<u8>, ErrorCode> {
    let mut body = Vec::new();
    loop {
        let (result, data) = contents.read(Vec::with_capacity(READ)).await;
        match result {
            StreamResult::Complete(_) => {
                body.extend_from_slice(&data);
                if body.len() > bounds::LARGE_BODY {
                    return Err(ErrorCode::HttpRequestBodySize(None));
                }
            }
            _ => return Ok(body),
        }
    }
}

fn method_text(m: &Method) -> String {
    match m {
        Method::Get => "GET".into(),
        Method::Head => "HEAD".into(),
        Method::Post => "POST".into(),
        Method::Put => "PUT".into(),
        Method::Delete => "DELETE".into(),
        Method::Connect => "CONNECT".into(),
        Method::Options => "OPTIONS".into(),
        Method::Trace => "TRACE".into(),
        Method::Patch => "PATCH".into(),
        Method::Other(s) => s.clone(),
    }
}

async fn send<W: Way>(request: OurRequest) -> Result<Response, ErrorCode> {
    let scheme = match request.scheme.borrow().clone() {
        Some(Scheme::Http) => OurScheme::Http,
        Some(Scheme::Https) | None => OurScheme::Https,
        Some(Scheme::Other(_)) => return Err(ErrorCode::HttpRequestUriInvalid),
    };
    let authority = request
        .authority
        .borrow()
        .clone()
        .ok_or(ErrorCode::HttpRequestUriInvalid)?;
    let path = request.path.borrow().clone().unwrap_or_else(|| "/".into());
    let target = Target::new(scheme, &authority, &path).map_err(|f| error_code(&f))?;
    let method = method_text(&request.method.borrow());
    let (contents, trailers) = request
        .body
        .consume()
        .map_err(|()| internal("the body was taken"))?;
    let body = read_body(contents).await?;
    if let Ok(Some(_)) = trailers.await {
        return Err(internal("trailers on a request are not sent"));
    }
    let fields = request.headers.borrow().entries.clone();
    let exchange = W::exchange(Whole {
        method,
        target,
        fields,
        body,
    });
    let answer = within(request.options.exchange_ns(), exchange)
        .await
        .unwrap_or(Err(ErrorCode::ConnectionReadTimeout))?;
    // The request's body went out whole: its outcome future gives `Ok` as its writer drops.
    drop(request.done.borrow_mut().take());
    let (body_writer, body_reader) = wit_stream::new::<u8>();
    let (trailers_writer, trailers_reader) =
        wit_future::new::<Result<Option<Trailers>, ErrorCode>>(|| Ok(None));
    drop(trailers_writer);
    let bytes = answer.body;
    // Written as the caller reads, by this task after `send` has returned.
    wit_bindgen::spawn_local(async move {
        let mut body_writer = body_writer;
        let _ = body_writer.write_all(bytes).await;
    });
    let response = OurResponse {
        status: Cell::new(answer.status),
        headers: Rc::new(RefCell::new(FieldList {
            entries: answer.fields,
        })),
        body: Body::new(Some(body_reader), Some(trailers_reader)),
        _done: None,
    };
    Ok(Response::new(response))
}

impl<W: Way> client::Guest for Exports<W> {
    async fn send(request: Request) -> Result<Response, ErrorCode> {
        let request = request.into_inner::<OurRequest>();
        let done = request.done.borrow_mut().take();
        let result = send::<W>(OurRequest {
            done: RefCell::new(None),
            ..request
        })
        .await;
        if let (Err(e), Some(done)) = (&result, done) {
            let e = e.clone();
            wit_bindgen::spawn_local(async move {
                let _ = done.write(Err(e)).await;
            });
        }
        result
    }
}

// ---- WebSockets ----

/// What a WebSocket shares between its calls.
struct Socket {
    protocol: Option<String>,
    wire: RefCell<Option<Conn>>,
    /// Frames to write; whoever holds the wire writes them all before giving it back.
    outbox: RefCell<Vec<Vec<u8>>>,
    writing: Cell<bool>,
    receiver: RefCell<Receiver>,
    /// The receive side, held by the one call reading it.
    rx: RefCell<Option<Incoming>>,
    closed: RefCell<Option<(u16, String)>>,
    close_sent: Cell<bool>,
}

fn mask() -> [u8; 4] {
    random::<4>()
}

impl Socket {
    /// Queues `frame` and writes the queue if no other call is writing.
    async fn write(&self, frame: Vec<u8>) -> Result<(), ErrorCode> {
        self.outbox.borrow_mut().push(frame);
        if self.writing.get() {
            return Ok(());
        }
        let Some(mut wire) = self.wire.borrow_mut().take() else {
            return Err(ErrorCode::ConnectionTerminated);
        };
        self.writing.set(true);
        let mut result = Ok(());
        loop {
            let next: Vec<Vec<u8>> = core::mem::take(&mut *self.outbox.borrow_mut());
            if next.is_empty() {
                break;
            }
            for f in next {
                if result.is_ok() {
                    result = wire.write(f).await;
                }
            }
        }
        self.writing.set(false);
        *self.wire.borrow_mut() = Some(wire);
        result
    }

    fn set_closed(&self, code: u16, reason: &str) {
        let mut closed = self.closed.borrow_mut();
        if closed.is_none() {
            *closed = Some((code, reason.to_owned()));
        }
    }

    /// Ends the connection: the wire dropped, so the proxy sees it closed.
    fn end(&self) {
        if !self.writing.get() {
            drop(self.wire.borrow_mut().take());
        }
    }

    async fn close_with(&self, code: u16, reason: &str) {
        if !self.close_sent.replace(true) {
            let _ = self
                .write(bramble_http_wire::close_frame(code, reason, mask()))
                .await;
        }
        self.set_closed(code, reason);
    }

    async fn receive(&self) -> Option<WsMessage> {
        loop {
            if self.closed.borrow().is_some() {
                self.end();
                return None;
            }
            let next = self.receiver.borrow_mut().read();
            match next {
                Ok(Some(Received::Message(m))) => return Some(m),
                Ok(Some(Received::Ping(p))) => {
                    let _ = self.write(bramble_http_wire::pong_frame(&p, mask())).await;
                }
                Ok(Some(Received::Close(code, reason))) => {
                    let code = code.unwrap_or(1005);
                    let echo = if code == 1005 { 1000 } else { code };
                    self.close_with(echo, "").await;
                    *self.closed.borrow_mut() = Some((code, reason));
                }
                // A pong, or what a later codec reads that this client does not use.
                Ok(Some(_)) => {}
                Ok(None) => match self.read().await {
                    Some(bytes) if !bytes.is_empty() => self.receiver.borrow_mut().push(&bytes),
                    Some(_) => self.set_closed(1006, "the connection ended"),
                    // Another call is receiving: messages are taken one call at a time.
                    None => return None,
                },
                Err(Fault { code, why }) => self.close_with(code, why).await,
            }
        }
    }

    /// Reads more bytes (empty: the connection ended); `None` while another call is reading.
    async fn read(&self) -> Option<Vec<u8>> {
        let mut rx = self.rx.borrow_mut().take()?;
        let data = rx.next().await;
        *self.rx.borrow_mut() = Some(rx);
        Some(data)
    }
}

/// A WebSocket `connection` resource: framed here, or carried whole by the host.
pub struct OurConnection(Kind);

enum Kind {
    Framed(Rc<Socket>),
    Host(Rc<dyn HostSocket>),
}

fn ours(message: Message) -> WsMessage {
    match message {
        Message::Text(t) => WsMessage::Text(t),
        Message::Binary(b) => WsMessage::Binary(b),
    }
}

fn theirs(message: WsMessage) -> Message {
    match message {
        WsMessage::Text(t) => Message::Text(t),
        WsMessage::Binary(b) => Message::Binary(b),
    }
}

impl websocket::GuestConnection for OurConnection {
    fn protocol(&self) -> Option<String> {
        match &self.0 {
            Kind::Framed(s) => s.protocol.clone(),
            Kind::Host(h) => h.protocol(),
        }
    }

    async fn send(&self, message: Message) -> Result<(), ErrorCode> {
        let socket = match &self.0 {
            Kind::Framed(s) => s.clone(),
            Kind::Host(h) => return h.clone().send(ours(message)).await,
        };
        if socket.closed.borrow().is_some() || socket.close_sent.get() {
            return Err(ErrorCode::ConnectionTerminated);
        }
        let frame =
            bramble_http_wire::message_frame(&ours(message), mask()).map_err(|f| error_code(&f))?;
        socket.write(frame).await
    }

    async fn receive(&self) -> Option<Message> {
        let socket = match &self.0 {
            Kind::Framed(s) => s.clone(),
            Kind::Host(h) => return h.clone().receive().await.map(theirs),
        };
        socket.receive().await.map(theirs)
    }

    fn closed(&self) -> Option<(u16, String)> {
        match &self.0 {
            Kind::Framed(s) => s.closed.borrow().clone(),
            Kind::Host(h) => h.closed(),
        }
    }

    async fn close(&self, code: u16, reason: String) {
        let socket = match &self.0 {
            Kind::Framed(s) => s.clone(),
            Kind::Host(h) => return h.clone().close(code, reason).await,
        };
        socket.close_with(code, &reason).await;
        socket.end();
    }
}

async fn open<W: Way>(
    url: &str,
    headers: &[(String, Vec<u8>)],
    protocols: &[String],
) -> Result<Socket, OpenError> {
    let failed = |f: Failure| OpenError::Failed(error_code(&f));
    let target = Target::parse_websocket(url).map_err(failed)?;
    let key = random::<16>();
    let head = bramble_http_wire::upgrade_head_as(W::FORM, &target, headers, protocols, &key)
        .map_err(failed)?;
    let exchange = async {
        let mut wire = W::open(&target).await?;
        wire.write(head).await?;
        let (answer, rest) = wire.answer(Asked::Upgrade).await?;
        Ok::<_, ErrorCode>((wire, answer, rest))
    };
    let (mut wire, answer, rest) = within(REQUEST_NS, exchange)
        .await
        .unwrap_or(Err(ErrorCode::ConnectionReadTimeout))
        .map_err(OpenError::Failed)?;
    if answer.status != 101
        && let Some(reason) = answer.text("bramble-refused")
    {
        return Err(OpenError::Forbidden(reason.to_owned()));
    }
    let protocol = match bramble_http_wire::check_upgrade(&answer, &key, protocols) {
        Ok(p) => p,
        Err(Failure::Refused(status)) => return Err(OpenError::Refused(status)),
        Err(f) => return Err(failed(f)),
    };
    let rx = wire.rx.take();
    Ok(Socket {
        protocol,
        wire: RefCell::new(Some(wire)),
        outbox: RefCell::new(Vec::new()),
        writing: Cell::new(false),
        receiver: RefCell::new(Receiver::new(&rest)),
        rx: RefCell::new(rx),
        closed: RefCell::new(None),
        close_sent: Cell::new(false),
    })
}

impl<W: Way> websocket::Guest for Exports<W> {
    type Connection = OurConnection;

    async fn open(
        url: String,
        headers: Vec<(String, Vec<u8>)>,
        subprotocols: Vec<String>,
    ) -> Result<Connection, OpenError> {
        if let Some(host) = W::socket(url.clone(), subprotocols.clone()).await {
            return host.map(|h| Connection::new(OurConnection(Kind::Host(h))));
        }
        let socket = open::<W>(&url, &headers, &subprotocols).await?;
        Ok(Connection::new(OurConnection(Kind::Framed(Rc::new(
            socket,
        )))))
    }
}

// ---- Tunnels (decision 0091) ----

/// A tunnel `connection` resource: its connection's sending half, and its receiving half, each
/// held by the one call using it.
pub struct OurTunnel {
    wire: RefCell<Option<Conn>>,
    rx: RefCell<Option<Incoming>>,
}

impl tunnel::GuestConnection for OurTunnel {
    async fn send(&self, bytes: Vec<u8>) -> Result<(), ErrorCode> {
        // One call at a time: a second while one writes finds no wire.
        let Some(mut wire) = self.wire.borrow_mut().take() else {
            return Err(ErrorCode::ConnectionTerminated);
        };
        let result = wire.write(bytes).await;
        if result.is_ok() {
            *self.wire.borrow_mut() = Some(wire);
        }
        result
    }

    async fn receive(&self) -> Option<Vec<u8>> {
        let mut rx = self.rx.borrow_mut().take()?;
        let data = rx.next().await;
        if data.is_empty() {
            return None;
        }
        *self.rx.borrow_mut() = Some(rx);
        Some(data)
    }
}

impl<W: Way> tunnel::Guest for Exports<W> {
    type Connection = OurTunnel;

    async fn open(host: String, port: u16) -> Result<TunnelConnection, TunnelOpenError> {
        let Some(opened) = W::tunnel(host, port).await else {
            return Err(TunnelOpenError::NotHere);
        };
        let mut wire = opened.map_err(TunnelOpenError::Failed)?;
        let rx = wire.rx.take();
        Ok(TunnelConnection::new(OurTunnel {
            wire: RefCell::new(Some(wire)),
            rx: RefCell::new(rx),
        }))
    }
}

/// The four exports (`wasi:http/types`, `wasi:http/client`, `bramble:http/websocket`,
/// `bramble:http/tunnel`) of a component whose requests leave by `W`: what its `export!` names.
pub struct Exports<W>(PhantomData<W>);

#[cfg(test)]
mod tests {
    use super::*;

    /// A way that names no tunnel of its own: as the tab's (`bramble-http-fetch`), which has no
    /// TCP.
    struct Tab;

    impl Way for Tab {
        const FORM: Form = Form::Absolute;

        async fn open(_target: &Target) -> Result<Conn, ErrorCode> {
            Err(ErrorCode::HttpRequestDenied)
        }
    }

    /// A way opens a tunnel only where it says how (decision 0091): the tab's plug names none, so
    /// its `bramble:http/tunnel` answers `not-here`, which the edge answers `no-tunnels-here`.
    #[test]
    fn a_way_that_names_no_tunnel_opens_none() {
        let opened = wit_bindgen::block_on(Tab::tunnel("api.example".to_owned(), 443));
        assert!(opened.is_none());
    }
}
