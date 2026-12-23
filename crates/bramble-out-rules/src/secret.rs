//! A box's secret: its text, the seam its value comes through, the fields a request loses, and
//! the words between the node and its HTTP edge device (decision 0074, sections 2 to 5).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::rule::{LeaseUse, SecretUse};

/// The first line of a secret's text: its kind and version.
pub const SECRET_VERSION: &str = "bramble-secret 1";
/// The shortest value a secret may have, in bytes: long enough that finding it in an answer means
/// something.
pub const MIN_VALUE: usize = 16;
/// The longest value, in bytes.
pub const MAX_VALUE: usize = 4_096;
/// The longest secret's name.
pub const MAX_NAME: usize = 32;

/// The field by which the node asks its edge device to put a secret on: `<name> <header>`.
pub const SECRET_FIELD: &str = "bramble-secret";
/// The field by which the node asks its edge device to put a lease on (decision 0078):
/// `<name> <header>`.
pub const LEASE_FIELD: &str = "bramble-lease";
/// The field of an edge device's refusal, one word ([`EdgeRefusal`]).
pub const EDGE_FIELD: &str = "bramble-edge";
/// The field beside [`EDGE_FIELD`] in which an edge device's refusal for a lease gives its kind's
/// words (decision 0078): what the node says to its device, in place of the word's own words.
pub const EDGE_WORDS_FIELD: &str = "bramble-edge-words";

/// The fields that carry a credential, dropped from a request under a rule with a secret or a
/// lease, besides the rule's own `header`. (`proxy-authorization` belongs to one connection and is never passed
/// on under any rule.)
pub const CREDENTIAL_FIELDS: [&str; 4] = ["authorization", "cookie", "x-api-key", "api-key"];

/// The fields that belong to one connection or its framing (`bramble-http-wire`'s list, with
/// `proxy-authorization`): no rule's secret goes in one.
const CONNECTION_FIELDS: [&str; 11] = [
    "host",
    "content-length",
    "transfer-encoding",
    "connection",
    "keep-alive",
    "proxy-connection",
    "proxy-authorization",
    "te",
    "trailer",
    "upgrade",
    "expect",
];

/// Whether `name` may name a secret: `a`-`z` first, then `a`-`z`, `0`-`9` and `-`, at most
/// [`MAX_NAME`], no `-` last. Such a name is a file's name on every system.
pub fn valid_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.first().is_some_and(u8::is_ascii_lowercase)
        && bytes.len() <= MAX_NAME
        && !name.ends_with('-')
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

/// Whether a secret may fill the field `header`: a token in lower case (RFC 9110's characters),
/// at most 64 bytes, not a field of one connection, not `cookie`, not `bramble-*`.
pub fn valid_header(header: &str) -> bool {
    !header.is_empty()
        && header.len() <= 64
        && header.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || b"!#$%&'*+-.^_`|~".contains(&b)
        })
        && !CONNECTION_FIELDS.contains(&header)
        && header != "cookie"
        && !header.starts_with("bramble-")
}

/// Whether a field a device sent goes on: never one named `bramble-*`, under any rule; under a
/// rule that fills a field with a secret or a lease (`filled`: [`Rule::filled`](
/// crate::Rule::filled)), none of [`CREDENTIAL_FIELDS`] nor that field. The caller names in its
/// line each one this drops.
pub fn keep_field(name: &str, filled: Option<&str>) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("bramble-") {
        return false;
    }
    match filled {
        Some(header) => !CREDENTIAL_FIELDS.contains(&lower.as_str()) && lower != header,
        None => true,
    }
}

/// The value of [`SECRET_FIELD`] the node sends its edge device: `<name> <header>`.
pub fn ask_secret(secret: &SecretUse) -> String {
    format!("{} {}", secret.name(), secret.header())
}

/// The secret and field a [`SECRET_FIELD`]'s value asks for, if it is one.
pub fn asked_secret(value: &[u8]) -> Option<SecretUse> {
    let text = core::str::from_utf8(value).ok()?;
    let (name, header) = text.split_once(' ')?;
    SecretUse::new(name, header)
}

/// The value of [`LEASE_FIELD`] the node sends its edge device: `<name> <header>`.
pub fn ask_lease(lease: &LeaseUse) -> String {
    format!("{} {}", lease.name(), lease.header())
}

/// The lease and field a [`LEASE_FIELD`]'s value asks for, if it is one.
pub fn asked_lease(value: &[u8]) -> Option<LeaseUse> {
    let text = core::str::from_utf8(value).ok()?;
    let (name, header) = text.split_once(' ')?;
    LeaseUse::new(name, header)
}

/// Why an edge device did not make a request the node asked a secret on: the one word of its
/// [`EDGE_FIELD`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EdgeRefusal {
    /// The connection was not the node's.
    NotFromNode,
    /// A secret goes over TLS only, and the URL is not `https:`.
    NotHttps,
    /// The box holds no secret of that name.
    NoSecret,
    /// This host keeps no secrets for its edge device (a tab).
    NoSecretsHere,
    /// The box holds one of that name that cannot be read: not a secret's text.
    Unreadable,
    /// The secret is not for that field.
    NotForField,
    /// The secret is no longer good.
    Expired,
    /// The answer carried the secret's value, and was withheld.
    Echoed,
    /// The box holds no lease of that name, or this host keeps no leases (decision 0078).
    NoLease,
    /// The box holds one of that name that cannot be read: not a lease's text, a kind this edge
    /// does not know, or settings its kind refuses.
    LeaseUnreadable,
    /// The lease's kind has no value to give: refused by whoever gives it, for the reason in
    /// [`EDGE_WORDS_FIELD`].
    LeaseRefused,
    /// Whoever gives the lease's value did not answer.
    LeaseUnanswered,
    /// The lease's value is not for the request's host.
    NotForHost,
    /// A `CONNECT` the node named no tunnel rule for, or one for another host or port than the
    /// rule's (decision 0091).
    NoTunnelRule,
    /// This host's edge device opens no tunnels (a tab: a browser gives a page no TCP).
    NoTunnelsHere,
}

const WORDS: [(EdgeRefusal, &str); 15] = [
    (EdgeRefusal::NotFromNode, "not-from-node"),
    (EdgeRefusal::NotHttps, "not-https"),
    (EdgeRefusal::NoSecret, "no-secret"),
    (EdgeRefusal::NoSecretsHere, "no-secrets-here"),
    (EdgeRefusal::Unreadable, "unreadable"),
    (EdgeRefusal::NotForField, "not-for-field"),
    (EdgeRefusal::Expired, "expired"),
    (EdgeRefusal::Echoed, "echoed"),
    (EdgeRefusal::NoLease, "no-lease"),
    (EdgeRefusal::LeaseUnreadable, "lease-unreadable"),
    (EdgeRefusal::LeaseRefused, "lease-refused"),
    (EdgeRefusal::LeaseUnanswered, "lease-unanswered"),
    (EdgeRefusal::NotForHost, "not-for-host"),
    (EdgeRefusal::NoTunnelRule, "no-tunnel-rule"),
    (EdgeRefusal::NoTunnelsHere, "no-tunnels-here"),
];

impl EdgeRefusal {
    /// Its word in [`EDGE_FIELD`].
    pub fn word(self) -> &'static str {
        WORDS
            .iter()
            .find(|(r, _)| *r == self)
            .map_or("refused", |(_, w)| w)
    }

    /// The refusal of a word, if it is one.
    pub fn from_word(word: &[u8]) -> Option<EdgeRefusal> {
        WORDS
            .iter()
            .find(|(_, w)| w.as_bytes() == word)
            .map(|(r, _)| *r)
    }

    /// The status the node answers its device with: `502` for an answer withheld or a lease not
    /// answered, else `403`.
    pub fn status(self) -> u16 {
        match self {
            EdgeRefusal::Echoed | EdgeRefusal::LeaseUnanswered => 502,
            _ => 403,
        }
    }

    /// The node's words for its device, in `bramble-refused`, for the lease `name` (decision
    /// 0078): a lease's own words for the lease's refusals, a secret's ([`words`](Self::words))
    /// for the rest. A lease's kind may give better ones in [`EDGE_WORDS_FIELD`].
    pub fn lease_words(self, name: &str) -> String {
        match self {
            EdgeRefusal::NoLease => format!("this box holds no lease {name}"),
            EdgeRefusal::LeaseUnreadable => format!(
                "the lease {name} cannot be read: write it again with brambled ctl <dir> lease {name}"
            ),
            EdgeRefusal::LeaseRefused => format!("the lease {name} has no value to give"),
            EdgeRefusal::LeaseUnanswered => {
                format!("whoever gives the lease {name} did not answer")
            }
            EdgeRefusal::NotForHost => format!("the lease {name} is not for this host"),
            EdgeRefusal::NotHttps => format!("the lease {name} goes over https only"),
            EdgeRefusal::NotForField => format!("the lease {name} is not for that field"),
            EdgeRefusal::Echoed => format!("the answer carried the lease {name}: withheld"),
            other => other.words(name),
        }
    }

    /// The node's words for its device, in `bramble-refused`, for the secret `name`.
    pub fn words(self, name: &str) -> String {
        match self {
            EdgeRefusal::NotFromNode => "the edge device serves its node alone".into(),
            EdgeRefusal::NotHttps => format!("the secret {name} goes over https only"),
            EdgeRefusal::NoSecret => format!("this box holds no secret {name}"),
            EdgeRefusal::NoSecretsHere => "this host keeps no secrets".into(),
            EdgeRefusal::Unreadable => format!(
                "the secret {name} cannot be read: write it again with brambled ctl <dir> secret {name}"
            ),
            EdgeRefusal::NotForField => format!("the secret {name} is not for that field"),
            EdgeRefusal::Expired => format!("the secret {name} is no longer good"),
            EdgeRefusal::Echoed => format!("the answer carried the secret {name}: withheld"),
            EdgeRefusal::NoTunnelRule => {
                "the edge device opens a tunnel only where a tunnel rule of its node says".into()
            }
            EdgeRefusal::NoTunnelsHere => "this host opens no tunnels".into(),
            other => other.lease_words(name),
        }
    }
}

/// Why a [`Source`] gives no value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refusal {
    /// It holds no secret of that name.
    NoSuchSecret,
    /// It keeps no secrets at all, on this host.
    NoSecretsHere,
    /// It holds one that cannot be read.
    Unreadable,
    /// It holds one, not for that field.
    NotForField,
    /// It held one that is no longer good.
    Expired,
}

impl From<Refusal> for EdgeRefusal {
    fn from(r: Refusal) -> EdgeRefusal {
        match r {
            Refusal::NoSuchSecret => EdgeRefusal::NoSecret,
            Refusal::NoSecretsHere => EdgeRefusal::NoSecretsHere,
            Refusal::Unreadable => EdgeRefusal::Unreadable,
            Refusal::NotForField => EdgeRefusal::NotForField,
            Refusal::Expired => EdgeRefusal::Expired,
        }
    }
}

/// A value to put on a request: the field's whole value, and when it stops being good. Its
/// bytes are overwritten when it is dropped (best effort).
#[derive(Debug, PartialEq, Eq)]
pub struct Credential {
    /// The field's value, whole.
    pub value: Vec<u8>,
    /// The wall clock's milliseconds after which it is no longer good; `None`: until it is taken
    /// away.
    pub until_ms: Option<u64>,
}

impl Drop for Credential {
    fn drop(&mut self) {
        self.value.fill(0);
        core::hint::black_box(&self.value);
    }
}

/// Where the values the out rules name come from (decision 0074, section 3): asked by name, for
/// the field a rule fills, at each request. A box's file today (C0); a manager (C3) or a token
/// made for the occasion (C6) later, behind the same call.
pub trait Source {
    /// The value for `field` of the secret `name` at `now_ms` (the wall clock's milliseconds), or
    /// why there is none.
    fn credential(&mut self, name: &str, field: &str, now_ms: u64) -> Result<Credential, Refusal>;
}

/// Why a secret's text or a value was refused. Its words never hold the bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SecretError {
    /// Not `bramble-secret 1`, a line break, the value and a line break.
    NotSecretText,
    /// Fewer than [`MIN_VALUE`] bytes.
    TooShort,
    /// More than [`MAX_VALUE`] bytes.
    TooLong,
    /// A byte outside printable ASCII (a second line among them).
    NotPrintable,
    /// A space first or last.
    SpaceAtEnd,
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SecretError::NotSecretText => "not a secret's text (bramble-secret 1, then the value)",
            SecretError::TooShort => "a value of at least 16 bytes",
            SecretError::TooLong => "a value of at most 4096 bytes",
            SecretError::NotPrintable => {
                "one line of printable ASCII: no other byte, no second line"
            }
            SecretError::SpaceAtEnd => "no space before or after the value",
        })
    }
}

fn valid_value(value: &[u8]) -> Result<(), SecretError> {
    if value.len() < MIN_VALUE {
        return Err(SecretError::TooShort);
    }
    if value.len() > MAX_VALUE {
        return Err(SecretError::TooLong);
    }
    if !value.iter().all(|b| (0x20..=0x7e).contains(b)) {
        return Err(SecretError::NotPrintable);
    }
    if value.first() == Some(&b' ') || value.last() == Some(&b' ') {
        return Err(SecretError::SpaceAtEnd);
    }
    Ok(())
}

/// The secret's text of `value`: `bramble-secret 1`, LF, the value, LF.
pub fn encode_secret(value: &[u8]) -> Result<Vec<u8>, SecretError> {
    valid_value(value)?;
    let mut text = Vec::with_capacity(SECRET_VERSION.len() + value.len() + 2);
    text.extend_from_slice(SECRET_VERSION.as_bytes());
    text.push(b'\n');
    text.extend_from_slice(value);
    text.push(b'\n');
    Ok(text)
}

/// The value in a secret's text; anything but exactly what [`encode_secret`] writes is refused.
pub fn decode_secret(text: &[u8]) -> Result<&[u8], SecretError> {
    let value = text
        .strip_prefix(SECRET_VERSION.as_bytes())
        .and_then(|r| r.strip_prefix(b"\n"))
        .and_then(|r| r.strip_suffix(b"\n"))
        .ok_or(SecretError::NotSecretText)?;
    valid_value(value)?;
    Ok(value)
}

/// The value in what the owner's tool was given (a file, standard input): the value and one line
/// break after it (`\n` or `\r\n`), or none.
pub fn value_from_input(input: &[u8]) -> Result<&[u8], SecretError> {
    let value = input
        .strip_suffix(b"\r\n")
        .or_else(|| input.strip_suffix(b"\n"))
        .unwrap_or(input);
    valid_value(value)?;
    Ok(value)
}

/// Whether `value`'s bytes are anywhere in `bytes`: an answer that echoes a secret.
pub fn carries(bytes: &[u8], value: &[u8]) -> bool {
    !value.is_empty() && bytes.windows(value.len()).any(|w| w == value)
}
