//! A box's federation key: ES256 from 32 bytes, its JWK, its key id, and the assertion it signs.

use alloc::format;
use alloc::string::String;
use core::fmt;

use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use sha2::{Digest, Sha256};

use crate::{b64, json};

/// Why a key or an assertion was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeyError {
    /// The 32 bytes are zero or not below the curve's order: draw them again.
    NotAScalar,
    /// A claim that cannot be written as it is (empty, or not printable ASCII without `"`, `\`).
    Claim(&'static str),
    /// `exp` is not after `iat`.
    Times,
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeyError::NotAScalar => f.write_str("not a P-256 private key: draw 32 bytes again"),
            KeyError::Claim(name) => write!(f, "{name}: printable ASCII, no quote or backslash"),
            KeyError::Times => f.write_str("exp must be after iat"),
        }
    }
}

/// An ES256 signing key. Its private bytes never leave it but by [`Key::to_bytes`], for the one
/// file that keeps it.
pub struct Key {
    signing: SigningKey,
    x: String,
    y: String,
    kid: String,
}

/// What an assertion says, as the provider's documentation names the claims. Times are seconds
/// of the wall clock since 1970.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claims<'a> {
    /// `iss`: the issuer, byte for byte as registered.
    pub iss: &'a str,
    /// `sub`: this box, as the federation rule's subject prefix expects.
    pub sub: &'a str,
    /// `aud`: the provider's audience.
    pub aud: &'a str,
    /// `iat`: when it was made.
    pub iat: u64,
    /// `exp`: when it stops being good.
    pub exp: u64,
    /// The 16 random bytes of its `jti`, so that it is good once.
    pub jti: [u8; 16],
}

impl Key {
    /// The key whose private scalar is `bytes` (big-endian), or [`KeyError::NotAScalar`] for the
    /// one draw in about 2^32 that is not one.
    pub fn from_bytes(bytes: &[u8; 32]) -> Result<Key, KeyError> {
        let signing = SigningKey::from_slice(bytes).map_err(|_| KeyError::NotAScalar)?;
        let point = signing.verifying_key().to_sec1_point(false);
        let raw = point.as_bytes();
        let (x, y) = match (raw.get(1..33), raw.get(33..65)) {
            (Some(x), Some(y)) => (b64::encode(x), b64::encode(y)),
            _ => return Err(KeyError::NotAScalar),
        };
        // RFC 7638: the required members, in lexicographic order, no white space.
        let thumbprint_input = format!(r#"{{"crv":"P-256","kty":"EC","x":"{x}","y":"{y}"}}"#);
        let kid = b64::encode(&Sha256::digest(thumbprint_input.as_bytes()));
        Ok(Key { signing, x, y, kid })
    }

    /// The private scalar's 32 bytes.
    pub fn to_bytes(&self) -> [u8; 32] {
        self.signing.to_bytes().into()
    }

    /// The key id: the RFC 7638 thumbprint of the public key, base64url of SHA-256.
    pub fn kid(&self) -> &str {
        &self.kid
    }

    /// The public key as one JWK, members in lexicographic order, for the issuer's inline `keys`.
    pub fn jwk(&self) -> String {
        format!(
            r#"{{"alg":"ES256","crv":"P-256","kid":"{}","kty":"EC","use":"sig","x":"{}","y":"{}"}}"#,
            self.kid, self.x, self.y
        )
    }

    /// The compact JWS of `claims`: header `{"alg":"ES256","kid":…,"typ":"JWT"}`, the claims in
    /// the order `iss sub aud iat exp jti`, and the signature as `r || s` (RFC 7518, 3.4), its
    /// nonce from RFC 6979: the same inputs give the same bytes.
    pub fn assertion(&self, claims: &Claims<'_>) -> Result<String, KeyError> {
        for (name, value) in [
            ("iss", claims.iss),
            ("sub", claims.sub),
            ("aud", claims.aud),
        ] {
            if value.is_empty() || !json::plain(value) {
                return Err(KeyError::Claim(name));
            }
        }
        if claims.exp <= claims.iat {
            return Err(KeyError::Times);
        }
        let header = format!(r#"{{"alg":"ES256","kid":"{}","typ":"JWT"}}"#, self.kid);
        let body = format!(
            r#"{{"iss":"{}","sub":"{}","aud":"{}","iat":{},"exp":{},"jti":"{}"}}"#,
            claims.iss,
            claims.sub,
            claims.aud,
            claims.iat,
            claims.exp,
            b64::encode(&claims.jti)
        );
        let mut jws = b64::encode(header.as_bytes());
        jws.push('.');
        jws.push_str(&b64::encode(body.as_bytes()));
        let signature: Signature = self.signing.sign(jws.as_bytes());
        jws.push('.');
        jws.push_str(&b64::encode(&signature.to_bytes()));
        Ok(jws)
    }
}

/// The `keys` array of an issuer's inline JWKS: the JWK of each key, in the order given, no white
/// space; what the owner pastes into the provider's Console for the mesh's issuer.
pub fn jwks(keys: &[&Key]) -> String {
    let mut out = String::from("[");
    for (i, key) in keys.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&key.jwk());
    }
    out.push(']');
    out
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never the private bytes.
        f.debug_struct("Key").field("kid", &self.kid).finish()
    }
}
