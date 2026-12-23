//! Finding who signed a request in S3's shape: the owner, or the holder of an app's key.
//!
//! The signing is `bramble-sigv4`'s; this is the checking, and every refusal's words.

use alloc::string::{String, ToString as _};
use alloc::vec::Vec;

use bramble_keys::OwnerKey;
use bramble_sigv4::{
    APP_ALGORITHM, OWNER_ALGORITHM, Request, SERVICE, SIGNED, UNSIGNED_PAYLOAD, canonical_request,
    date, hmac_v4, string_to_sign, unhex,
};

use crate::Refusal;

/// How far a request's `x-amz-date` may be from the box's clock, either way, in ms: 15
/// minutes, as S3 allows.
pub const SKEW: u64 = 15 * 60 * 1_000;

/// Who signed a request.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Signer {
    /// The mesh's owner, by the owner key its seed names.
    Owner,
    /// The holder of an app's key, by the key's id.
    Key(String),
}

/// The parts of an `Authorization` field.
pub(crate) struct Authorization<'a> {
    pub(crate) algorithm: &'a str,
    pub(crate) id: &'a str,
    pub(crate) day: &'a str,
    pub(crate) region: &'a str,
    pub(crate) service: &'a str,
    pub(crate) signed: Vec<&'a str>,
    pub(crate) signature: &'a str,
}

/// Reads `<algorithm> Credential=<id>/<day>/<region>/<service>/aws4_request,
/// SignedHeaders=<a;b>, Signature=<hex>`, the three in any order, each once.
pub(crate) fn authorization(value: &[u8]) -> Result<Authorization<'_>, Refusal> {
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
    let at = date::parse(date).ok_or(Refusal::NoDate)?;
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
    let expected = hmac_v4(secret, auth.day, auth.region, SERVICE, &text);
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
pub(crate) fn equal(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
