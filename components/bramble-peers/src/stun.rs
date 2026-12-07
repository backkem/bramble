//! STUN Binding (RFC 8489), the client's part a peer needs to learn its server-reflexive
//! address: a request with no attributes, and the mapped address read from a success response.
//!
//! Every response is untrusted bytes: [`mapped_address`] reads them with checked slices and
//! answers `None` for anything that is not a well-formed success for the transaction asked.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// The magic cookie, bytes 4..8 of every STUN message.
pub const MAGIC: u32 = 0x2112_A442;
/// A STUN message's fixed header.
const HEADER: usize = 20;
/// The cookie's high half, which XORs a port.
const MAGIC_HIGH: u16 = 0x2112;
const BINDING_REQUEST: u16 = 0x0001;
const BINDING_SUCCESS: u16 = 0x0101;
const MAPPED_ADDRESS: u16 = 0x0001;
const XOR_MAPPED_ADDRESS: u16 = 0x0020;

/// A Binding request of transaction `id`, with no attributes: 20 bytes.
pub fn binding_request(id: &[u8; 12]) -> Vec<u8> {
    let mut m = Vec::with_capacity(HEADER);
    m.extend_from_slice(&BINDING_REQUEST.to_be_bytes());
    m.extend_from_slice(&0u16.to_be_bytes());
    m.extend_from_slice(&MAGIC.to_be_bytes());
    m.extend_from_slice(id);
    m
}

/// Whether `bytes` may be a STUN message: its first two bits zero and the magic cookie in
/// place (RFC 8489, section 6).
pub fn is_stun(bytes: &[u8]) -> bool {
    bytes.len() >= HEADER
        && bytes.first().is_some_and(|b| b & 0xc0 == 0)
        && bytes.get(4..8) == Some(&MAGIC.to_be_bytes()[..])
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let b = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes([*b.first()?, *b.get(1)?]))
}

/// The address a success response to the Binding request `id` maps: its XOR-MAPPED-ADDRESS,
/// else its MAPPED-ADDRESS. `None` for anything else.
pub fn mapped_address(bytes: &[u8], id: &[u8; 12]) -> Option<SocketAddr> {
    if !is_stun(bytes) || u16_at(bytes, 0)? != BINDING_SUCCESS {
        return None;
    }
    if bytes.get(8..HEADER)? != id {
        return None;
    }
    let length = usize::from(u16_at(bytes, 2)?);
    let body = bytes.get(HEADER..HEADER.checked_add(length)?)?;
    let mut at = 0usize;
    let mut plain = None;
    while at < body.len() {
        let kind = u16_at(body, at)?;
        let len = usize::from(u16_at(body, at.checked_add(2)?)?);
        let start = at.checked_add(4)?;
        let value = body.get(start..start.checked_add(len)?)?;
        match kind {
            XOR_MAPPED_ADDRESS => return address(value, Some(id)),
            MAPPED_ADDRESS => plain = plain.or_else(|| address(value, None)),
            _ => {}
        }
        // Each attribute is padded to four bytes.
        at = start.checked_add(len.checked_add(3)? & !3)?;
    }
    plain
}

/// An address attribute's value; XORed with the cookie (and `id`) when `id` is given.
fn address(value: &[u8], id: Option<&[u8; 12]>) -> Option<SocketAddr> {
    let family = *value.get(1)?;
    let mut port = u16_at(value, 2)?;
    let cookie = MAGIC.to_be_bytes();
    if id.is_some() {
        port ^= MAGIC_HIGH;
    }
    let ip = match family {
        0x01 => {
            let mut a: [u8; 4] = value.get(4..8)?.try_into().ok()?;
            if id.is_some() {
                for (b, k) in a.iter_mut().zip(cookie) {
                    *b ^= k;
                }
            }
            IpAddr::V4(Ipv4Addr::from(a))
        }
        0x02 => {
            let mut a: [u8; 16] = value.get(4..20)?.try_into().ok()?;
            if let Some(id) = id {
                let key = cookie.iter().chain(id.iter());
                for (b, k) in a.iter_mut().zip(key) {
                    *b ^= k;
                }
            }
            IpAddr::V6(Ipv6Addr::from(a))
        }
        _ => return None,
    };
    Some(SocketAddr::new(ip, port))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// A success response of transaction `id` with `attributes` (kind, value), each padded.
    fn success(id: &[u8; 12], attributes: &[(u16, Vec<u8>)]) -> Vec<u8> {
        let mut body = Vec::new();
        for (kind, value) in attributes {
            body.extend_from_slice(&kind.to_be_bytes());
            body.extend_from_slice(&u16::try_from(value.len()).unwrap().to_be_bytes());
            body.extend_from_slice(value);
            while body.len() % 4 != 0 {
                body.push(0);
            }
        }
        let mut m = Vec::new();
        m.extend_from_slice(&BINDING_SUCCESS.to_be_bytes());
        m.extend_from_slice(&u16::try_from(body.len()).unwrap().to_be_bytes());
        m.extend_from_slice(&MAGIC.to_be_bytes());
        m.extend_from_slice(id);
        m.extend_from_slice(&body);
        m
    }

    /// The XOR-MAPPED-ADDRESS of RFC 5769's IPv4 response (section 2.2): 192.0.2.1:32853,
    /// after a SOFTWARE attribute of an odd length.
    #[test]
    fn rfc_5769s_ipv4_response() {
        let id = [
            0xb7, 0xe7, 0xa7, 0x01, 0xbc, 0x34, 0xd6, 0x86, 0xfa, 0x87, 0xdf, 0xae,
        ];
        let m = success(
            &id,
            &[
                (0x8022, b"test vector".to_vec()),
                (
                    XOR_MAPPED_ADDRESS,
                    vec![0x00, 0x01, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43],
                ),
            ],
        );
        assert_eq!(
            mapped_address(&m, &id),
            Some("192.0.2.1:32853".parse().unwrap())
        );
        // Another transaction's answer is not this one's.
        assert_eq!(mapped_address(&m, &[0; 12]), None);
    }

    #[test]
    fn a_request_is_twenty_bytes_and_stun() {
        let r = binding_request(&[9; 12]);
        assert_eq!(r.len(), 20);
        assert!(is_stun(&r));
        assert_eq!(mapped_address(&r, &[9; 12]), None);
    }

    fn encoded(addr: SocketAddr, id: &[u8; 12], xor: bool) -> Vec<u8> {
        let mut v = vec![0u8];
        let key: Vec<u8> = MAGIC.to_be_bytes().iter().chain(id).copied().collect();
        let port = if xor {
            addr.port() ^ MAGIC_HIGH
        } else {
            addr.port()
        };
        let ip = match addr.ip() {
            IpAddr::V4(a) => {
                v.push(1);
                a.octets().to_vec()
            }
            IpAddr::V6(a) => {
                v.push(2);
                a.octets().to_vec()
            }
        };
        v.extend_from_slice(&port.to_be_bytes());
        for (i, b) in ip.into_iter().enumerate() {
            v.push(if xor { b ^ key[i] } else { b });
        }
        v
    }

    proptest! {
        /// Whatever arrives, reading it never panics.
        #[test]
        fn any_bytes_are_read_without_a_panic(bytes in proptest::collection::vec(any::<u8>(), 0..96),
                                              id in any::<[u8; 12]>()) {
            let _ = mapped_address(&bytes, &id);
            let _ = is_stun(&bytes);
        }

        /// A mapped address, written either way, reads back as written; the XORed one wins.
        #[test]
        fn a_mapped_address_round_trips(ip4 in any::<[u8; 4]>(), ip6 in any::<[u8; 16]>(),
                                        port in any::<u16>(), id in any::<[u8; 12]>(),
                                        v6 in any::<bool>()) {
            let ip = if v6 { IpAddr::from(ip6) } else { IpAddr::from(ip4) };
            let addr = SocketAddr::new(ip, port);
            let other = SocketAddr::new(IpAddr::from([10, 0, 0, 1]), 9);
            let both = success(&id, &[
                (MAPPED_ADDRESS, encoded(other, &id, false)),
                (XOR_MAPPED_ADDRESS, encoded(addr, &id, true)),
            ]);
            prop_assert_eq!(mapped_address(&both, &id), Some(addr));
            let plain = success(&id, &[(MAPPED_ADDRESS, encoded(addr, &id, false))]);
            prop_assert_eq!(mapped_address(&plain, &id), Some(addr));
        }
    }
}
