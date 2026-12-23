//! A lease (decision 0078, section 1): a value made for the occasion with a short life, which an
//! out rule names in a secret's place. The node asks its edge device for one by name
//! ([`LEASE_FIELD`](crate::LEASE_FIELD)); the edge reads the lease's text from its own disk and
//! asks a machine of the lease's **kind** for the value, the same loop for every kind. This
//! module is what every kind and the edge agree on: the lease's text, the [`LeaseKind`] machine
//! and the words of its steps. It knows no kind.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::net::Ipv4Addr;

use crate::EdgeRefusal;
use crate::secret::valid_name;

/// The first words of a lease's text: its kind of text and version; the lease's kind follows.
pub const LEASE_VERSION: &str = "bramble-lease 1";
/// The longest lease's text, in bytes.
pub const MAX_LEASE_TEXT: usize = 16_384;
/// The most settings a lease's text holds.
pub const MAX_SETTINGS: usize = 16;
/// The longest setting's value, in bytes.
pub const MAX_SETTING: usize = 4_096;
/// The largest answer to an [`Ask`] that the edge reads, in bytes: an answer longer is no answer.
pub const ASK_ANSWER: usize = 65_536;
/// The longest an [`Ask`] may wait for its answer, in ms.
pub const MAX_ASK_WAIT: u64 = 60_000;

/// A lease's text, as a box keeps it on its edge device's disk (`<dir>/leases/<name>`):
/// `bramble-lease 1 <kind>`, a line break, then the kind's settings, `<key>=<value>` and a line
/// break each, in the order the kind gives them, each key once. A kind and a key are named as a
/// secret is ([`valid_name`]); a value is 1 to [`MAX_SETTING`] bytes of printable ASCII with no
/// space. One text per lease: [`decode`](Self::decode) refuses anything [`encode`](Self::encode)
/// would not write. Which keys a kind reads, in which order, is the kind's; the text says
/// nothing of it.
///
/// Its bytes are overwritten when it is dropped (best effort): a kind's settings may hold a key.
#[derive(Clone, PartialEq, Eq)]
pub struct LeaseText {
    kind: String,
    settings: Vec<(String, String)>,
}

impl fmt::Debug for LeaseText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never a value: a setting may be a key.
        let keys: Vec<&str> = self.settings.iter().map(|(k, _)| k.as_str()).collect();
        write!(f, "LeaseText {{ kind: {:?}, keys: {keys:?} }}", self.kind)
    }
}

impl Drop for LeaseText {
    fn drop(&mut self) {
        for (_, value) in &mut self.settings {
            // Safe Rust's way to clear a string's bytes: replace them with zeros, then drop.
            let zeros = "\0".repeat(value.len());
            value.replace_range(.., &zeros);
            core::hint::black_box(&value);
        }
    }
}

/// Why a lease's text was refused. Its words never hold a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LeaseTextError {
    /// Not `bramble-lease 1 <kind>` and a line break first.
    NotLeaseText,
    /// More than [`MAX_LEASE_TEXT`] bytes, or more than [`MAX_SETTINGS`] settings.
    TooLong,
    /// A line that is not `<key>=<value>` and a line break, a key not named as a secret is, or a
    /// value empty, longer than [`MAX_SETTING`] or not printable ASCII without a space.
    BadSetting,
    /// A key given twice.
    Twice,
}

impl fmt::Display for LeaseTextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            LeaseTextError::NotLeaseText => {
                "not a lease's text (bramble-lease 1 <kind>, then its settings)"
            }
            LeaseTextError::TooLong => "at most 16,384 bytes and 16 settings",
            LeaseTextError::BadSetting => {
                "settings key=value, one a line, a key of a-z, 0-9 and -, a value of printable ASCII without a space"
            }
            LeaseTextError::Twice => "each key once",
        })
    }
}

fn valid_value(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_SETTING && value.bytes().all(|b| b.is_ascii_graphic())
}

impl LeaseText {
    /// A lease's text of kind `kind` with `settings`, in the order given; refused as
    /// [`decode`](Self::decode) would refuse its bytes.
    pub fn new(kind: &str, settings: &[(&str, &str)]) -> Result<LeaseText, LeaseTextError> {
        if !valid_name(kind) {
            return Err(LeaseTextError::NotLeaseText);
        }
        if settings.len() > MAX_SETTINGS {
            return Err(LeaseTextError::TooLong);
        }
        let mut held: Vec<(String, String)> = Vec::with_capacity(settings.len());
        for (key, value) in settings {
            if !valid_name(key) || !valid_value(value) {
                return Err(LeaseTextError::BadSetting);
            }
            if held.iter().any(|(k, _)| k == key) {
                return Err(LeaseTextError::Twice);
            }
            held.push(((*key).into(), (*value).into()));
        }
        let text = LeaseText {
            kind: kind.into(),
            settings: held,
        };
        if text.length() > MAX_LEASE_TEXT {
            return Err(LeaseTextError::TooLong);
        }
        Ok(text)
    }

    fn length(&self) -> usize {
        let settings: usize = self
            .settings
            .iter()
            .map(|(k, v)| k.len().saturating_add(v.len()).saturating_add(2))
            .fold(0, usize::saturating_add);
        (LEASE_VERSION.len() + 2)
            .saturating_add(self.kind.len())
            .saturating_add(settings)
    }

    /// A lease's text from its bytes; anything that is not exactly what [`encode`](Self::encode)
    /// writes is refused.
    pub fn decode(bytes: &[u8]) -> Result<LeaseText, LeaseTextError> {
        if bytes.len() > MAX_LEASE_TEXT {
            return Err(LeaseTextError::TooLong);
        }
        let text = core::str::from_utf8(bytes).map_err(|_| LeaseTextError::NotLeaseText)?;
        let rest = text
            .strip_prefix(LEASE_VERSION)
            .and_then(|r| r.strip_prefix(' '))
            .ok_or(LeaseTextError::NotLeaseText)?;
        let (kind, mut rest) = rest.split_once('\n').ok_or(LeaseTextError::NotLeaseText)?;
        if !valid_name(kind) {
            return Err(LeaseTextError::NotLeaseText);
        }
        let mut settings: Vec<(&str, &str)> = Vec::new();
        while !rest.is_empty() {
            let (line, after) = rest.split_once('\n').ok_or(LeaseTextError::BadSetting)?;
            let (key, value) = line.split_once('=').ok_or(LeaseTextError::BadSetting)?;
            if settings.len() == MAX_SETTINGS {
                return Err(LeaseTextError::TooLong);
            }
            settings.push((key, value));
            rest = after;
        }
        LeaseText::new(kind, &settings)
    }

    /// Its bytes, canonical.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.length());
        out.extend_from_slice(LEASE_VERSION.as_bytes());
        out.push(b' ');
        out.extend_from_slice(self.kind.as_bytes());
        out.push(b'\n');
        for (key, value) in &self.settings {
            out.extend_from_slice(key.as_bytes());
            out.push(b'=');
            out.extend_from_slice(value.as_bytes());
            out.push(b'\n');
        }
        out
    }

    /// Its kind's name.
    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// Its settings, in their order.
    pub fn settings(&self) -> &[(String, String)] {
        &self.settings
    }

    /// The value of the setting `key`, if it has one.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.settings
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

/// What a lease gives for a request: the field it fills, the field's whole value, and when the
/// value stops being good. Its bytes are overwritten when it is dropped (best effort); it never
/// prints its value.
#[derive(PartialEq, Eq)]
pub struct Leased {
    /// The field, in lower case.
    pub header: String,
    /// The field's whole value (`Bearer <token>`).
    pub value: Vec<u8>,
    /// The wall clock's milliseconds after which it is no longer good.
    pub until_ms: u64,
}

impl fmt::Debug for Leased {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Leased {{ header: {:?}, until_ms: {} }}",
            self.header, self.until_ms
        )
    }
}

impl Drop for Leased {
    fn drop(&mut self) {
        self.value.fill(0);
        core::hint::black_box(&self.value);
    }
}

/// Where an [`Ask`] goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AskTo {
    /// The world, through the edge's own `wasi:http/client` (federation's token endpoint): an
    /// `https:` URL only.
    World,
    /// A device on the box's system segment, by its address there, over the edge's TCP (decision
    /// 0091's sign-in device): an `http:` URL to that address only.
    Device(Ipv4Addr),
}

/// A request a lease needs made before it has a value: what its kind asks, made by the edge as
/// given, nothing a device sent in it. Its body is overwritten when it is dropped (best effort);
/// it never prints its fields or its body (an assertion may be in either).
#[derive(Clone, PartialEq, Eq)]
pub struct Ask {
    /// Where it goes.
    pub to: AskTo,
    /// Its method.
    pub method: String,
    /// Its whole URL.
    pub url: String,
    /// Its fields.
    pub fields: Vec<(String, Vec<u8>)>,
    /// Its body.
    pub body: Vec<u8>,
    /// How long the edge waits for its answer, in ms, at most [`MAX_ASK_WAIT`].
    pub wait_ms: u64,
}

impl fmt::Debug for Ask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Ask {{ to: {:?}, method: {:?}, url: {:?}, wait_ms: {} }}",
            self.to, self.method, self.url, self.wait_ms
        )
    }
}

impl Drop for Ask {
    fn drop(&mut self) {
        self.body.fill(0);
        for (_, v) in &mut self.fields {
            v.fill(0);
        }
        core::hint::black_box(&self.body);
    }
}

/// The answer to an [`Ask`]: its status, its fields and its body, read whole (at most
/// [`ASK_ANSWER`] bytes).
#[derive(Clone, Copy, Debug)]
pub struct Answered<'a> {
    /// Its status.
    pub status: u16,
    /// Its fields, as they came.
    pub fields: &'a [(String, Vec<u8>)],
    /// Its body.
    pub body: &'a [u8],
}

impl Answered<'_> {
    /// The value of the field `name` (any case), if it has one.
    pub fn field(&self, name: &str) -> Option<&[u8]> {
        self.fields
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_slice())
    }
}

/// Why a lease has no value to give, and until when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaseRefusal {
    /// The edge's word: [`EdgeRefusal::NoLease`], [`EdgeRefusal::LeaseRefused`] or
    /// [`EdgeRefusal::LeaseUnanswered`]; any other is answered as `LeaseRefused`.
    pub why: EdgeRefusal,
    /// The kind's words, for the device and the owner (at most 200 bytes reach the node).
    pub words: String,
    /// When to ask again (the wall clock's milliseconds), told to the device as `retry-after`;
    /// `None`: not until the owner acts.
    pub until_ms: Option<u64>,
}

/// What a lease's kind says to do for a request that needs its value.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Step {
    /// Put the value on; with `renew`, also make that request meanwhile (the value is still
    /// good and ends soon), and give its answer to [`LeaseKind::answered`].
    Use {
        /// The value.
        leased: Leased,
        /// A request to make meanwhile.
        renew: Option<Ask>,
    },
    /// Make this request first, give its answer to [`LeaseKind::answered`], then step again.
    Ask(Ask),
    /// Another request's [`Ask`] is outstanding: step again once it is answered, or at
    /// `until_ms` at the latest.
    Pending {
        /// The wall clock's milliseconds by which to step again.
        until_ms: u64,
    },
    /// No value now.
    Refused(LeaseRefusal),
}

/// One kind of lease (federation, a sign-in device, ...), sans-IO: the caller supplies the time,
/// random bytes and the answers, and keeps the machine between requests while the lease's text
/// is unchanged. A kind is made from a [`LeaseText`] of its name; how is the kind's.
pub trait LeaseKind {
    /// The host, in lower case, and the port, of the requests its value may be put on: the
    /// edge refuses any other (`not-for-host`).
    fn for_host(&self) -> (&str, u16);
    /// What to do at `now_ms` (the wall clock's milliseconds) for a request that needs the value.
    /// `random` is 16 fresh random bytes, for the kind to use if it asks.
    fn step(&mut self, now_ms: u64, random: [u8; 16]) -> Step;
    /// The answer to the last [`Ask`] it gave, at `now_ms`; `None`: no answer (no connection, a
    /// timeout, an answer too long).
    fn answered(&mut self, now_ms: u64, answer: Option<&Answered<'_>>);
    /// The request's server refused `value` (`401`), the whole field value a [`Step::Use`] gave,
    /// at `now_ms`: drop it if it is the value held, so that the next step asks again. A value
    /// replaced since (a renewal answered while the request was out) is not the one held: the
    /// newer one is kept, and the request is sent again with it. `value` is compared and kept
    /// nowhere.
    fn refused_at_use(&mut self, now_ms: u64, value: &[u8]);
}
