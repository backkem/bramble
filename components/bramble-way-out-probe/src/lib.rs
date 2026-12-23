//! A device that tries a box's way out from where the meeting device stands, and journals what
//! came back: `brambled`'s checks of its way out (decision 0067, stage b1.5). It makes requests
//! and a WebSocket through its image's `bramble-http-out` (so through the node's out side and its
//! rules), sends a datagram to a UDP echo and a STUN Binding request through the router's
//! uplink from one socket, and reads the STUN answer.
//!
//! **Settings** (under `app.bramble-way-out-probe.`): `get`, URLs to fetch in turn,
//! comma-separated; `post`, URLs to send a `POST` of `{}` to in turn, after the gets, each with
//! `field` (`name:value`) if given, `every` milliseconds apart if given (decision 0074); `ws`, a `ws:` or `wss:` URL to open, say
//! `one` and `two` to, read two messages from and close; `stun`, the STUN server's
//! `address:port`; `udp`, the echo's `address:port`; `udp-refused`, an `address:port` the host
//! does not grant, sent one datagram from the same socket before the echo (lost, the socket kept:
//! decision 0089). **Events**: `probe-get index status bytes
//! refused`, `probe-get-failed index reason`; `probe-post` and `probe-post-failed` likewise;
//! `probe-ws-opened`, `probe-ws-message text`, `probe-ws-closed code`, `probe-ws-failed reason`;
//! `probe-stun mapped`; `probe-udp-refused to said`; `probe-udp bytes`; `probe-udp-failed reason`;
//! `probe-done` last.
//!
//! **As an app's replica** (decision 0075; check-only, in no release): given `plan`, it runs as
//! a box's app replica does. It listens on `listen` (so its app host finds it ready), says
//! `probe-facts app=<its app> out=<app.bramble.out, or none>`, then takes the plan's steps in
//! turn against `base` (`https://host`), each `POST` signed with its replica's key
//! (`app.bramble.access-key-id` and its secret) as 0075 says, through its `bramble-http-out` to
//! `app.bramble.out` ([`Step`]), its requests' timeouts set to the longest wait a rule may name.
//! **Events**: `probe-step index kind status refused bytes`, `probe-step-failed index kind reason`;
//! `probe-connect to outcome` for a `connect` step; `probe-done` last.
//!
//! This file is the STUN codec and the plan's text, sans-IO; `src/component.rs` the glue,
//! compiled for wasm only.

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

/// One step of an app replica's plan (decision 0075), as `plan` writes it: steps separated by
/// `,`, each `<kind>:<argument>`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Step {
    /// `signed:<path>` or `signed:<path>:<KiB>`: a `POST` to `base` + path, its body `{}` or that
    /// many KiB, signed with the replica's key.
    Signed {
        /// The path and query.
        path: String,
        /// The body's size in KiB; `None`: `{}`.
        kib: Option<u32>,
    },
    /// `unsigned:<path>`: the same, with no signature.
    Unsigned(String),
    /// `made-up:<path>`: signed with a key the box did not make.
    MadeUp(String),
    /// `twice:<path>`: one signature, sent on two requests one after the other.
    Twice(String),
    /// `connect:<address:port>`: a TCP connection opened and closed, nothing sent.
    Connect(SocketAddr),
}

impl Step {
    /// Its kind, as its events name it.
    pub fn kind(&self) -> &'static str {
        match self {
            Step::Signed { .. } => "signed",
            Step::Unsigned(_) => "unsigned",
            Step::MadeUp(_) => "made-up",
            Step::Twice(_) => "twice",
            Step::Connect(_) => "connect",
        }
    }
}

/// The steps `text` names; an error names the first it cannot read.
pub fn plan(text: &str) -> Result<Vec<Step>, String> {
    let path = |p: &str| {
        if p.starts_with('/') {
            Ok(p.to_owned())
        } else {
            Err(format!("a path begins with /: {p}"))
        }
    };
    text.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|step| {
            let (kind, arg) = step
                .split_once(':')
                .ok_or_else(|| format!("a step is <kind>:<argument>: {step}"))?;
            Ok(match kind {
                "signed" => match arg.rsplit_once(':') {
                    Some((p, kib))
                        if kib.bytes().all(|b| b.is_ascii_digit()) && !kib.is_empty() =>
                    {
                        Step::Signed {
                            path: path(p)?,
                            kib: Some(kib.parse().map_err(|_| format!("KiB: {kib}"))?),
                        }
                    }
                    _ => Step::Signed {
                        path: path(arg)?,
                        kib: None,
                    },
                },
                "unsigned" => Step::Unsigned(path(arg)?),
                "made-up" => Step::MadeUp(path(arg)?),
                "twice" => Step::Twice(path(arg)?),
                "connect" => Step::Connect(
                    arg.parse()
                        .map_err(|_| format!("an address and port: {arg}"))?,
                ),
                other => return Err(format!("no step {other}")),
            })
        })
        .collect()
}

/// A body of `kib` KiB, or `{}`.
pub fn body(kib: Option<u32>) -> Vec<u8> {
    match kib {
        Some(k) => vec![b'a'; usize::try_from(k).unwrap_or(0).saturating_mul(1024)],
        None => b"{}".to_vec(),
    }
}

#[cfg(test)]
mod plan_tests {
    use super::*;

    #[test]
    fn a_plan_read() {
        let steps = plan(
            "signed:/v1/messages, signed:/v1/messages?wait=90000:200, unsigned:/v1/m, \
             made-up:/v1/m,twice:/v1/m,connect:[fd00:1a::1]:3128",
        )
        .unwrap();
        assert_eq!(
            steps,
            vec![
                Step::Signed {
                    path: "/v1/messages".into(),
                    kib: None
                },
                Step::Signed {
                    path: "/v1/messages?wait=90000".into(),
                    kib: Some(200)
                },
                Step::Unsigned("/v1/m".into()),
                Step::MadeUp("/v1/m".into()),
                Step::Twice("/v1/m".into()),
                Step::Connect("[fd00:1a::1]:3128".parse().unwrap()),
            ]
        );
        assert_eq!(body(Some(2)).len(), 2048);
        assert_eq!(body(None), b"{}");
        for bad in ["signed", "signed:v1", "jump:/x", "connect:nowhere"] {
            assert!(plan(bad).is_err(), "{bad}");
        }
    }
}
