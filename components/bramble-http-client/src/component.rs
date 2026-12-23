//! The glue: `bramble-http-exports`' three exports, each request and WebSocket on a TCP
//! connection of its own to the server itself, in origin form, sealed by [`Tls`] for `https:`
//! and `wss:`. Compiled for wasm only.

// `export!` needs unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

use std::boxed::Box;
use std::cell::RefCell;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::string::{String, ToString as _};
use std::sync::Arc;
use std::vec::Vec;

use bramble_http_exports::bindings::exports::wasi::http::types::TlsAlertReceivedPayload;
use bramble_http_exports::bindings::wasi::config::store;
use bramble_http_exports::{Conn, ErrorCode, Exports, Seal, Way};
use bramble_http_wire::{Form, Scheme, Target};
use rustls::ClientConfig;
use wasip3::sockets::ip_name_lookup;
use wasip3::sockets::types::IpAddress;

use crate::{ROOTS_KEY, Tls, TlsFailure, config, roots};

fn tls_error(f: TlsFailure) -> ErrorCode {
    match f {
        TlsFailure::Certificate(_) => ErrorCode::TlsCertificateError,
        TlsFailure::Alert(id, message) => ErrorCode::TlsAlertReceived(TlsAlertReceivedPayload {
            alert_id: Some(id),
            alert_message: Some(message),
        }),
        _ => ErrorCode::TlsProtocolError,
    }
}

thread_local! {
    /// The client's settings, made once from the device's config.
    static CONFIG: RefCell<Option<Arc<ClientConfig>>> = const { RefCell::new(None) };
}

fn client_config() -> Result<Arc<ClientConfig>, ErrorCode> {
    if let Some(c) = CONFIG.with(|c| c.borrow().clone()) {
        return Ok(c);
    }
    let extra = match store::get(ROOTS_KEY) {
        Ok(v) => v,
        Err(_) => return Err(ErrorCode::ConfigurationError),
    };
    let made = roots(extra.as_deref())
        .and_then(config)
        .map_err(|_| ErrorCode::ConfigurationError)?;
    CONFIG.with(|c| *c.borrow_mut() = Some(made.clone()));
    Ok(made)
}

fn from_wit(a: IpAddress) -> IpAddr {
    match a {
        IpAddress::Ipv4((a, b, c, d)) => IpAddr::V4(Ipv4Addr::new(a, b, c, d)),
        IpAddress::Ipv6((a, b, c, d, e, f, g, h)) => {
            IpAddr::V6(Ipv6Addr::new(a, b, c, d, e, f, g, h))
        }
    }
}

/// The host's addresses: itself if it is one, else what the netstack's lookup answers.
async fn addresses(host: &str) -> Result<Vec<IpAddr>, ErrorCode> {
    if let Ok(a) = host.parse::<IpAddr>() {
        return Ok(Vec::from([a]));
    }
    match ip_name_lookup::resolve_addresses(host.to_string()).await {
        Ok(list) if !list.is_empty() => Ok(list.into_iter().map(from_wit).collect()),
        _ => Err(ErrorCode::DestinationNotFound),
    }
}

/// [`Tls`] as the exports' [`Seal`].
struct Sealed(Tls);

impl Seal for Sealed {
    fn open(&mut self, cipher: &[u8]) -> Result<Vec<u8>, ErrorCode> {
        self.0.open(cipher).map_err(tls_error)
    }
    fn seal(&mut self, plain: &[u8]) -> Result<(), ErrorCode> {
        self.0.seal(plain).map_err(tls_error)
    }
    fn take(&mut self) -> Vec<u8> {
        self.0.take()
    }
    fn handshaking(&self) -> bool {
        self.0.handshaking()
    }
}

/// A TCP connection to `host` (a name, or an address, an IPv6 one in brackets) at `port`: each of
/// its addresses in turn until one answers.
async fn connect(host: &str, port: u16) -> Result<Conn, ErrorCode> {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let mut last = ErrorCode::DestinationNotFound;
    for address in addresses(bare).await? {
        match Conn::connect(SocketAddr::new(address, port)).await {
            Ok(c) => return Ok(c),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// To the server itself: each of its addresses in turn until one answers, then TLS if the
/// scheme says so, its name the URL's host. A tunnel (decision 0091) the same, without TLS: the
/// device's own is inside it.
struct Direct;

impl Way for Direct {
    const FORM: Form = Form::Origin;

    async fn tunnel(host: String, port: u16) -> Option<Result<Conn, ErrorCode>> {
        Some(connect(&host, port).await)
    }

    async fn open(target: &Target) -> Result<Conn, ErrorCode> {
        let host: String = target.host();
        let bare = host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_string();
        let conn = connect(&host, target.port()).await?;
        match target.scheme {
            Scheme::Https => {
                let tls = Tls::new(client_config()?, &bare).map_err(tls_error)?;
                conn.secure(Box::new(Sealed(tls))).await
            }
            _ => Ok(conn),
        }
    }
}

type Component = Exports<Direct>;

bramble_http_exports::bindings::export!(Component with_types_in bramble_http_exports::bindings);
