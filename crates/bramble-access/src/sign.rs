//! Signing a request, and finding who signed one.

use alloc::string::{String, ToString as _};
use alloc::vec::Vec;

use bramble_membership::{OwnerKey, OwnerSecret};
use sha2::{Digest as _, Sha256};

use crate::canon::{Request, canonical_request, hex, hmac, string_to_sign, unhex};
use crate::{Refusal, time};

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
/// How far a request's `x-amz-date` may be from the box's clock, either way, in ms: 15
/// minutes, as S3 allows.
pub const SKEW: u64 = 15 * 60 * 1_000;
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

/// Who signed a request.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Signer {
    /// The mesh's owner, by the owner key its seed names.
    Owner,
    /// The holder of an app's key, by the key's id.
    Key(String),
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
) -> Result<Signature, Refusal> {
    let id = owner.owner_key().to_string();
    sign(
        OWNER_ALGORITHM,
        &id,
        method,
        target,
        host,
        body,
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
) -> Result<Signature, Refusal> {
    sign(APP_ALGORITHM, id, method, target, host, body, now, |text| {
        let date = time::format(now);
        hex(&hmac_v4(
            secret,
            date.get(..8).unwrap_or_default(),
            REGION,
            text,
        ))
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "private; the two signers above name them"
)]
fn sign(
    algorithm: &str,
    id: &str,
    method: &str,
    target: &str,
    host: &str,
    body: &[u8],
    now: u64,
    signature: impl FnOnce(&[u8]) -> String,
) -> Result<Signature, Refusal> {
    let date = time::format(now);
    let payload = hex(&Sha256::digest(body));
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
    let scope = [day, REGION, SERVICE, "aws4_request"].join("/");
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

/// Signature Version 4's signature over `text`: the signing key derived from the secret, the
/// day, the region and the service, then HMAC-SHA256.
fn hmac_v4(secret: &str, day: &str, region: &str, text: &[u8]) -> [u8; 32] {
    let k = hmac(&[b"AWS4", secret.as_bytes()].concat(), &[day.as_bytes()]);
    let k = hmac(&k, &[region.as_bytes()]);
    let k = hmac(&k, &[SERVICE.as_bytes()]);
    let k = hmac(&k, &[b"aws4_request"]);
    hmac(&k, &[text])
}

/// The parts of an `Authorization` field.
struct Authorization<'a> {
    algorithm: &'a str,
    id: &'a str,
    day: &'a str,
    region: &'a str,
    service: &'a str,
    signed: Vec<&'a str>,
    signature: &'a str,
}

/// Reads `<algorithm> Credential=<id>/<day>/<region>/<service>/aws4_request,
/// SignedHeaders=<a;b>, Signature=<hex>`, the three in any order, each once.
fn authorization(value: &[u8]) -> Result<Authorization<'_>, Refusal> {
    let bad = Refusal::Malformed;
    let value = core::str::from_utf8(value).map_err(|_| bad("not text"))?;
    let (algorithm, rest) = value
        .split_once(' ')
        .ok_or(bad("no credential after the algorithm"))?;
    let (mut credential, mut signed, mut signature) = (None, None, None);
    for part in rest.split(',') {
        let (name, v) = part
            .trim_start_matches(' ')
            .split_once('=')
            .ok_or(bad("a part without `=`"))?;
        let slot = match name {
            "Credential" => &mut credential,
            "SignedHeaders" => &mut signed,
            "Signature" => &mut signature,
            _ => return Err(bad("an unknown part")),
        };
        if slot.replace(v).is_some() {
            return Err(bad("a part given twice"));
        }
    }
    let credential = credential.ok_or(bad("no Credential"))?;
    let signed = signed.ok_or(bad("no SignedHeaders"))?;
    let signature = signature.ok_or(bad("no Signature"))?;
    let mut scope = credential.split('/');
    let (Some(id), Some(day), Some(region), Some(service), Some("aws4_request"), None) = (
        scope.next(),
        scope.next(),
        scope.next(),
        scope.next(),
        scope.next(),
        scope.next(),
    ) else {
        return Err(bad(
            "the credential is not id/day/region/service/aws4_request",
        ));
    };
    if [id, day, region, service].iter().any(|p| p.is_empty()) {
        return Err(bad("an empty part of the credential"));
    }
    let signed: Vec<&str> = signed.split(';').collect();
    let ascending = signed.windows(2).all(|w| matches!(w, [a, b] if a < b));
    let lower = signed.iter().all(|n| {
        !n.is_empty()
            && n.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    });
    if !ascending || !lower {
        return Err(bad(
            "SignedHeaders is not lower case names, ascending, each once",
        ));
    }
    Ok(Authorization {
        algorithm,
        id,
        day,
        region,
        service,
        signed,
        signature,
    })
}

/// Who signed `request`, checked against the box's clock `now` (ms since the Unix epoch):
/// `None` if it carries no signature, the [`Signer`] if its signature holds, a [`Refusal`]
/// otherwise.
///
/// `owner` is the owner key the mesh's seed names, if it names one; `secret` gives an app key's
/// secret by its id, for the keys this box issued. A signature holds only if it covers `host`,
/// `x-amz-date` and `x-amz-content-sha256`, its date is within [`SKEW`] of `now`, and, on a
/// `PUT`, it signs the body's hash (the caller checks the body against that hash once it has
/// read it). Never panics, whatever the request holds.
pub fn signer<'k>(
    request: &Request<'_>,
    now: u64,
    owner: Option<&OwnerKey>,
    secret: impl Fn(&str) -> Option<&'k str>,
) -> Result<Option<Signer>, Refusal> {
    if canon_has_presigned(request.query()) {
        return Err(Refusal::Presigned);
    }
    let Some(value) = request.one("authorization")? else {
        return Ok(None);
    };
    let auth = authorization(value)?;
    if auth.algorithm != OWNER_ALGORITHM && auth.algorithm != APP_ALGORITHM {
        return Err(Refusal::Malformed(
            "an algorithm other than the two this box takes",
        ));
    }
    if auth.service != SERVICE {
        return Err(Refusal::Malformed("a service other than s3"));
    }
    if SIGNED.iter().any(|n| !auth.signed.contains(n)) {
        return Err(Refusal::Malformed(
            "the signature must cover host, x-amz-content-sha256 and x-amz-date",
        ));
    }
    let date = request.one("x-amz-date")?.ok_or(Refusal::NoDate)?;
    let at = time::parse(date).ok_or(Refusal::NoDate)?;
    if date.get(..8) != Some(auth.day.as_bytes()) {
        return Err(Refusal::Malformed(
            "the credential's day is not x-amz-date's",
        ));
    }
    if at.saturating_mul(1_000).abs_diff(now) > SKEW {
        return Err(Refusal::Skewed);
    }
    let payload = request
        .one("x-amz-content-sha256")?
        .ok_or(Refusal::Malformed("no x-amz-content-sha256"))?;
    let hashed = unhex::<32>(payload).is_some();
    if !hashed && payload != UNSIGNED_PAYLOAD.as_bytes() {
        return Err(Refusal::Malformed(
            "x-amz-content-sha256 is neither a SHA-256 in hex nor UNSIGNED-PAYLOAD",
        ));
    }
    if !hashed && request.method == "PUT" {
        return Err(Refusal::UnsignedBody);
    }
    let canonical = canonical_request(request, &auth.signed, payload)?;
    let scope = [auth.day, auth.region, auth.service, "aws4_request"].join("/");
    // `date` was parsed as `x-amz-date`'s sixteen ASCII bytes.
    let date = core::str::from_utf8(date).map_err(|_| Refusal::NoDate)?;
    let text = string_to_sign(auth.algorithm, date, &scope, &canonical);
    if auth.algorithm == OWNER_ALGORITHM {
        let owner = owner.ok_or(Refusal::UnknownKey)?;
        if auth.id != owner.to_string() {
            return Err(Refusal::UnknownKey);
        }
        let signature = unhex::<64>(auth.signature.as_bytes()).ok_or(Refusal::BadSignature)?;
        owner
            .verify_request(&text, &signature)
            .map_err(|_| Refusal::BadSignature)?;
        return Ok(Some(Signer::Owner));
    }
    let secret = secret(auth.id).ok_or(Refusal::UnknownKey)?;
    let expected = hmac_v4(secret, auth.day, auth.region, &text);
    let given = unhex::<32>(auth.signature.as_bytes()).ok_or(Refusal::BadSignature)?;
    if !equal(&expected, &given) {
        return Err(Refusal::BadSignature);
    }
    Ok(Some(Signer::Key(auth.id.to_string())))
}

/// A presigned URL's parameters (signature in the query), which this box does not take.
fn canon_has_presigned(query: &str) -> bool {
    query.split('&').any(|p| {
        let name = p.split_once('=').map_or(p, |(n, _)| n);
        name.eq_ignore_ascii_case("X-Amz-Signature") || name.eq_ignore_ascii_case("X-Amz-Algorithm")
    })
}

/// Compares two MACs in time that does not depend on where they differ.
fn equal(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
