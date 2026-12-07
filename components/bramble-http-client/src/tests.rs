//! The client's TLS against a server in memory, natively and as wasm: a handshake and bytes both
//! ways with the made-up authority added to the roots; refused without it, for another name, and
//! for bytes that are not TLS, which never make it panic.

use std::sync::Arc;

use proptest::prelude::*;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection};

use super::*;

const CA: &str = include_str!("../tests/tls/ca.pem");
const SERVER: &str = include_str!("../tests/tls/server.pem");
const KEY: &[u8] = include_bytes!("../tests/tls/server.key.der");

/// The CA as `ROOTS_KEY` takes it: its PEM's body.
fn ca_setting() -> String {
    CA.lines().filter(|l| !l.starts_with("-----")).collect()
}

fn server() -> ServerConnection {
    let chain = vec![CertificateDer::from_pem_slice(SERVER.as_bytes()).unwrap()];
    let key = PrivatePkcs8KeyDer::from(KEY.to_vec()).into();
    let config = ServerConfig::builder_with_provider(Arc::new(rustls_rustcrypto::provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .unwrap();
    ServerConnection::new(Arc::new(config)).unwrap()
}

/// Moves records both ways until neither side has any to send; what the client opened.
fn pump(client: &mut Tls, server: &mut ServerConnection) -> Result<Vec<u8>, TlsFailure> {
    let mut opened = Vec::new();
    for _ in 0..16 {
        let to_server = client.take();
        if !to_server.is_empty() {
            server.read_tls(&mut &to_server[..]).unwrap();
            if server.process_new_packets().is_err() {
                // Its alert goes back to the client, which reports it.
                let mut alert = Vec::new();
                let _ = server.write_tls(&mut alert);
                client.open(&alert)?;
                return Err(TlsFailure::Protocol("the server refused".into()));
            }
        }
        let mut to_client = Vec::new();
        while server.wants_write() {
            server.write_tls(&mut to_client).unwrap();
        }
        if to_server.is_empty() && to_client.is_empty() {
            break;
        }
        opened.extend(client.open(&to_client)?);
    }
    Ok(opened)
}

#[test]
fn a_handshake_with_the_added_authority_carries_bytes_both_ways() {
    let config = config(roots(Some(&ca_setting())).unwrap()).unwrap();
    let mut client = Tls::new(config, "198.51.100.1").unwrap();
    let mut server = server();
    assert!(client.handshaking());
    pump(&mut client, &mut server).unwrap();
    assert!(!client.handshaking() && !server.is_handshaking());
    client.seal(b"GET / HTTP/1.1\r\n\r\n").unwrap();
    pump(&mut client, &mut server).unwrap();
    let mut got = vec![0u8; 64];
    let n = server.reader().read(&mut got).unwrap();
    assert_eq!(&got[..n], b"GET / HTTP/1.1\r\n\r\n");
    server.writer().write_all(b"hello, inside").unwrap();
    assert_eq!(pump(&mut client, &mut server).unwrap(), b"hello, inside");
    // By its name too.
    let config = config_with_ca();
    let mut by_name = Tls::new(config, "relay.test").unwrap();
    pump(&mut by_name, &mut self::server()).unwrap();
    assert!(!by_name.handshaking());
}

fn config_with_ca() -> Arc<ClientConfig> {
    config(roots(Some(&ca_setting())).unwrap()).unwrap()
}

#[test]
fn without_the_authority_or_for_another_name_the_certificate_is_refused() {
    let mozilla = config(roots(None).unwrap()).unwrap();
    let mut client = Tls::new(mozilla, "198.51.100.1").unwrap();
    assert!(matches!(
        pump(&mut client, &mut server()),
        Err(TlsFailure::Certificate(_))
    ));
    let mut other = Tls::new(config_with_ca(), "other.test").unwrap();
    assert!(matches!(
        pump(&mut other, &mut server()),
        Err(TlsFailure::Certificate(_))
    ));
}

#[test]
fn roots_that_are_not_certificates_are_refused() {
    assert!(roots(Some("bm90IGEgY2VydGlmaWNhdGU=")).is_err());
    assert!(roots(Some("not base64 at all!")).is_err());
    assert!(roots(Some(" , ")).is_ok(), "nothing extra");
    assert!(
        roots(None).unwrap().len() > 100,
        "Mozilla's roots compiled in"
    );
}

proptest! {
    #[test]
    fn bytes_that_are_not_tls_fail_without_a_panic(bytes in proptest::collection::vec(any::<u8>(), 0..600)) {
        let mut client = Tls::new(config_with_ca(), "relay.test").unwrap();
        let _ = client.take();
        let _ = client.open(&bytes);
    }
}
