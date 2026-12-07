//! Patched in for spike R10 (decision 0056): a self-signed ECDSA P-256 certificate made with
//! RustCrypto, in place of dimpl's `rcgen` feature, which builds aws-lc-rs (C and assembly) and
//! so does not build for wasm32-wasip2 without a C toolchain for wasm.
//!
//! The certificate is what WebRTC needs and no more: X.509 v3, a random 16-byte serial (Firefox
//! wants serials unique across machines: str0m issue 517), `CN=DTLS Peer`, a year's validity
//! from now, the P-256 public key, signed by itself with ECDSA over SHA-256. The private key is
//! PKCS#8, which dimpl's RustCrypto signer reads (`SigningKey::from_pkcs8_der`). Peers check
//! the certificate only by its SHA-256 fingerprint, carried in the SDP.

use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};

/// `1.2.840.10045.2.1`, id-ecPublicKey.
const EC_PUBLIC_KEY: &[u8] = &[0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
/// `1.2.840.10045.3.1.7`, prime256v1.
const PRIME256V1: &[u8] = &[0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
/// `1.2.840.10045.4.3.2`, ecdsa-with-SHA256, in its AlgorithmIdentifier (no parameters).
const ECDSA_SHA256: &[u8] = &[
    0x30, 0x0a, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02,
];
/// `2.5.4.3`, commonName.
const COMMON_NAME: &[u8] = &[0x06, 0x03, 0x55, 0x04, 0x03];

/// A DER element: its tag, its length, its contents.
fn tlv(tag: u8, contents: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let n = contents.len();
    if n < 0x80 {
        out.push(n as u8);
    } else if n <= 0xff {
        out.extend_from_slice(&[0x81, n as u8]);
    } else {
        out.extend_from_slice(&[0x82, (n >> 8) as u8, n as u8]);
    }
    out.extend_from_slice(contents);
    out
}

fn seq(parts: &[&[u8]]) -> Vec<u8> {
    tlv(0x30, &parts.concat())
}

/// A positive INTEGER from big-endian bytes (a leading zero where the top bit is set).
fn positive_integer(bytes: &[u8]) -> Vec<u8> {
    let mut v = bytes.to_vec();
    while v.len() > 1 && v[0] == 0 && v[1] & 0x80 == 0 {
        v.remove(0);
    }
    if v[0] & 0x80 != 0 {
        v.insert(0, 0);
    }
    tlv(0x02, &v)
}

/// UTCTime, `YYMMDDHHMMSSZ` (years 1950 to 2049; GeneralizedTime past that, as RFC 5280 says).
fn time(t: time::OffsetDateTime) -> Vec<u8> {
    let t = t.to_offset(time::UtcOffset::UTC);
    let (tag, year) = if (1950..2050).contains(&t.year()) {
        (0x17, format!("{:02}", t.year() % 100))
    } else {
        (0x18, format!("{:04}", t.year()))
    };
    let s = format!(
        "{year}{:02}{:02}{:02}{:02}{:02}Z",
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    );
    tlv(tag, s.as_bytes())
}

fn name() -> Vec<u8> {
    let cn = seq(&[COMMON_NAME, &tlv(0x0c, b"DTLS Peer")]);
    seq(&[&tlv(0x31, &cn)])
}

/// A self-signed certificate and its PKCS#8 private key, both DER; `None` if the system gives
/// no random bytes.
pub(crate) fn generate() -> Option<(Vec<u8>, Vec<u8>)> {
    let key = loop {
        let mut secret = [0u8; 32];
        getrandom::fill(&mut secret).ok()?;
        // A scalar of zero or past the group's order is refused; draw again (about 2^-32).
        if let Ok(key) = SigningKey::from_slice(&secret) {
            break key;
        }
    };
    let mut serial = [0u8; 16];
    getrandom::fill(&mut serial).ok()?;
    serial[0] &= 0x7f;

    let point = key.verifying_key().to_sec1_bytes();
    let spki = seq(&[&seq(&[EC_PUBLIC_KEY, PRIME256V1]), &tlv(0x03, &[&[0u8][..], &point].concat())]);
    let now = time::OffsetDateTime::now_utc();
    let validity = seq(&[
        &time(now - time::Duration::days(1)),
        &time(now + time::Duration::days(365)),
    ]);
    let version = tlv(0xa0, &tlv(0x02, &[2]));
    let tbs = seq(&[
        &version,
        &positive_integer(&serial),
        ECDSA_SHA256,
        &name(),
        &validity,
        &name(),
        &spki,
    ]);
    let signature: Signature = key.sign(&tbs);
    let signature = signature.to_der();
    let certificate = seq(&[
        &tbs,
        ECDSA_SHA256,
        &tlv(0x03, &[&[0u8][..], signature.as_bytes()].concat()),
    ]);

    // RFC 5915 ECPrivateKey inside RFC 5208 PrivateKeyInfo.
    let secret = key.to_bytes();
    let ec_private_key = seq(&[
        &tlv(0x02, &[1]),
        &tlv(0x04, &secret),
        &tlv(0xa1, &tlv(0x03, &[&[0u8][..], &point].concat())),
    ]);
    let pkcs8 = seq(&[
        &tlv(0x02, &[0]),
        &seq(&[EC_PUBLIC_KEY, PRIME256V1]),
        &tlv(0x04, &ec_private_key),
    ]);
    Some((certificate, pkcs8))
}
