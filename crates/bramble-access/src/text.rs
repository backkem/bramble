//! An invite, an admission and records as text, for a person or the owner's tool to carry to a
//! box (decision 0081, "Joining" and section 6; `spec/records.md`, section 8):
//!
//! ```text
//!  BRAMBLE-INVITE:<base32 of the mesh id [32] ‖ the invite record>
//!  BRAMBLE-ADMISSION:<base32 of count u16 ‖ count × (length u16 ‖ record)>
//!  BRAMBLE-RECORDS:<base32 of the mesh id [32] ‖ count u16 ‖ count × (length u16 ‖ record)>
//! ```
//!
//! Base32 is RFC 4648's alphabet (`A`–`Z`, `2`–`7`), upper case, without padding, every
//! character in a QR code's alphanumeric mode. Each text is canonical: one value has one text,
//! and reading refuses any other (lower case, padding, spaces, stray bits in the last character,
//! a byte after the records), and every record in it is opened and checked as the core checks it.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::access::Reason;
use crate::cbor::MAX_RECORD;
use crate::model::{MeshId, RecordId};
use crate::record::{RecordKind, Unsealed, open};
use crate::set::{Entered, RecordSet, Refused};

/// What every invite's text starts with.
const INVITE: &str = "BRAMBLE-INVITE:";

/// What every admission's text starts with.
const ADMISSION: &str = "BRAMBLE-ADMISSION:";

/// What every records text starts with.
const RECORDS: &str = "BRAMBLE-RECORDS:";

/// The longest records text: what a console line of 64 KiB holds beside its command word.
const MAX_RECORDS: usize = 60_000;

/// The longest admission's text (decision 0081, as today's).
const MAX_ADMISSION: usize = 4_096;

/// The longest invite's text: its prefix and the base32 of a mesh id and a record of the
/// largest size.
const MAX_INVITE: usize = INVITE.len() + ((32 + MAX_RECORD) * 8).div_ceil(5);
const _: () = assert!(
    MAX_INVITE == 26_281,
    "spec/records.md, section 8, says 26,281"
);

/// Why a text is not an invite or an admission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BadText {
    /// Longer than such a text may be: 4,096 characters for an admission, 60,000 for records;
    /// for an invite, what a mesh id and a record of 16,384 bytes take.
    TooLong,
    /// It does not start with its prefix.
    Prefix,
    /// What follows the prefix is not canonical base32.
    Base32,
    /// The bytes are not the text's shape: a count, a length, or bytes after the records.
    Shape,
    /// A record of another kind than the text holds: an invite's text an invite, an admission's
    /// a seed first, records' only kinds of the record set.
    Kind,
    /// Records out of canonical order (parents first, then by id), or one twice.
    Order,
    /// A record that does not open, or is not admissible: its reason.
    Record(Reason),
}

impl BadText {
    /// Its word in a line or an answer: `record-<reason>` for a record's.
    pub fn word(self) -> &'static str {
        match self {
            BadText::TooLong => "too-long",
            BadText::Prefix => "prefix",
            BadText::Base32 => "base32",
            BadText::Shape => "shape",
            BadText::Kind => "kind",
            BadText::Order => "order",
            BadText::Record(_) => "record",
        }
    }
}

impl fmt::Display for BadText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BadText::TooLong => f.write_str("a text longer than it may be"),
            BadText::Prefix => f.write_str("a text without its prefix"),
            BadText::Base32 => f.write_str("not canonical base32 after the prefix"),
            BadText::Shape => f.write_str("bytes that are not the text's shape"),
            BadText::Kind => f.write_str("a record of another kind than the text holds"),
            BadText::Order => f.write_str("records out of canonical order"),
            BadText::Record(r) => write!(f, "a record refused: {}", r.word()),
        }
    }
}

impl core::error::Error for BadText {}

/// An invite of a member node, as its text carries it: the mesh it admits to, and the record
/// (kind 13) a joining box presents to a member, which makes a membership grant under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    mesh: MeshId,
    record: Vec<u8>,
}

impl Invite {
    /// The invite of `record`'s bytes in mesh `mesh`, if they open as an invite of that mesh.
    pub fn new(mesh: MeshId, record: Vec<u8>) -> Result<Invite, BadText> {
        let r = open(&record, Some(mesh)).map_err(|u| bad_record(&Refused::Unsealed(u)))?;
        if r.kind != RecordKind::Invite {
            return Err(BadText::Kind);
        }
        Ok(Invite { mesh, record })
    }

    /// Reads an invite's text: exactly what [`Invite::text`] writes for an invite, nothing else.
    pub fn from_text(text: &str) -> Result<Invite, BadText> {
        if text.len() > MAX_INVITE {
            return Err(BadText::TooLong);
        }
        let bytes = unbase32(text.strip_prefix(INVITE).ok_or(BadText::Prefix)?)?;
        let (mesh, record) = bytes.split_at_checked(32).ok_or(BadText::Shape)?;
        let mesh: [u8; 32] = mesh.try_into().map_err(|_| BadText::Shape)?;
        Invite::new(MeshId(mesh), record.to_vec())
    }

    /// Its text.
    pub fn text(&self) -> String {
        let mut bytes = self.mesh.0.to_vec();
        bytes.extend_from_slice(&self.record);
        let mut text = String::from(INVITE);
        text.push_str(&base32(&bytes));
        text
    }

    /// The mesh it admits to: the mesh of the candidate a joining box holds.
    pub fn mesh(&self) -> MeshId {
        self.mesh
    }

    /// The record, as a join presents it.
    pub fn record(&self) -> &[u8] {
        &self.record
    }
}

/// An admission: a seed and records on it, in canonical order, admissible as a record set
/// (`spec/records.md`, sections 5 and 6), which a box enters with. The owner's tool makes it of
/// the seed and one membership grant by the owner, naming the box; whether the box is a member is
/// its core's, once it holds them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Admission {
    mesh: MeshId,
    /// The owner key its seed is rooted in: the seed's signer.
    owner: [u8; 32],
    records: Vec<Vec<u8>>,
}

impl Admission {
    /// The admission of `records`, if they are a seed and records admissible on it, in canonical
    /// order, each once, and their text fits 4,096 characters.
    pub fn new(records: Vec<Vec<u8>>) -> Result<Admission, BadText> {
        if text_len(&records) > MAX_ADMISSION {
            return Err(BadText::TooLong);
        }
        let first = records.first().ok_or(BadText::Shape)?;
        // Opened as a seed: any other record needs a mesh to open under.
        let seed = open(first, None).map_err(|u| match u {
            Unsealed::NoMesh => BadText::Kind,
            u => bad_record(&Refused::Unsealed(u)),
        })?;
        if seed.kind != RecordKind::Seed {
            return Err(BadText::Kind);
        }
        let mesh = MeshId(seed.id.0);
        let owner = seed.kid;
        let mut set = RecordSet::new(mesh);
        let mut last: Option<(u32, RecordId)> = None;
        for record in &records {
            let id = match set.insert(record) {
                Ok(Entered::New(id)) => id,
                Ok(Entered::Held(_) | Entered::Lower(_)) => return Err(BadText::Order),
                Err(r) => return Err(bad_record(&r)),
            };
            let key = (set.get(&id).map_or(0, |h| h.depth), id);
            if last.is_some_and(|l| key <= l) {
                return Err(BadText::Order);
            }
            last = Some(key);
        }
        Ok(Admission {
            mesh,
            owner,
            records,
        })
    }

    /// Reads an admission's text: exactly what [`Admission::text`] writes, nothing else.
    pub fn from_text(text: &str) -> Result<Admission, BadText> {
        if text.len() > MAX_ADMISSION {
            return Err(BadText::TooLong);
        }
        let bytes = unbase32(text.strip_prefix(ADMISSION).ok_or(BadText::Prefix)?)?;
        let (count, mut rest) = take_u16(&bytes)?;
        let mut records = Vec::new();
        for _ in 0..count {
            let (len, after) = take_u16(rest)?;
            let (record, after) = after
                .split_at_checked(usize::from(len))
                .ok_or(BadText::Shape)?;
            records.push(record.to_vec());
            rest = after;
        }
        if !rest.is_empty() {
            return Err(BadText::Shape);
        }
        Admission::new(records)
    }

    /// Its text.
    pub fn text(&self) -> String {
        let mut text = String::from(ADMISSION);
        text.push_str(&base32(&self.body()));
        text
    }

    /// Whether its seed is rooted in the owner key that `tag` names under `secret`: what a phone
    /// asks of the admission a join room's keeper sent it (decision 0090; `spec/credentials.md`,
    /// section 7). The comparison is the core's; the caller gives the code's secret and tag.
    pub fn of_tagged_owner(&self, secret: &[u8; 32], tag: &[u8; JOIN_TAG]) -> bool {
        join_tag(secret, &self.owner) == *tag
    }

    /// The mesh it enters: its seed's id.
    pub fn mesh(&self) -> MeshId {
        self.mesh
    }

    /// Its records, in canonical order (the seed first): what the box's core inserts in turn.
    pub fn records(&self) -> impl Iterator<Item = &[u8]> {
        self.records.iter().map(Vec::as_slice)
    }

    /// The bytes its text carries: the count, then each record with its length, both `u16`,
    /// big-endian.
    fn body(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let count = u16::try_from(self.records.len()).unwrap_or(u16::MAX);
        out.extend_from_slice(&count.to_be_bytes());
        for r in &self.records {
            let len = u16::try_from(r.len()).unwrap_or(u16::MAX);
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(r);
        }
        out
    }
}

/// Records of a mesh, made off the box (the owner's taking back of a box, the crossing's grants),
/// for the box to insert (decision 0081, section 6, `records <text>`): each a record of the record
/// set that opens under the mesh, in the order to insert them (parents first). Whether each is
/// admissible is the box's core's to say when it inserts it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Records {
    mesh: MeshId,
    records: Vec<Vec<u8>>,
}

impl Records {
    /// The records `records` of mesh `mesh`, if each opens under it as a kind of the record set,
    /// there is one at least, and their text fits 60,000 characters.
    pub fn new(mesh: MeshId, records: Vec<Vec<u8>>) -> Result<Records, BadText> {
        let body = records
            .iter()
            .map(|r| r.len().saturating_add(2))
            .fold(34usize, usize::saturating_add);
        if RECORDS
            .len()
            .saturating_add(body.div_ceil(5).saturating_mul(8))
            > MAX_RECORDS
        {
            return Err(BadText::TooLong);
        }
        if records.is_empty() {
            return Err(BadText::Shape);
        }
        for record in &records {
            let r = open(record, Some(mesh)).map_err(|u| bad_record(&Refused::Unsealed(u)))?;
            if !r.kind.in_set() || r.kind == RecordKind::Seed && r.id.0 != mesh.0 {
                return Err(BadText::Kind);
            }
        }
        Ok(Records { mesh, records })
    }

    /// Reads a records text: exactly what [`Records::text`] writes, nothing else.
    pub fn from_text(text: &str) -> Result<Records, BadText> {
        if text.len() > MAX_RECORDS {
            return Err(BadText::TooLong);
        }
        let bytes = unbase32(text.strip_prefix(RECORDS).ok_or(BadText::Prefix)?)?;
        let (mesh, rest) = bytes.split_at_checked(32).ok_or(BadText::Shape)?;
        let mesh: [u8; 32] = mesh.try_into().map_err(|_| BadText::Shape)?;
        let (count, mut rest) = take_u16(rest)?;
        let mut records = Vec::new();
        for _ in 0..count {
            let (len, after) = take_u16(rest)?;
            let (record, after) = after
                .split_at_checked(usize::from(len))
                .ok_or(BadText::Shape)?;
            records.push(record.to_vec());
            rest = after;
        }
        if !rest.is_empty() {
            return Err(BadText::Shape);
        }
        Records::new(MeshId(mesh), records)
    }

    /// Its text.
    pub fn text(&self) -> String {
        let mut bytes = self.mesh.0.to_vec();
        let count = u16::try_from(self.records.len()).unwrap_or(u16::MAX);
        bytes.extend_from_slice(&count.to_be_bytes());
        for r in &self.records {
            let len = u16::try_from(r.len()).unwrap_or(u16::MAX);
            bytes.extend_from_slice(&len.to_be_bytes());
            bytes.extend_from_slice(r);
        }
        let mut text = String::from(RECORDS);
        text.push_str(&base32(&bytes));
        text
    }

    /// The mesh whose records they are.
    pub fn mesh(&self) -> MeshId {
        self.mesh
    }

    /// The records, in the order to insert them.
    pub fn records(&self) -> impl Iterator<Item = &[u8]> {
        self.records.iter().map(Vec::as_slice)
    }
}

/// The length of the text of an admission of `records`.
fn text_len(records: &[Vec<u8>]) -> usize {
    let body = records
        .iter()
        .map(|r| r.len().saturating_add(2))
        .fold(2usize, usize::saturating_add);
    ADMISSION
        .len()
        .saturating_add(body.div_ceil(5).saturating_mul(8))
}

/// A `u16`, big-endian, and the bytes after it.
fn take_u16(bytes: &[u8]) -> Result<(u16, &[u8]), BadText> {
    match bytes.split_first_chunk::<2>() {
        Some((n, rest)) => Ok((u16::from_be_bytes(*n), rest)),
        None => Err(BadText::Shape),
    }
}

fn bad_record(r: &Refused) -> BadText {
    BadText::Record(crate::access::reason(r))
}

const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// RFC 4648 base32 of `bytes`, upper case, no padding; the spare bits of the last character are
/// zero. As the node's texts have it today, copied rather than shared (a few lines).
fn base32(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(5).saturating_mul(8));
    let (mut acc, mut bits) = (0u16, 0u32);
    for &b in bytes {
        acc = (acc << 8) | u16::from(b);
        bits = bits.saturating_add(8);
        while bits >= 5 {
            bits = bits.saturating_sub(5);
            let k = usize::from((acc >> bits) & 31);
            out.push(char::from(ALPHABET.get(k).copied().unwrap_or(b'A')));
        }
        acc &= low_bits(bits);
    }
    if bits > 0 {
        let k = usize::from((acc << (5u32.saturating_sub(bits))) & 31);
        out.push(char::from(ALPHABET.get(k).copied().unwrap_or(b'A')));
    }
    out
}

/// The bytes of a canonical base32 text: refused for a character outside the alphabet, a length
/// no byte string encodes to, or spare bits that are not zero.
fn unbase32(text: &str) -> Result<Vec<u8>, BadText> {
    let mut out = Vec::with_capacity(text.len().saturating_mul(5) / 8);
    let (mut acc, mut bits) = (0u16, 0u32);
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c.saturating_sub(b'A'),
            b'2'..=b'7' => c.saturating_sub(b'2').saturating_add(26),
            _ => return Err(BadText::Base32),
        };
        acc = (acc << 5) | u16::from(value);
        bits = bits.saturating_add(5);
        if bits >= 8 {
            bits = bits.saturating_sub(8);
            out.push(((acc >> bits) & 0xff) as u8);
            acc &= low_bits(bits);
        }
    }
    // A canonical text leaves fewer than five spare bits, all zero.
    if bits < 5 && acc == 0 {
        Ok(out)
    } else {
        Err(BadText::Base32)
    }
}

/// The mask of the lowest `bits` bits (fewer than 16).
fn low_bits(bits: u32) -> u16 {
    u16::MAX.checked_shl(bits).map_or(u16::MAX, |high| !high)
}

/// The length of a join code's owner tag, in bytes.
pub const JOIN_TAG: usize = 10;

/// The owner tag of a join code (decision 0090; `spec/credentials.md`, section 7): the first
/// [`JOIN_TAG`] bytes of SHA-256 over its domain, the code's one-time `secret` and the owner's
/// public key. The secret salts it, so that a code names no key to one who does not already hold
/// it, and can only be tested against a key known.
pub fn join_tag(secret: &[u8; 32], owner: &[u8; 32]) -> [u8; JOIN_TAG] {
    use sha2::{Digest as _, Sha256};
    let digest = Sha256::new()
        .chain_update(b"bramble-access join owner tag\0")
        .chain_update(secret)
        .chain_update(owner)
        .finalize();
    let mut tag = [0u8; JOIN_TAG];
    for (t, d) in tag.iter_mut().zip(digest.iter()) {
        *t = *d;
    }
    tag
}
