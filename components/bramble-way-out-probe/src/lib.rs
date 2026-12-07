//! A device that tries a box's way out from where the meeting device stands, and journals what
//! came back: `brambled`'s checks of its way out (decision 0067, stage b1.5). It makes requests
//! and a WebSocket through its image's `bramble-http-out` (so through the node's out side and its
//! rules), sends a datagram to a UDP echo and a STUN Binding request through the router's
//! uplink from one socket, and reads the STUN answer.
//!
//! **Settings** (under `app.bramble-way-out-probe.`): `get`, URLs to fetch in turn,
//! comma-separated; `ws`, a `ws:` or `wss:` URL to open, say `one` and `two` to, read two
//! messages from and close; `stun`, the STUN server's `address:port`; `udp`, the echo's
//! `address:port`. **Events**: `probe-get index status bytes refused`, `probe-get-failed index
//! reason`; `probe-ws-opened`, `probe-ws-message text`, `probe-ws-closed code`, `probe-ws-failed
//! reason`; `probe-stun mapped`; `probe-udp bytes`; `probe-udp-failed reason`; `probe-done` last.
//! This file is the STUN codec, sans-IO; `src/component.rs` the glue, compiled for wasm only.

#![deny(unsafe_code)]

#[cfg(all(target_arch = "wasm32", not(test)))]
mod component;

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// The prefix of its settings.
pub const PREFIX: &str = "app.bramble-way-out-probe.";

const MAGIC: [u8; 4] = [0x21, 0x12, 0xa4, 0x42];

/// A STUN Binding request (RFC 8489) with transaction id `tid` and no attributes.
pub fn binding_request(tid: [u8; 12]) -> [u8; 20] {
    let mut m = [0u8; 20];
    m[1] = 1;
    m[4..8].copy_from_slice(&MAGIC);
    m[8..].copy_from_slice(&tid);
    m
}

/// The XOR-MAPPED-ADDRESS of a Binding success response to `tid`; `None` for anything else.
pub fn mapped(msg: &[u8], tid: [u8; 12]) -> Option<SocketAddr> {
    if msg.get(..2)? != [1, 1] || msg.get(4..8)? != MAGIC || msg.get(8..20)? != tid {
        return None;
    }
    let length = usize::from(u16::from_be_bytes([*msg.get(2)?, *msg.get(3)?]));
    let mut attrs = msg.get(20..20usize.checked_add(length)?)?;
    while let Some(&[k0, k1, l0, l1]) = attrs.get(..4) {
        let kind = u16::from_be_bytes([k0, k1]);
        let len = usize::from(u16::from_be_bytes([l0, l1]));
        let value = attrs.get(4..4usize.checked_add(len)?)?;
        if kind == 0x0020 {
            let port = u16::from_be_bytes([*value.get(2)?, *value.get(3)?]) ^ 0x2112;
            return match *value.get(1)? {
                1 => {
                    let x: [u8; 4] = value.get(4..8)?.try_into().ok()?;
                    let a = u32::from_be_bytes(x) ^ u32::from_be_bytes(MAGIC);
                    Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::from(a)), port))
                }
                2 => {
                    let x: [u8; 16] = value.get(4..20)?.try_into().ok()?;
                    let mut key = [0u8; 16];
                    key[..4].copy_from_slice(&MAGIC);
                    key[4..].copy_from_slice(&tid);
                    let a: [u8; 16] = core::array::from_fn(|i| x[i] ^ key[i]);
                    Some(SocketAddr::new(IpAddr::V6(Ipv6Addr::from(a)), port))
                }
                _ => None,
            };
        }
        let padded = len.checked_add(3)? & !3;
        attrs = attrs.get(4usize.checked_add(padded)?..).unwrap_or_default();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// A success response naming `addr`, as a server writes it.
    fn response(tid: [u8; 12], addr: SocketAddrV4Like) -> Vec<u8> {
        let mut m = vec![1, 1, 0, 12];
        m.extend_from_slice(&MAGIC);
        m.extend_from_slice(&tid);
        m.extend_from_slice(&[0, 0x20, 0, 8, 0, 1]);
        m.extend_from_slice(&(addr.1 ^ 0x2112).to_be_bytes());
        m.extend_from_slice(&(u32::from(addr.0) ^ u32::from_be_bytes(MAGIC)).to_be_bytes());
        m
    }

    type SocketAddrV4Like = (Ipv4Addr, u16);

    #[test]
    fn a_binding_answer_names_the_mapped_address() {
        let tid = [7; 12];
        let req = binding_request(tid);
        assert_eq!(&req[..4], &[0, 1, 0, 0]);
        let r = response(tid, (Ipv4Addr::LOCALHOST, 40_001));
        assert_eq!(mapped(&r, tid), Some("127.0.0.1:40001".parse().unwrap()));
        assert_eq!(mapped(&r, [8; 12]), None, "another transaction's");
        assert_eq!(mapped(&req, tid), None, "a request is no answer");
    }

    proptest! {
        #[test]
        fn any_bytes_are_read_without_a_panic(bytes in proptest::collection::vec(any::<u8>(), 0..80)) {
            let _ = mapped(&bytes, [0; 12]);
        }

        #[test]
        fn what_is_written_is_read(a in any::<u32>(), port in any::<u16>(), tid in any::<[u8; 12]>()) {
            let addr = Ipv4Addr::from(a);
            prop_assert_eq!(
                mapped(&response(tid, (addr, port)), tid),
                Some(SocketAddr::new(IpAddr::V4(addr), port))
            );
        }
    }
}
