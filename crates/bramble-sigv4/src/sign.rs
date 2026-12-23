//! Signing a request: the owner's way and an app key's.

use alloc::string::{String, ToString as _};

use bramble_keys::OwnerSecret;
use sha2::{Digest as _, Sha256};

use crate::canon::{Request, canonical_request, hex, hmac, string_to_sign};
use crate::{Error, date};

/// The algorithm of an app's key: Signature Version 4 itself, HMAC-SHA256 with a secret the
/// box that checks it also holds. What every S3 client speaks.
pub const APP_ALGORITHM: &str = "AWS4-HMAC-SHA256";
/// The algorithm of the owner's signature: the same canonical request and string to sign,
/// signed with the owner key (Ed25519) instead of a shared secret. The credential's id is the
/// owner key in hex; the signature is 128 hex digits.
pub const OWNER_ALGORITHM: &str = "BRAMBLE1-ED25519";
/// The region a signer of this crate names in its scope. A box takes any.
pub const REGION: &str = "bramble";
/// The service of the scope: always `s3`.
pub const SERVICE: &str = "s3";
/// The fields every signature here covers, and the only ones a signer of this crate signs.
pub const SIGNED: [&str; 3] = ["host", "x-amz-content-sha256", "x-amz-date"];
/// `x-amz-content-sha256` for a request that does not sign its body (`GET`, `HEAD`,
/// `DELETE` may; a `PUT` may not).
pub const UNSIGNED_PAYLOAD: &str = "UNSIGNED-PAYLOAD";

/// What a signer adds to a request: three header fields.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Signature {
    /// `x-amz-date`.
    pub date: String,
    /// `x-amz-content-sha256`: the body's SHA-256 in hex.
    pub payload: String,
    /// `Authorization`.
    pub authorization: String,
}

impl Signature {
    /// The three fields as `(name, value)`, in the order a request may send them.
    pub fn fields(&self) -> [(&'static str, &str); 3] {
        [
            ("x-amz-date", &self.date),
            ("x-amz-content-sha256", &self.payload),
            ("authorization", &self.authorization),
        ]
    }
}

/// Signs a request as the owner: `method` and `target` as they will be sent, `host` the
/// `Host` field's value, `body` the bytes that follow the head, `now` the signer's clock in ms
/// since the Unix epoch.
pub fn sign_as_owner(
    owner: &OwnerSecret,
    method: &str,
    target: &str,
    host: &str,
    body: &[u8],
    now: u64,
) -> Result<Signature, Error> {
    sign_hash_as_owner(
        owner,
        method,
        target,
        host,
        &Sha256::digest(body).into(),
        now,
    )
}

/// Signs a request as the owner, as [`sign_as_owner`] does, given the SHA-256 of its body
/// instead of the body: for a body sent as it is read, too large to hold (decision 0072).
pub fn sign_hash_as_owner(
    owner: &OwnerSecret,
    method: &str,
    target: &str,
    host: &str,
    body_hash: &[u8; 32],
    now: u64,
) -> Result<Signature, Error> {
    let id = owner.owner_key().to_string();
    sign(
        OWNER_ALGORITHM,
        &id,
        SERVICE,
        method,
        target,
        host,
        body_hash,
        now,
        |text| hex(&owner.sign_request(text)),
    )
}

/// Signs a request with an app's key (`id`, `secret`), as Signature Version 4 signs it: what an
/// S3 client would send.
pub fn sign_with_key(
    id: &str,
    secret: &str,
    method: &str,
    target: &str,
    host: &str,
    body: &[u8],
    now: u64,
) -> Result<Signature, Error> {
    let body_hash = Sha256::digest(body).into();
    sign_hash_with_key(id, secret, method, target, host, &body_hash, now)
}

/// Signs a request with an app's key, as [`sign_with_key`] does, given the SHA-256 of its body
/// instead of the body (decision 0072).
pub fn sign_hash_with_key(
    id: &str,
    secret: &str,
    method: &str,
    target: &str,
    host: &str,
    body_hash: &[u8; 32],
    now: u64,
) -> Result<Signature, Error> {
    sign(
        APP_ALGORITHM,
        id,
        SERVICE,
        method,
        target,
        host,
        body_hash,
        now,
        |text| {
            let date = date::format(now);
            hex(&hmac_v4(
                secret,
                date.get(..8).unwrap_or_default(),
                REGION,
                SERVICE,
                text,
            ))
        },
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "the crate's; the two signers above name them"
)]
fn sign(
    algorithm: &str,
    id: &str,
    service: &str,
    method: &str,
    target: &str,
    host: &str,
    body_hash: &[u8; 32],
    now: u64,
    signature: impl FnOnce(&[u8]) -> String,
) -> Result<Signature, Error> {
    let date = date::format(now);
    let payload = hex(body_hash);
    let fields: [(&str, &[u8]); 3] = [
        ("host", host.as_bytes()),
        ("x-amz-content-sha256", payload.as_bytes()),
        ("x-amz-date", date.as_bytes()),
    ];
    let request = Request {
        method,
        target,
        fields: &fields,
    };
    let canonical = canonical_request(&request, &SIGNED, payload.as_bytes())?;
    let day = date.get(..8).unwrap_or_default();
    let scope = [day, REGION, service, "aws4_request"].join("/");
    let text = string_to_sign(algorithm, &date, &scope, &canonical);
    let authorization = [
        algorithm,
        " Credential=",
        id,
        "/",
        &scope,
        ", SignedHeaders=",
        &SIGNED.join(";"),
        ", Signature=",
        &signature(&text),
    ]
    .concat();
    Ok(Signature {
        date,
        payload,
        authorization,
    })
}

/// Signature Version 4's signature over `text` (a string to sign): the signing key derived from
/// the secret, the day (`YYYYMMDD`), the region and the service of the credential's scope, then
/// HMAC-SHA256.
pub fn hmac_v4(secret: &str, day: &str, region: &str, service: &str, text: &[u8]) -> [u8; 32] {
    let k = hmac(&[b"AWS4", secret.as_bytes()].concat(), &[day.as_bytes()]);
    let k = hmac(&k, &[region.as_bytes()]);
    let k = hmac(&k, &[service.as_bytes()]);
    let k = hmac(&k, &[b"aws4_request"]);
    hmac(&k, &[text])
}
