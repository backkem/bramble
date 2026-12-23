//! HPKE (RFC 9180) as `spec/delivery.md`, section 4, fixes it, and nothing more: base mode
//! (§5.1.1), single-shot (§6.1), DHKEM(X25519, HKDF-SHA256) (KEM `0x0020`, §7.1), HKDF-SHA256
//! (KDF `0x0001`, §7.2), ChaCha20Poly1305 (AEAD `0x0003`, §7.3), and the KEM's key derivation
//! (§7.1.3). Written here over the curve's Montgomery ladder, the crate's HMAC-SHA256 and
//! RustCrypto's AEAD; no other mode, suite or exporter.
//!
//! Sans-IO: the sealer gives the ephemeral key's input keying material (`ikmE`, RFC 9180 §7.1.3's
//! `DeriveKeyPair`), so a seal is a function of its inputs; the opener's private key is behind
//! [`Agree`], which gives the Diffie-Hellman result for one encapsulated key and nothing else.

use alloc::vec::Vec;

use chacha20poly1305::aead::AeadInOut as _;
use chacha20poly1305::{ChaCha20Poly1305, KeyInit as _};
use curve25519_dalek::montgomery::MontgomeryPoint;

use crate::hook::Agree;
use bramble_sigv4::hmac;

/// The KEM's suite id: `"KEM" ‖ I2OSP(0x0020, 2)` (RFC 9180 §4.1).
const KEM_SUITE: &[u8] = b"KEM\x00\x20";
/// HPKE's suite id: `"HPKE" ‖ kem ‖ kdf ‖ aead` (RFC 9180 §5.1).
const HPKE_SUITE: &[u8] = b"HPKE\x00\x20\x00\x01\x00\x03";
/// A ChaCha20Poly1305 tag's length.
pub(crate) const TAG: usize = 16;

/// Why a seal or an open did not happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failed {
    /// The Diffie-Hellman result is all zeros (RFC 9180 §7.1.4), or the holder refused.
    Agreement,
    /// The ciphertext does not open under the key.
    Open,
}

/// HKDF-Extract (RFC 5869 §2.2), SHA-256.
pub(crate) fn extract(salt: &[u8], ikm: &[&[u8]]) -> [u8; 32] {
    let key: &[u8] = if salt.is_empty() { &[0; 32] } else { salt };
    hmac(key, ikm)
}

/// HKDF-Expand (RFC 5869 §2.3), SHA-256, for at most one block (`L` ≤ 32, all HPKE asks here).
pub(crate) fn expand<const L: usize>(prk: &[u8; 32], info: &[&[u8]]) -> [u8; L] {
    let mut parts: Vec<&[u8]> = info.to_vec();
    parts.push(&[1]);
    let block = hmac(prk, &parts);
    let mut out = [0u8; L];
    for (o, b) in out.iter_mut().zip(block.iter()) {
        *o = *b;
    }
    out
}

/// `LabeledExtract(salt, label, ikm)` (RFC 9180 §4).
fn labeled_extract(suite: &[u8], salt: &[u8], label: &[u8], ikm: &[u8]) -> [u8; 32] {
    extract(salt, &[b"HPKE-v1", suite, label, ikm])
}

/// `LabeledExpand(prk, label, info, L)` (RFC 9180 §4).
fn labeled_expand<const L: usize>(
    suite: &[u8],
    prk: &[u8; 32],
    label: &[u8],
    info: &[u8],
) -> [u8; L] {
    let length = u16::try_from(L).unwrap_or(u16::MAX).to_be_bytes();
    expand(prk, &[&length, b"HPKE-v1", suite, label, info])
}

/// X25519(k, u) (RFC 7748 §5): the scalar clamped, the result's 32 bytes.
pub(crate) fn x25519(k: &[u8; 32], u: &[u8; 32]) -> [u8; 32] {
    MontgomeryPoint(*u).mul_clamped(*k).to_bytes()
}

/// `DeriveKeyPair(ikm)` for DHKEM(X25519, HKDF-SHA256) (RFC 9180 §7.1.3): the private key and
/// its public key.
pub(crate) fn derive_key_pair(ikm: &[u8]) -> ([u8; 32], [u8; 32]) {
    let prk = labeled_extract(KEM_SUITE, b"", b"dkp_prk", ikm);
    let sk: [u8; 32] = labeled_expand(KEM_SUITE, &prk, b"sk", b"");
    let pk = MontgomeryPoint::mul_base_clamped(sk).to_bytes();
    (sk, pk)
}

/// `ExtractAndExpand(dh, enc ‖ pkR)` (RFC 9180 §4.1): the KEM's shared secret.
fn shared_secret(dh: &[u8; 32], enc: &[u8; 32], pk_r: &[u8; 32]) -> [u8; 32] {
    let prk = labeled_extract(KEM_SUITE, b"", b"eae_prk", dh);
    let context = [enc.as_slice(), pk_r.as_slice()].concat();
    labeled_expand(KEM_SUITE, &prk, b"shared_secret", &context)
}

/// The base mode's key schedule (RFC 9180 §5.1): the AEAD key and base nonce, and the secret
/// they came from.
pub(crate) struct Schedule {
    pub(crate) key: [u8; 32],
    pub(crate) base_nonce: [u8; 12],
    #[cfg(test)]
    pub(crate) secret: [u8; 32],
    #[cfg(test)]
    pub(crate) context: Vec<u8>,
}

fn schedule(shared: &[u8; 32], info: &[u8]) -> Schedule {
    let psk_id_hash = labeled_extract(HPKE_SUITE, b"", b"psk_id_hash", b"");
    let info_hash = labeled_extract(HPKE_SUITE, b"", b"info_hash", info);
    let context = [&[0u8][..], &psk_id_hash, &info_hash].concat();
    let secret = labeled_extract(HPKE_SUITE, shared, b"secret", b"");
    Schedule {
        key: labeled_expand(HPKE_SUITE, &secret, b"key", &context),
        base_nonce: labeled_expand(HPKE_SUITE, &secret, b"base_nonce", &context),
        #[cfg(test)]
        secret,
        #[cfg(test)]
        context,
    }
}

/// ChaCha20Poly1305 (RFC 8439) of `pt` under `key` and `nonce`: the ciphertext and its tag.
pub(crate) fn aead_seal(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], pt: &[u8]) -> Vec<u8> {
    let cipher = ChaCha20Poly1305::new(key.into());
    let mut out = pt.to_vec();
    // Fails only for a message past the AEAD's 256 GiB bound, which no caller comes near.
    match cipher.encrypt_inout_detached(nonce.into(), aad, out.as_mut_slice().into()) {
        Ok(tag) => out.extend_from_slice(&tag),
        Err(_) => out.clear(),
    }
    out
}

/// Opens what [`aead_seal`] made.
pub(crate) fn aead_open(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    ct: &[u8],
) -> Result<Vec<u8>, Failed> {
    let split = ct.len().checked_sub(TAG).ok_or(Failed::Open)?;
    let (body, tag) = ct.split_at(split);
    let tag: [u8; TAG] = tag.try_into().map_err(|_| Failed::Open)?;
    let cipher = ChaCha20Poly1305::new(key.into());
    let mut out = body.to_vec();
    cipher
        .decrypt_inout_detached(nonce.into(), aad, out.as_mut_slice().into(), (&tag).into())
        .map_err(|_| Failed::Open)?;
    Ok(out)
}

/// `SealBase(pkR, info, aad, pt)` (RFC 9180 §6.1), the ephemeral key from `ikm_e`: `enc` and the
/// ciphertext.
pub(crate) fn seal_base(
    pk_r: &[u8; 32],
    info: &[u8],
    aad: &[u8],
    pt: &[u8],
    ikm_e: &[u8],
) -> Result<([u8; 32], Vec<u8>), Failed> {
    let (sk_e, enc) = derive_key_pair(ikm_e);
    let dh = x25519(&sk_e, pk_r);
    if dh == [0; 32] {
        return Err(Failed::Agreement);
    }
    let s = schedule(&shared_secret(&dh, &enc, pk_r), info);
    Ok((enc, aead_seal(&s.key, &s.base_nonce, aad, pt)))
}

/// `OpenBase(enc, skR, info, aad, ct)` (RFC 9180 §6.1), `skR` held behind `holder`.
pub(crate) fn open_base(
    enc: &[u8; 32],
    holder: &dyn Agree,
    info: &[u8],
    aad: &[u8],
    ct: &[u8],
) -> Result<Vec<u8>, Failed> {
    let dh = holder.agree(enc).ok_or(Failed::Agreement)?;
    if dh == [0; 32] {
        return Err(Failed::Agreement);
    }
    let s = schedule(&shared_secret(&dh, enc, &holder.public()), info);
    aead_open(&s.key, &s.base_nonce, aad, ct)
}

/// The key schedule a seal to `pk_r` from `ikm_e` runs, for the RFC's vectors.
#[cfg(test)]
pub(crate) fn schedule_of(pk_r: &[u8; 32], info: &[u8], ikm_e: &[u8]) -> ([u8; 32], Schedule) {
    let (sk_e, enc) = derive_key_pair(ikm_e);
    let shared = shared_secret(&x25519(&sk_e, pk_r), &enc, pk_r);
    (shared, schedule(&shared, info))
}

/// `LabeledExpand(secret, "exp", context, 32)`: the exporter secret, for the RFC's vectors.
#[cfg(test)]
pub(crate) fn exporter_secret(s: &Schedule) -> [u8; 32] {
    labeled_expand(HPKE_SUITE, &s.secret, b"exp", &s.context)
}

#[cfg(test)]
mod tests {
    //! RFC 9180's test vector A.2.1 (DHKEM(X25519, HKDF-SHA256), HKDF-SHA256, ChaCha20Poly1305,
    //! base mode), its values taken from the RFC's text as published, not typed.

    use super::*;
    use alloc::vec::Vec;

    struct Held([u8; 32]);

    impl Agree for Held {
        fn public(&self) -> [u8; 32] {
            MontgomeryPoint::mul_base_clamped(self.0).to_bytes()
        }
        fn agree(&self, enc: &[u8; 32]) -> Option<[u8; 32]> {
            Some(x25519(&self.0, enc))
        }
    }

    fn b(text: &str) -> Vec<u8> {
        (0..text.len() / 2)
            .filter_map(|i| text.get(2 * i..2 * i + 2))
            .filter_map(|h| u8::from_str_radix(h, 16).ok())
            .collect()
    }

    fn b32(text: &str) -> [u8; 32] {
        b(text).try_into().unwrap_or([0; 32])
    }

    // RFC 9180, appendix A.2.1, and its first encryption (A.2.1.1, sequence number 0).
    const INFO: &str = "4f6465206f6e2061204772656369616e2055726e";
    const IKME: &str = "909a9b35d3dc4713a5e72a4da274b55d3d3821a37e5d099e74a647db583a904b";
    const PKEM: &str = "1afa08d3dec047a643885163f1180476fa7ddb54c6a8029ea33f95796bf2ac4a";
    const SKEM: &str = "f4ec9b33b792c372c1d2c2063507b684ef925b8c75a42dbcbf57d63ccd381600";
    const IKMR: &str = "1ac01f181fdf9f352797655161c58b75c656a6cc2716dcb66372da835542e1df";
    const PKRM: &str = "4310ee97d88cc1f088a5576c77ab0cf5c3ac797f3d95139c6c84b5429c59662a";
    const SKRM: &str = "8057991eef8f1f1af18f4a9491d16a1ce333f695d4db8e38da75975c4478e0fb";
    const ENC: &str = "1afa08d3dec047a643885163f1180476fa7ddb54c6a8029ea33f95796bf2ac4a";
    const SHARED_SECRET: &str = "0bbe78490412b4bbea4812666f7916932b828bba79942424abb65244930d69a7";
    const KEY_SCHEDULE_CONTEXT: &str = "00431df6cd95e11ff49d7013563baf7f11588c75a6611ee2a4404a49306ae4cfc5b69c5718a60cc5876c358d3f7fc31ddb598503f67be58ea1e798c0bb19eb9796";
    const SECRET: &str = "5b9cd775e64b437a2335cf499361b2e0d5e444d5cb41a8a53336d8fe402282c6";
    const KEY: &str = "ad2744de8e17f4ebba575b3f5f5a8fa1f69c2a07f6e7500bc60ca6e3e3ec1c91";
    const BASE_NONCE: &str = "5c4d98150661b848853b547f";
    const EXPORTER_SECRET: &str =
        "a3b010d4994890e2c6968a36f64470d3c824c8f5029942feb11e7a74b2921922";
    const PT: &str = "4265617574792069732074727574682c20747275746820626561757479";
    const AAD: &str = "436f756e742d30";
    const NONCE: &str = "5c4d98150661b848853b547f";
    const CT: &str = "1c5250d8034ec2b784ba2cfd69dbdb8af406cfe3ff938e131f0def8c8b60b4db21993c62ce81883d2dd1b51a28";

    #[test]
    fn the_rfc_s_vector_a_2_1_derives_both_key_pairs() {
        assert_eq!(derive_key_pair(&b(IKME)), (b32(SKEM), b32(PKEM)));
        assert_eq!(derive_key_pair(&b(IKMR)), (b32(SKRM), b32(PKRM)));
    }

    #[test]
    fn the_rfc_s_vector_a_2_1_schedules_its_keys() {
        let (shared, s) = schedule_of(&b32(PKRM), &b(INFO), &b(IKME));
        assert_eq!(shared, b32(SHARED_SECRET));
        assert_eq!(s.context, b(KEY_SCHEDULE_CONTEXT));
        assert_eq!(s.secret, b32(SECRET));
        assert_eq!(s.key, b32(KEY));
        assert_eq!(s.base_nonce.to_vec(), b(BASE_NONCE));
        assert_eq!(s.base_nonce.to_vec(), b(NONCE));
        assert_eq!(exporter_secret(&s), b32(EXPORTER_SECRET));
    }

    #[test]
    fn the_rfc_s_vector_a_2_1_seals_and_opens_through_the_seam() {
        let sealed = seal_base(&b32(PKRM), &b(INFO), &b(AAD), &b(PT), &b(IKME));
        assert_eq!(sealed, Ok((b32(ENC), b(CT))));
        let holder = Held(b32(SKRM));
        assert_eq!(holder.public(), b32(PKRM));
        let opened = open_base(&b32(ENC), &holder, &b(INFO), &b(AAD), &b(CT));
        assert_eq!(opened, Ok(b(PT)));
    }

    #[test]
    fn a_changed_byte_does_not_open() {
        let holder = Held(b32(SKRM));
        let mut ct = b(CT);
        for i in 0..ct.len() {
            if let Some(c) = ct.get_mut(i) {
                *c ^= 1;
            }
            let opened = open_base(&b32(ENC), &holder, &b(INFO), &b(AAD), &ct);
            assert_eq!(opened, Err(Failed::Open));
            if let Some(c) = ct.get_mut(i) {
                *c ^= 1;
            }
        }
        let other = open_base(&b32(ENC), &holder, b"other info", &b(AAD), &b(CT));
        assert_eq!(other, Err(Failed::Open));
        let other = open_base(&b32(ENC), &Held(b32(SKEM)), &b(INFO), &b(AAD), &b(CT));
        assert_eq!(other, Err(Failed::Open));
    }

    #[test]
    fn an_encapsulated_key_of_small_order_is_refused() {
        // The all-zero point, and RFC 7748's point of order 8: the result is all zeros.
        let holder = Held(b32(SKRM));
        assert_eq!(
            open_base(&[0; 32], &holder, b"", b"", &b(CT)),
            Err(Failed::Agreement)
        );
        let mut eight = [0u8; 32];
        eight[0] = 1;
        assert_eq!(
            open_base(&eight, &holder, b"", b"", &b(CT)),
            Err(Failed::Agreement)
        );
        assert_eq!(
            seal_base(&[0; 32], b"", b"", b"x", &b(IKME)),
            Err(Failed::Agreement)
        );
    }
}
