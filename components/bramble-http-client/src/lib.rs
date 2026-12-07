//! The box's means of making a real HTTP request: `wasi:http/client` and `bramble:http/websocket`
//! exported over the netstack's TCP to the server itself, names looked up through the netstack
//! (and so the router's uplink), TLS for `https:` and `wss:` by rustls with RustCrypto's pure-Rust
//! provider and Mozilla's roots compiled in (decision 0067, sections 10.3 and 13.4).
//!
//! It is plugged into the HTTP edge device's image on a box whose router has a way out
//! (`brambled --way-out`): the node's out side keeps the rules, and this component makes what
//! they let through. The exports are `bramble-http-exports`', the same code `bramble-http-out`
//! exports with; this crate says where a request's connection goes (`component.rs`, compiled
//! for wasm only) and holds its TLS ([`Tls`], [`roots`], [`config`]), tested natively and inside
//! wasmtime.
//!
//! **Settings** (the device's config): `app.bramble-http-client.roots`, certificate authorities
//! trusted besides Mozilla's, for a private relay or a check: each certificate's DER in base64
//! (the body of its PEM, without its lines' ends), comma-separated. `brambled --roots <PEM file>`
//! writes it from a file.
//!
//! **Time**: a certificate is checked against the device's wall clock (`std::time::SystemTime`,
//! `wasi:clocks`' wall clock), which `brambled` sets to the machine's clock when the box starts
//! and which then follows the box's paced virtual time.

extern crate alloc;

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;

use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::sync::Arc;
use alloc::vec::Vec;
use std::io::{ErrorKind, Read as _, Write as _};

use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore};

/// The config key of the extra roots.
pub const ROOTS_KEY: &str = "app.bramble-http-client.roots";

/// Why TLS failed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TlsFailure {
    /// The server's certificate is not one this client trusts for its name, or not now.
    Certificate(String),
    /// The server sent this alert.
    Alert(u8, String),
    /// Anything else: bytes that are not TLS, a handshake that cannot agree.
    Protocol(String),
}

/// Mozilla's roots, and each extra root in `extra` (the value of [`ROOTS_KEY`]).
pub fn roots(extra: Option<&str>) -> Result<RootCertStore, TlsFailure> {
    let mut store = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    for one in extra
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let mut pem = String::from("-----BEGIN CERTIFICATE-----\n");
        for line in one.as_bytes().chunks(64) {
            pem.push_str(core::str::from_utf8(line).unwrap_or_default());
            pem.push('\n');
        }
        pem.push_str("-----END CERTIFICATE-----\n");
        let der = CertificateDer::from_pem_slice(pem.as_bytes())
            .map_err(|e| TlsFailure::Certificate(format!("{ROOTS_KEY}: {e:?}")))?;
        store
            .add(der)
            .map_err(|e| TlsFailure::Certificate(format!("{ROOTS_KEY}: {e}")))?;
    }
    Ok(store)
}

/// A client's TLS settings: RustCrypto's provider, its safe protocol versions (TLS 1.3 and 1.2),
/// `roots`, no client certificate.
pub fn config(roots: RootCertStore) -> Result<Arc<ClientConfig>, TlsFailure> {
    let provider = Arc::new(rustls_rustcrypto::provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(failure)?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

fn failure(e: rustls::Error) -> TlsFailure {
    match e {
        rustls::Error::InvalidCertificate(c) => TlsFailure::Certificate(format!("{c:?}")),
        rustls::Error::AlertReceived(a) => TlsFailure::Alert(u8::from(a), format!("{a:?}")),
        other => TlsFailure::Protocol(other.to_string()),
    }
}

/// One TLS client connection as bytes in and bytes out.
pub struct Tls {
    conn: ClientConnection,
}

impl Tls {
    /// A connection to `host` (a name, or an IP address without brackets), its first records
    /// waiting in [`Tls::take`].
    pub fn new(config: Arc<ClientConfig>, host: &str) -> Result<Tls, TlsFailure> {
        let name = ServerName::try_from(host.to_string())
            .map_err(|_| TlsFailure::Certificate(format!("{host:?} is not a server name")))?;
        let mut conn = ClientConnection::new(config, name).map_err(failure)?;
        // The bounds of the way out hold the sizes; a body is sealed whole before it is taken.
        conn.set_buffer_limit(None);
        Ok(Tls { conn })
    }

    /// Takes `cipher` from the server; gives the plain bytes it carried.
    pub fn open(&mut self, cipher: &[u8]) -> Result<Vec<u8>, TlsFailure> {
        let mut rest = cipher;
        let mut plain = Vec::new();
        while !rest.is_empty() {
            let n = self
                .conn
                .read_tls(&mut rest)
                .map_err(|e| TlsFailure::Protocol(e.to_string()))?;
            self.conn.process_new_packets().map_err(failure)?;
            let mut buf = [0u8; 4096];
            loop {
                match self.conn.reader().read(&mut buf) {
                    Ok(0) => break,
                    Ok(k) => plain.extend_from_slice(buf.get(..k).unwrap_or_default()),
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) => return Err(TlsFailure::Protocol(e.to_string())),
                }
            }
            if n == 0 {
                break;
            }
        }
        Ok(plain)
    }

    /// Seals `plain` for the server.
    pub fn seal(&mut self, plain: &[u8]) -> Result<(), TlsFailure> {
        self.conn
            .writer()
            .write_all(plain)
            .map_err(|e| TlsFailure::Protocol(e.to_string()))
    }

    /// The records waiting to be sent.
    pub fn take(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        while self.conn.wants_write() {
            if self.conn.write_tls(&mut out).is_err() {
                break;
            }
        }
        out
    }

    /// Whether the handshake is still under way.
    pub fn handshaking(&self) -> bool {
        self.conn.is_handshaking()
    }
}

#[cfg(test)]
mod tests;
