//! The verifiers of the adapters' evidence (`spec/adapters.md`): what arrived, as a point handed
//! it on, to who asks, or the reason it is refused. Nothing here is a point's: a point finds the
//! bytes and the core reads them.
//!
//! | Adapter | Evidence | What it proves |
//! |---|---|---|
//! | `sigv4` (1) | `[1, method, target, fields, scheme]` | the owner or a user's key (`BRAMBLE1-ED25519`), or an instance this core started (`AWS4-HMAC-SHA256`) |
//! | `http-sig` (2) | `[2, method, target_uri, fields]` | a key bound to a principal, or an instance another member's statement names |
//! | `link-proof` (3) | `[3, own_hello, peer_hello, peer_proof]` | a member node, or anyone on a link |
//! | `bearer` (4) | `[4, token, tls]` | nothing before rung W9 |
//! | `mesh-link` (5), `url-grant` (6) | reserved | refused as unreadable |
//!
//! A credential that does not check is refused with its own reason and never stands for nobody;
//! evidence that claims nothing (no `Authorization`, no signature) is nobody.

use alloc::borrow::ToOwned as _;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::net::{IpAddr, Ipv4Addr};

use sha2::{Digest as _, Sha256};

use crate::access::Addresses;
use crate::cbor::Dec;
use crate::hook::{Adapter, Evidence, Millis, Point, Why};
use crate::model::{PrincipalKind, PrincipalRef, RecordId};
use crate::record::{RecordKind, open, valid_key, verify};
use crate::sign::SKEW;
use crate::view::{NoCredential, View, node_id};
use bramble_sigv4::{APP_ALGORITHM, OWNER_ALGORITHM, SIGNED, UNSIGNED_PAYLOAD};
use bramble_sigv4::{Request, canonical_request, string_to_sign, unhex};

/// The most fields a request's evidence holds (`spec/adapters.md`, section 1).
pub(crate) const MAX_FIELDS: usize = 32;
/// How long after `created` an `http-sig` signature may say it `expires`, in seconds.
pub(crate) const HTTP_SIG_LIFE: u64 = 300;
/// The profile's tag in `Signature-Input` (RFC 9421 §2.3).
pub(crate) const HTTP_SIG_TAG: &str = "bramble-access-v1";
/// The domain of an owner's (and a user's) signed request.
const OWNER_REQUEST: &[u8] = b"bramble-membership owner request\0";
/// The domain of a link proof.
const LINK_PROOF: &[u8] = b"bramble-membership link proof\0";

/// Who evidence proves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Proved {
    /// Nobody: no credential arrived.
    Nobody,
    /// A principal, by one of its keys (or a node by its link).
    Principal(PrincipalRef),
    /// An instance this core started, by the credential it made (its name).
    Instance(String),
    /// An instance of another box, by the statement its node signed: its service, its name.
    Stated(PrincipalRef, String),
}

/// What a verifier found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Verified {
    pub(crate) proved: Proved,
    /// To be taken once: the hash remembered, until when, and the second it is dated.
    pub(crate) once: Option<([u8; 32], Millis, u64)>,
    /// The body the point must hold the request to.
    pub(crate) content_sha256: Option<[u8; 32]>,
    /// The delegation the request names (`bramble-under`), covered by its signature.
    pub(crate) under: Option<RecordId>,
    /// When what says who asks ends: the key's binding, or the instance statement.
    pub(crate) ends: Option<Millis>,
}

impl Verified {
    fn nobody() -> Verified {
        Verified {
            proved: Proved::Nobody,
            once: None,
            content_sha256: None,
            under: None,
            ends: None,
        }
    }
}

/// A credential refused: why, and the core's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Bad {
    pub(crate) why: Why,
    pub(crate) words: String,
}

fn bad(why: Why, words: &str) -> Bad {
    Bad {
        why,
        words: words.to_owned(),
    }
}

fn malformed(words: &str) -> Bad {
    bad(Why::Malformed, words)
}

/// What the verifiers read besides the evidence.
pub(crate) struct Checking<'a> {
    pub(crate) view: &'a View,
    pub(crate) now: Millis,
    pub(crate) point: Point,
    /// This box's node key.
    pub(crate) node: [u8; 32],
    pub(crate) addresses: &'a Addresses,
    /// An instance credential's secret, by its id, for the instances this core started.
    pub(crate) secret: &'a dyn Fn(&str) -> Option<String>,
}

/// Reads one evidence.
pub(crate) fn verify_evidence(e: &Evidence<'_>, c: &Checking<'_>) -> Result<Verified, Bad> {
    let mut d = Dec::new(e.bytes);
    let n = d
        .array()
        .map_err(|_| malformed("the evidence is not an array of the profile"))?;
    let first = d
        .uint()
        .map_err(|_| malformed("the evidence does not begin with its adapter"))?;
    let named = match first {
        1 => Some(Adapter::Sigv4),
        2 => Some(Adapter::HttpSig),
        3 => Some(Adapter::LinkProof),
        4 => Some(Adapter::Bearer),
        5 => Some(Adapter::MeshLink),
        _ => None,
    };
    if first == 6 {
        return Err(malformed(
            "url-grant evidence is reserved, and no box takes it (spec/later.md, section 6.2)",
        ));
    }
    if named != Some(e.adapter) {
        return Err(malformed(
            "the evidence names another adapter than the point said",
        ));
    }
    let v = match e.adapter {
        Adapter::Sigv4 => sigv4(&mut d, n, c)?,
        Adapter::HttpSig => http_sig(&mut d, n, c)?,
        Adapter::LinkProof => link_proof(&mut d, n, c)?,
        Adapter::Bearer => return bearer(&mut d, n),
        _ => {
            return Err(malformed(
                "mesh-link evidence is rung H1's, and no box takes it yet",
            ));
        }
    };
    d.end();
    d.finish()
        .map_err(|_| malformed("bytes follow the evidence"))?;
    Ok(v)
}

/// A request's method, target and fields, names in lower case.
struct Head<'a> {
    method: &'a str,
    target: &'a str,
    names: Vec<String>,
    values: Vec<&'a [u8]>,
}

impl<'a> Head<'a> {
    fn read(d: &mut Dec<'a>) -> Result<Head<'a>, Bad> {
        let unreadable = |_| malformed("the request's head cannot be read");
        let method = core::str::from_utf8(d.bytes().map_err(unreadable)?)
            .map_err(|_| malformed("the method is not text"))?;
        let target = core::str::from_utf8(d.bytes().map_err(unreadable)?)
            .map_err(|_| malformed("the target is not text"))?;
        let n = d.array().map_err(unreadable)?;
        if n > MAX_FIELDS {
            return Err(malformed("more fields than a request may carry (32)"));
        }
        let (mut names, mut values) = (Vec::new(), Vec::new());
        for _ in 0..n {
            if d.array().map_err(unreadable)? != 2 {
                return Err(malformed("a field is not a name and a value"));
            }
            let name = d.bytes().map_err(unreadable)?;
            let value = d.bytes().map_err(unreadable)?;
            d.end();
            let token = !name.is_empty()
                && name
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(b));
            if !token {
                return Err(malformed("a field's name is not a token"));
            }
            let lower: String = name
                .iter()
                .map(|b| char::from(b.to_ascii_lowercase()))
                .collect();
            names.push(lower);
            values.push(value);
        }
        d.end();
        Ok(Head {
            method,
            target,
            names,
            values,
        })
    }

    fn fields(&self) -> Vec<(&str, &'a [u8])> {
        self.names
            .iter()
            .map(String::as_str)
            .zip(self.values.iter().copied())
            .collect()
    }

    /// The one value of `name`, `None` if there is none; two are unreadable.
    fn one(&self, name: &str) -> Result<Option<&'a [u8]>, Bad> {
        let mut found = self
            .names
            .iter()
            .zip(&self.values)
            .filter(|(n, _)| n.as_str() == name)
            .map(|(_, v)| *v);
        let first = found.next();
        if found.next().is_some() {
            return Err(malformed(&format!("the field {name} is sent twice")));
        }
        Ok(first)
    }
}

/// Whether `host` (a `Host` field, or a URI's authority) is an address that is none of the box's.
fn foreign_address(host: &str, addresses: &Addresses) -> bool {
    let ip: Option<IpAddr> = if let Some(rest) = host.strip_prefix('[') {
        rest.split_once(']').and_then(|(a, _)| a.parse().ok())
    } else if let Ok(ip) = host.parse::<IpAddr>() {
        Some(ip)
    } else {
        host.rsplit_once(':')
            .and_then(|(a, _)| a.parse::<Ipv4Addr>().ok())
            .map(IpAddr::V4)
    };
    ip.is_some_and(|ip| !addresses.holds(&ip))
}

/// The service a point's `sigv4` signatures are for (`spec/adapters.md`, section 1, rule 3).
fn service_of(point: Point) -> Option<&'static str> {
    match point {
        Point::Store | Point::Apply | Point::ImagePut | Point::OutSide => Some("s3"),
        Point::AppObjects => Some("bramble-access"),
        _ => None,
    }
}

/// Whether a `sigv4` request is taken once (rule 7).
fn sigv4_once(point: Point, method: &str, path: &str) -> bool {
    matches!(method, "PUT" | "DELETE")
        || (point == Point::Apply && !matches!(method, "GET" | "HEAD"))
        || (point == Point::AppObjects && matches!(path, "/_access/delegate" | "/_access/connect"))
}

/// The record id a `bramble-under` field names: 64 lower-case hex digits.
fn under_of(value: &[u8]) -> Result<RecordId, Bad> {
    let lower = value
        .iter()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b));
    match unhex::<32>(value) {
        Some(id) if lower => Ok(RecordId(id)),
        _ => Err(malformed(
            "bramble-under is not a record id in lower-case hex",
        )),
    }
}

/// The principal whose credential `key` is at the ask's time, and when that ends.
fn key_of(c: &Checking<'_>, key: &[u8; 32]) -> Result<(PrincipalRef, Option<Millis>), Bad> {
    match c.view.credential(key, c.now) {
        Ok(of) => Ok((c.view.principal(of.principal), of.ends())),
        Err(NoCredential::Unknown) => Err(bad(
            Why::UnknownKey,
            "the key is not a credential this mesh's records bind",
        )),
        Err(NoCredential::Ended) => Err(bad(
            Why::Clock,
            "the key's credential has ended: its binding stated until when it counts",
        )),
    }
}

fn sigv4(d: &mut Dec<'_>, n: usize, c: &Checking<'_>) -> Result<Verified, Bad> {
    if n != 5 {
        return Err(malformed("sigv4 evidence has five elements"));
    }
    let head = Head::read(d)?;
    let scheme = d
        .text()
        .map_err(|_| malformed("the scheme cannot be read"))?;
    if !matches!(scheme, "http" | "https") {
        return Err(malformed("the scheme is neither http nor https"));
    }
    let fields = head.fields();
    let request = Request {
        method: head.method,
        target: head.target,
        fields: &fields,
    };
    let presigned = request.query().split('&').any(|p| {
        let name = p.split_once('=').map_or(p, |(n, _)| n);
        name.eq_ignore_ascii_case("X-Amz-Signature") || name.eq_ignore_ascii_case("X-Amz-Algorithm")
    });
    if presigned {
        return Err(malformed(
            "a signature in the query (a presigned URL), which this box does not take",
        ));
    }
    let Some(value) = head.one("authorization")? else {
        return Ok(Verified::nobody());
    };
    let date = head
        .one("x-amz-date")?
        .ok_or(malformed("a signed request needs x-amz-date"))?;
    let payload = head
        .one("x-amz-content-sha256")?
        .ok_or(malformed("a signed request needs x-amz-content-sha256"))?;
    let auth = crate::sign::authorization(value).map_err(|r| match r {
        crate::Refusal::Malformed(why) => {
            malformed(&format!("the signature cannot be read: {why}"))
        }
        _ => malformed("the signature cannot be read"),
    })?;
    if auth.algorithm != OWNER_ALGORITHM && auth.algorithm != APP_ALGORITHM {
        return Err(malformed("an algorithm other than the two this box takes"));
    }
    let service = service_of(c.point).ok_or(malformed(
        "this point does not take a request signed as Signature Version 4",
    ))?;
    if auth.service != service {
        return Err(bad(
            Why::Signature,
            &format!(
                "the signature is for the service {}, not {service}",
                auth.service
            ),
        ));
    }
    if SIGNED.iter().any(|n| !auth.signed.contains(n)) {
        return Err(malformed(
            "the signature must cover host, x-amz-content-sha256 and x-amz-date",
        ));
    }
    if date.get(..8) != Some(auth.day.as_bytes()) {
        return Err(malformed("the credential's day is not x-amz-date's"));
    }
    let at =
        bramble_sigv4::date::parse(date).ok_or(malformed("x-amz-date is not YYYYMMDDTHHMMSSZ"))?;
    if at.saturating_mul(1_000).abs_diff(c.now) > SKEW {
        return Err(bad(
            Why::Clock,
            "x-amz-date is more than 15 minutes from the box's clock",
        ));
    }
    let host = head
        .one("host")?
        .and_then(|h| core::str::from_utf8(h).ok())
        .ok_or(malformed("a signed request needs a Host field of text"))?;
    if foreign_address(host, c.addresses) {
        return Err(bad(
            Why::Signature,
            "the request is signed for an address that is not this box's",
        ));
    }
    let hashed = unhex::<32>(payload);
    if hashed.is_none() && payload != UNSIGNED_PAYLOAD.as_bytes() {
        return Err(malformed(
            "x-amz-content-sha256 is neither a SHA-256 in hex nor UNSIGNED-PAYLOAD",
        ));
    }
    if hashed.is_none() && head.method == "PUT" {
        return Err(malformed("a PUT must sign its body's SHA-256"));
    }
    let under = match head.one("bramble-under")? {
        None => None,
        Some(_) if !auth.signed.contains(&"bramble-under") => {
            return Err(malformed("bramble-under is sent but not signed"));
        }
        Some(v) => Some(under_of(v)?),
    };
    let canonical = canonical_request(&request, &auth.signed, payload)
        .map_err(|_| malformed("what the signature covers cannot be read"))?;
    let scope = [auth.day, auth.region, auth.service, "aws4_request"].join("/");
    let date_text = core::str::from_utf8(date).map_err(|_| malformed("x-amz-date is not text"))?;
    let text = string_to_sign(auth.algorithm, date_text, &scope, &canonical);
    let mut ends = None;
    let proved = if auth.algorithm == OWNER_ALGORITHM {
        let lower = auth
            .id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        let key = unhex::<32>(auth.id.as_bytes())
            .filter(|_| lower)
            .ok_or(bad(Why::UnknownKey, "the key is no key in lower-case hex"))?;
        let (who, end) = key_of(c, &key)?;
        ends = end;
        let user = who.id == c.view.owner
            || c.view
                .principals
                .get(&who.id)
                .is_some_and(|e| e.kind == PrincipalKind::User);
        if !user {
            return Err(bad(
                Why::UnknownKey,
                "the key is not a user's: only the owner and users sign this way",
            ));
        }
        let signature = unhex::<64>(auth.signature.as_bytes())
            .ok_or(bad(Why::Signature, "the signature is not 128 hex digits"))?;
        let message = [OWNER_REQUEST, &text].concat();
        if !verify(&key, &message, &signature) {
            return Err(bad(
                Why::Signature,
                "the signature does not hold for this request",
            ));
        }
        Proved::Principal(who)
    } else {
        let secret = (c.secret)(auth.id).ok_or(bad(
            Why::UnknownKey,
            "the key is no instance's this box started and runs",
        ))?;
        let expected = bramble_sigv4::hmac_v4(&secret, auth.day, auth.region, auth.service, &text);
        let given = unhex::<32>(auth.signature.as_bytes())
            .ok_or(bad(Why::Signature, "the signature is not 64 hex digits"))?;
        if !crate::sign::equal(&expected, &given) {
            return Err(bad(
                Why::Signature,
                "the signature does not hold for this request",
            ));
        }
        Proved::Instance(auth.id.to_owned())
    };
    let once = sigv4_once(c.point, head.method, request.path()).then(|| {
        let hash: [u8; 32] = Sha256::digest(value).into();
        (hash, at.saturating_mul(1_000).saturating_add(SKEW), at)
    });
    Ok(Verified {
        proved,
        once,
        content_sha256: hashed,
        under,
        ends,
    })
}

/// `Signature-Input`'s parameters, as the profile has them.
struct Params<'a> {
    under: bool,
    created: u64,
    expires: u64,
    nonce: &'a str,
    keyid: &'a str,
}

/// The one spelling of a `Signature-Input` value (`spec/adapters.md`, section 2).
fn signature_input(p: &Params<'_>) -> String {
    let under = if p.under { " \"bramble-under\"" } else { "" };
    format!(
        "bramble=(\"@method\" \"@target-uri\" \"content-digest\"{under});created={};expires={};nonce=\"{}\";keyid=\"{}\";alg=\"ed25519\";tag=\"{HTTP_SIG_TAG}\"",
        p.created, p.expires, p.nonce, p.keyid
    )
}

/// A quoted string's inside.
fn unquote(v: &str) -> Option<&str> {
    v.strip_prefix('"').and_then(|v| v.strip_suffix('"'))
}

/// Reads a `Signature-Input` value, and refuses any but its one spelling.
fn params(value: &str) -> Result<Params<'_>, Bad> {
    let bad_input = || {
        malformed(
            "Signature-Input is not the profile's: one signature `bramble` over @method, @target-uri and content-digest",
        )
    };
    let rest = value.strip_prefix("bramble=(").ok_or_else(bad_input)?;
    let (components, rest) = rest.split_once(')').ok_or_else(bad_input)?;
    let under = match components {
        "\"@method\" \"@target-uri\" \"content-digest\"" => false,
        "\"@method\" \"@target-uri\" \"content-digest\" \"bramble-under\"" => true,
        _ => return Err(bad_input()),
    };
    let rest = rest.strip_prefix(';').ok_or_else(bad_input)?;
    let mut parts = rest.split(';');
    let mut next = |name: &str| -> Result<&str, Bad> {
        let part = parts.next().ok_or_else(bad_input)?;
        let (n, v) = part.split_once('=').ok_or_else(bad_input)?;
        if n != name {
            return Err(bad_input());
        }
        Ok(v)
    };
    let number = |v: &str| {
        v.parse::<u64>()
            .ok()
            .filter(|n| *n <= crate::cbor::MAX_TIME)
    };
    let created = number(next("created")?).ok_or_else(bad_input)?;
    let expires = number(next("expires")?).ok_or_else(bad_input)?;
    let nonce = unquote(next("nonce")?)
        .filter(|n| n.len() == 32)
        .ok_or_else(bad_input)?;
    let keyid = unquote(next("keyid")?)
        .filter(|k| k.len() == 64)
        .ok_or_else(bad_input)?;
    let p = Params {
        under,
        created,
        expires,
        nonce,
        keyid,
    };
    // Every other part, the order, the digits and the hex are held to by the one spelling.
    if signature_input(&p) != value {
        return Err(bad_input());
    }
    let hex = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    if !hex(nonce) || !hex(keyid) {
        return Err(bad_input());
    }
    Ok(p)
}

/// A byte sequence of a structured field (`<label>=:<base64>:`), in its one spelling.
fn sequence<const N: usize>(value: &[u8], label: &str) -> Option<[u8; N]> {
    let inner = value
        .strip_prefix(label.as_bytes())?
        .strip_prefix(b"=:")?
        .strip_suffix(b":")?;
    crate::b64::decode(inner)?.try_into().ok()
}

/// The authority of an absolute URI (`scheme://authority/...`).
fn authority(uri: &str) -> Option<&str> {
    let (_, rest) = uri.split_once("://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    rest.get(..end)
        .filter(|a| !a.is_empty() && !a.contains('@'))
}

/// RFC 9421's signature base for the profile's components (§2.5).
pub(crate) fn signature_base(
    method: &str,
    target_uri: &str,
    digest: &[u8],
    under: Option<&[u8]>,
    input: &str,
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"\"@method\": ");
    out.extend_from_slice(method.as_bytes());
    out.extend_from_slice(b"\n\"@target-uri\": ");
    out.extend_from_slice(target_uri.as_bytes());
    out.extend_from_slice(b"\n\"content-digest\": ");
    out.extend_from_slice(digest);
    if let Some(u) = under {
        out.extend_from_slice(b"\n\"bramble-under\": ");
        out.extend_from_slice(u);
    }
    out.extend_from_slice(b"\n\"@signature-params\": ");
    out.extend_from_slice(input.strip_prefix("bramble=").unwrap_or(input).as_bytes());
    out
}

fn http_sig(d: &mut Dec<'_>, n: usize, c: &Checking<'_>) -> Result<Verified, Bad> {
    if n != 4 {
        return Err(malformed("http-sig evidence has four elements"));
    }
    let head = Head::read(d)?;
    let target_uri = head.target;
    let (input, signature, digest) = (
        head.one("signature-input")?,
        head.one("signature")?,
        head.one("content-digest")?,
    );
    let (input, signature, digest) = match (input, signature, digest) {
        (None, None, _) => return Ok(Verified::nobody()),
        (Some(i), Some(s), Some(d)) => (i, s, d),
        _ => {
            return Err(malformed(
                "a signed request carries Signature-Input, Signature and Content-Digest, each once",
            ));
        }
    };
    let input =
        core::str::from_utf8(input).map_err(|_| malformed("Signature-Input is not text"))?;
    let p = params(input)?;
    if p.expires < p.created || p.expires.saturating_sub(p.created) > HTTP_SIG_LIFE {
        return Err(malformed(
            "the signature's expires is before created, or more than 300 s after it",
        ));
    }
    let sig: [u8; 64] = sequence(signature, "bramble").ok_or(malformed(
        "Signature is not one signature `bramble` of 64 bytes in its one spelling",
    ))?;
    let content: [u8; 32] = sequence(digest, "sha-256").ok_or(malformed(
        "Content-Digest is not one sha-256 of 32 bytes in its one spelling",
    ))?;
    if p.created.saturating_mul(1_000).abs_diff(c.now) > SKEW {
        return Err(bad(
            Why::Clock,
            "the signature's created is more than 15 minutes from the box's clock",
        ));
    }
    if c.now >= p.expires.saturating_mul(1_000) {
        return Err(bad(Why::Clock, "the signature has expired"));
    }
    let host = authority(target_uri).ok_or(malformed("the target URI has no authority"))?;
    if foreign_address(host, c.addresses) {
        return Err(bad(
            Why::Signature,
            "the request is signed for an address that is not this box's",
        ));
    }
    let under_value = head.one("bramble-under")?;
    let under = match (under_value, p.under) {
        (None, false) => None,
        (Some(v), true) => Some(under_of(v)?),
        (Some(_), false) => return Err(malformed("bramble-under is sent but not signed")),
        (None, true) => return Err(malformed("bramble-under is signed but not sent")),
    };
    let key = unhex::<32>(p.keyid.as_bytes()).ok_or(malformed("keyid is not a key"))?;
    let ends;
    let proved = match head.one("bramble-instance")? {
        Some(statement) => {
            let (service, instance, bound, end) = instance_statement(statement, c)?;
            if bound != key {
                return Err(bad(
                    Why::Signature,
                    "the request is not signed by the key its instance statement states",
                ));
            }
            ends = Some(end);
            Proved::Stated(service, instance)
        }
        None => {
            let (who, end) = key_of(c, &key)?;
            ends = end;
            Proved::Principal(who)
        }
    };
    let base = signature_base(head.method, target_uri, digest, under_value, input);
    if !verify(&key, &base, &sig) {
        return Err(bad(
            Why::Signature,
            "the signature does not hold for this request",
        ));
    }
    let mut h = Sha256::new();
    h.update(b"bramble-access http-sig nonce\0");
    h.update(key);
    h.update(p.nonce.as_bytes());
    Ok(Verified {
        proved,
        once: Some((
            h.finalize().into(),
            p.expires.saturating_mul(1_000),
            p.created,
        )),
        content_sha256: Some(content),
        under,
        ends,
    })
}

/// An instance statement, as the field `bramble-instance` carries it (`spec/credentials.md`,
/// section 4): its service, its instance's name, its key and its end, if a member that may manage the
/// service's replicas signed it and it has not ended.
pub(crate) fn instance_statement(
    field: &[u8],
    c: &Checking<'_>,
) -> Result<(PrincipalRef, String, [u8; 32], Millis), Bad> {
    let bytes = crate::b64::decode_url(field).ok_or(malformed(
        "bramble-instance is not base64url without padding",
    ))?;
    let r = open(&bytes, Some(c.view.mesh))
        .map_err(|_| malformed("bramble-instance is not an instance statement of this mesh"))?;
    if r.kind != RecordKind::Instance {
        return Err(malformed("bramble-instance is not an instance statement"));
    }
    let iss = r
        .claims
        .iss
        .ok_or(malformed("the statement names no issuer"))?;
    let member = iss.mesh.is_none()
        && iss.id == node_id(c.view.mesh, &r.kid)
        && c.view.members.contains(&iss.id);
    if !member {
        return Err(bad(
            Why::UnknownKey,
            "the instance statement is not signed by a member's node",
        ));
    }
    let may = crate::resolve::holds(
        c.view,
        iss.id,
        &crate::model::Action::Manage,
        &crate::model::Target::Kind(crate::model::Kind::System(
            crate::model::SystemKind::Replica,
        )),
    );
    if may.is_err() {
        return Err(bad(
            Why::UnknownKey,
            "the node that states the instance may not manage replicas",
        ));
    }
    let end = r.claims.exp.unwrap_or(0).saturating_mul(1_000);
    if c.now >= end {
        return Err(bad(Why::Clock, "the instance statement has ended"));
    }
    let (Some(crate::record::CoseKey::Ed25519(key)), Some(act)) = (r.claims.cnf, &r.claims.act)
    else {
        return Err(malformed("the statement binds no key"));
    };
    let (Some(caller), Some(name)) = (act.caller, act.instance.clone()) else {
        return Err(malformed("the statement names no instance"));
    };
    Ok((
        crate::resolve::principal(c.view.mesh, caller),
        name,
        key,
        end,
    ))
}

/// The DER of Ed25519's algorithm identifier (RFC 8410).
const ED25519_ALG: [u8; 7] = [0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70];
/// `CN=bramble`.
const NAME: [u8; 20] = [
    0x30, 0x12, 0x31, 0x10, 0x30, 0x0e, 0x06, 0x03, 0x55, 0x04, 0x03, 0x0c, 0x07, b'b', b'r', b'a',
    b'm', b'b', b'l', b'e',
];
/// 1970-01-01 to 9999-12-31 23:59:59.
const VALIDITY: [u8; 34] = [
    0x30, 0x20, 0x17, 0x0d, b'7', b'0', b'0', b'1', b'0', b'1', b'0', b'0', b'0', b'0', b'0', b'0',
    b'Z', 0x18, 0x0f, b'9', b'9', b'9', b'9', b'1', b'2', b'3', b'1', b'2', b'3', b'5', b'9', b'5',
    b'9', b'Z',
];

/// A certificate's key info: the node's key (`docs/protocol.md`, "The certificate").
pub(crate) fn key_info(node: &[u8; 32]) -> Vec<u8> {
    [&[0x30, 0x2a][..], &ED25519_ALG, &[0x03, 0x21, 0x00], node].concat()
}

/// A certificate's signed part (251 bytes).
pub(crate) fn signed_part(node: &[u8; 32], key_signature: &[u8; 64]) -> Vec<u8> {
    [
        &[
            0x30, 0x81, 0xf8, 0xa0, 0x03, 0x02, 0x01, 0x02, 0x02, 0x01, 0x01,
        ][..],
        &ED25519_ALG,
        &NAME,
        &VALIDITY,
        &NAME,
        &key_info(node),
        &[
            0xa3, 0x71, 0x30, 0x6f, 0x30, 0x6d, 0x06, 0x03, 0x00, 0x00, 0x00,
        ],
        &[0x04, 0x66, 0x30, 0x64, 0x04, 0x20],
        node,
        &[0x04, 0x40],
        key_signature,
    ]
    .concat()
}

/// What a link proof signs: the version, the signer's id, the verifier's, the verifier's nonce,
/// the signer's (129 bytes).
pub(crate) fn proof_message(
    signer: &[u8; 32],
    verifier: &[u8; 32],
    verifier_nonce: &[u8; 32],
    signer_nonce: &[u8; 32],
) -> Vec<u8> {
    [&[3u8][..], signer, verifier, verifier_nonce, signer_nonce].concat()
}

/// A hello's parts: node id, nonce, key signature, certificate signature.
type Hello = ([u8; 32], [u8; 32], [u8; 64], [u8; 64]);

fn hello(bytes: &[u8]) -> Option<Hello> {
    let (head, rest) = bytes.split_first_chunk::<2>()?;
    if *head != [0x01, 3] {
        return None;
    }
    let (node, rest) = rest.split_first_chunk::<32>()?;
    let (nonce, rest) = rest.split_first_chunk::<32>()?;
    let (key_signature, rest) = rest.split_first_chunk::<64>()?;
    let signature: [u8; 64] = rest.try_into().ok()?;
    Some((*node, *nonce, *key_signature, signature))
}

fn link_proof(d: &mut Dec<'_>, n: usize, c: &Checking<'_>) -> Result<Verified, Bad> {
    if n != 4 {
        return Err(malformed("link-proof evidence has four elements"));
    }
    if c.point != Point::LinkAdmission {
        return Err(malformed("a link's proof is taken at link admission only"));
    }
    let unreadable = |_| malformed("the link's exchange cannot be read");
    let own = hello(d.bytes().map_err(unreadable)?)
        .ok_or(malformed("this box's hello is not a hello of version 3"))?;
    let peer = hello(d.bytes().map_err(unreadable)?)
        .ok_or(malformed("the peer's hello is not a hello of version 3"))?;
    let proof = d.bytes().map_err(unreadable)?;
    let (Some((&0x02, sig)), true) = (proof.split_first(), proof.len() == 65) else {
        return Err(malformed("the peer's proof is not a proof"));
    };
    let sig: [u8; 64] = sig
        .try_into()
        .map_err(|_| malformed("the peer's proof is not a proof"))?;
    if own.0 != c.node {
        return Err(malformed("the hello said to be this box's is not"));
    }
    let (node, nonce, key_signature, signature) = peer;
    if !valid_key(&node) || node == c.node {
        return Err(malformed(
            "the peer's node id is not a valid key, or is this box's",
        ));
    }
    if !verify(&node, &key_info(&node), &key_signature)
        || !verify(&node, &signed_part(&node, &key_signature), &signature)
    {
        return Err(bad(
            Why::Signature,
            "the peer's certificate does not verify",
        ));
    }
    let message = [LINK_PROOF, &proof_message(&node, &own.0, &own.1, &nonce)].concat();
    if !verify(&node, &message, &sig) {
        return Err(bad(Why::Signature, "the peer's link proof does not verify"));
    }
    let id = node_id(c.view.mesh, &node);
    let proved = if c.view.members.contains(&id) {
        Proved::Principal(c.view.principal(id))
    } else {
        // Anyone on a link: its only grant is the join (G4).
        Proved::Nobody
    };
    Ok(Verified {
        proved,
        once: None,
        content_sha256: None,
        under: None,
        ends: None,
    })
}

fn bearer(d: &mut Dec<'_>, n: usize) -> Result<Verified, Bad> {
    let read = |d: &mut Dec<'_>| -> Option<bool> {
        d.bytes().ok()?;
        let tls = d.bool().ok()?;
        d.end();
        d.finish().ok()?;
        Some(tls)
    };
    match (n, read(d)) {
        (3, Some(false)) => Err(malformed(
            "a bearer token is taken over TLS only: whoever saw this one holds it",
        )),
        (3, Some(true)) => Err(bad(
            Why::UnknownKey,
            "no bearer token is known before rung W9 says what one is",
        )),
        _ => Err(malformed(
            "bearer evidence is a token and whether it came over TLS",
        )),
    }
}
