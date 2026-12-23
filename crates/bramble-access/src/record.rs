//! Records (`spec/records.md`, sections 2 to 4): the envelope (COSE_Sign1 of profile 1), the
//! texts, the claims, and what each kind holds.
//!
//! One type, [`Claims`], holds a record's claims whatever its kind; [`Claims::check`] says which
//! a kind must and may hold, so that a record of any kind is one closed map. The decoder takes
//! only the profile's bytes and the kinds' shapes; the encoder writes only them, so a record
//! decoded and encoded again is the bytes it arrived as.

use alloc::borrow::ToOwned as _;
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest as _, Sha256};

use crate::cbor::{Bad, Dec, Enc, MAX_RECORD, encoded};
use crate::hook::{Sign, Via};
use crate::hpke::TAG;
use crate::model::{
    Action, Conditions, GrantTerms, Kind, MeshId, PrincipalId, Rate, RecordId, Resource,
    ResourceId, ScopeId, Scoping, SystemKind, Target, is_word,
};

/// The external data's text of profile 1 (`spec/records.md`, section 2).
const PROFILE_TEXT: &[u8] = b"bramble-access record v1\0";

/// The protected header of profile 1 without its `kid`: `{1: -19, 4: h'<32>'}`.
const PROTECTED_HEAD: [u8; 6] = [0xa2, 0x01, 0x32, 0x04, 0x58, 0x20];

/// A record's kind (`spec/records.md`, section 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum RecordKind {
    Seed,
    Membership,
    Statement,
    Binding,
    Name,
    GroupMember,
    Grant,
    Delegation,
    TakingBack,
    SealingKey,
    SecretVersion,
    Invite,
    Context,
    Instance,
    Sealed,
}

impl RecordKind {
    const ALL: [RecordKind; 15] = [
        RecordKind::Seed,
        RecordKind::Membership,
        RecordKind::Statement,
        RecordKind::Binding,
        RecordKind::Name,
        RecordKind::GroupMember,
        RecordKind::Grant,
        RecordKind::Delegation,
        RecordKind::TakingBack,
        RecordKind::SealingKey,
        RecordKind::SecretVersion,
        RecordKind::Invite,
        RecordKind::Context,
        RecordKind::Instance,
        RecordKind::Sealed,
    ];

    pub(crate) fn number(self) -> u64 {
        match self {
            RecordKind::Seed => 1,
            RecordKind::Membership => 2,
            RecordKind::Statement => 3,
            RecordKind::Binding => 4,
            RecordKind::Name => 5,
            RecordKind::GroupMember => 6,
            RecordKind::Grant => 7,
            RecordKind::Delegation => 8,
            RecordKind::TakingBack => 9,
            RecordKind::SealingKey => 10,
            RecordKind::SecretVersion => 11,
            RecordKind::Invite => 13,
            RecordKind::Context => 14,
            RecordKind::Instance => 15,
            RecordKind::Sealed => 16,
        }
    }

    /// The kind a number names.
    fn from_number(n: u64) -> Option<RecordKind> {
        RecordKind::ALL.into_iter().find(|k| k.number() == n)
    }

    /// Whether records of this kind are in the record set (`spec/records.md`, section 4).
    pub(crate) fn in_set(self) -> bool {
        !matches!(
            self,
            RecordKind::Invite | RecordKind::Context | RecordKind::Instance | RecordKind::Sealed
        )
    }
}

/// A principal as a record writes it: of this mesh (`hex`), or of another (`hex/hex`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Who {
    pub(crate) mesh: Option<MeshId>,
    pub(crate) id: PrincipalId,
}

impl Who {
    /// A principal of this mesh.
    pub(crate) fn local(id: PrincipalId) -> Who {
        Who { mesh: None, id }
    }
}

/// A grant's subject as a record writes it (`spec/records.md`, section 3, "Texts").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum SubjectText {
    Who(Who),
    Group([u8; 32]),
    Services(ScopeId),
    Members,
    Authenticated,
    Anyone,
}

/// A key a record binds (`cnf`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum CoseKey {
    Ed25519([u8; 32]),
    X25519([u8; 32]),
}

/// What a statement states, or a name record moves (`stated`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Stated {
    /// The kind's word.
    pub(crate) kind: SystemKind,
    /// Its scope, for the kinds in a scope.
    pub(crate) scope: Option<ScopeId>,
    /// The first name (a statement), or the name moved (a name record).
    pub(crate) name: String,
    /// The thing a name record moves the name to; none in a statement.
    pub(crate) thing: Option<[u8; 32]>,
    /// A secret whose value is made for the occasion: a lease (key 5, `true`, in a statement of a
    /// secret only).
    pub(crate) lease: bool,
}

/// The kinds a statement may state.
pub(crate) fn stateable(kind: SystemKind) -> bool {
    use SystemKind as K;
    matches!(
        kind,
        K::User | K::Service | K::Scope | K::Group | K::Bucket | K::Secret | K::Set | K::Profile
    )
}

/// The caller a context or an instance statement names (`act`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Act {
    pub(crate) instance: Option<String>,
    /// Absent in a context of a request that names nobody (`anyone`).
    pub(crate) caller: Option<Who>,
}

/// A record's claims (`spec/records.md`, section 3), whatever its kind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Claims {
    pub(crate) iss: Option<Who>,
    pub(crate) sub: Option<SubjectText>,
    pub(crate) aud: Option<Who>,
    pub(crate) exp: Option<u64>,
    pub(crate) nbf: Option<u64>,
    pub(crate) iat: Option<u64>,
    pub(crate) cti: Option<Vec<u8>>,
    pub(crate) cnf: Option<CoseKey>,
    pub(crate) kind: Option<RecordKind>,
    pub(crate) parents: Option<Vec<RecordId>>,
    pub(crate) actions: Option<BTreeSet<Action>>,
    pub(crate) target: Option<Target>,
    pub(crate) conditions: Option<Conditions>,
    pub(crate) terms: Option<GrantTerms>,
    pub(crate) ends: Option<Vec<RecordId>>,
    pub(crate) stated: Option<Stated>,
    pub(crate) invite: Option<Vec<u8>>,
    pub(crate) act: Option<Act>,
    pub(crate) may_act: Option<Who>,
    pub(crate) under: Option<RecordId>,
    pub(crate) seal: Option<Seal>,
    pub(crate) version: Option<VersionClaim>,
}

/// A secret version's claim `version` (`spec/records.md`, section 4, kind 11): its number, and
/// the record id of the sealed value (kind 16) it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct VersionClaim {
    /// One more than the highest version of the secret in the record's past; from 1.
    pub(crate) number: u64,
    /// The sealed value's record id.
    pub(crate) value: RecordId,
}

/// A sealed value's claim `seal` (`spec/delivery.md`, section 4): its version, one stanza a
/// recipient, ascending by key, and the value's ciphertext with its tag.
#[derive(Clone, PartialEq, Eq, Default)]
pub(crate) struct Seal {
    pub(crate) version: u64,
    pub(crate) recipients: Vec<Stanza>,
    pub(crate) ciphertext: Vec<u8>,
}

/// One recipient of a sealed value: its sealing key, HPKE's `enc`, and the content key sealed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stanza {
    pub(crate) key: [u8; 32],
    pub(crate) enc: [u8; 32],
    pub(crate) wrapped: [u8; 48],
}

// A ciphertext's bytes are no one's to print: its length only.
impl core::fmt::Debug for Seal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Seal")
            .field("version", &self.version)
            .field("recipients", &self.recipients)
            .field("ciphertext_len", &self.ciphertext.len())
            .finish()
    }
}

// The claim keys (`spec/records.md`, section 3).
const ISS: i64 = 1;
const SUB: i64 = 2;
const AUD: i64 = 3;
const EXP: i64 = 4;
const NBF: i64 = 5;
const IAT: i64 = 6;
const CTI: i64 = 7;
const CNF: i64 = 8;
const KIND: i64 = -65537;
const PARENTS: i64 = -65538;
const ACTIONS: i64 = -65539;
const TARGET: i64 = -65540;
const CONDITIONS: i64 = -65541;
const TERMS: i64 = -65542;
const ENDS: i64 = -65543;
const STATED: i64 = -65544;
const INVITE: i64 = -65545;
const ACT: i64 = -65546;
const MAY_ACT: i64 = -65547;
const UNDER: i64 = -65548;
const SEAL: i64 = -65549;
// -65550 is reserved for `verifier` (`spec/records.md`, section 4, "Reserved, not built").
const VERSION: i64 = -65551;

/// The most bytes a sealed value's value holds (`spec/delivery.md`, section 4): 1 MiB, which no
/// credential a household holds comes near, so that opening one is bounded by what it says.
pub(crate) const MAX_VALUE: usize = 1 << 20;
/// A recipient's stanza's bytes: an array of three byte strings of 32, 32 and 48 bytes.
const STANZA: usize = 119;

// ---------------------------------------------------------------------------------------------
// Texts.

fn hex32(s: &str) -> Option<[u8; 32]> {
    let b = s.as_bytes();
    if b.len() != 64 {
        return None;
    }
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c.wrapping_sub(b'0')),
        b'a'..=b'f' => Some(c.wrapping_sub(b'a').wrapping_add(10)),
        _ => None,
    };
    let mut out = [0u8; 32];
    for (o, pair) in out.iter_mut().zip(b.as_chunks::<2>().0) {
        let [hi, lo] = pair;
        *o = (digit(*hi)? << 4) | digit(*lo)?;
    }
    Some(out)
}

fn who_text(w: &Who) -> String {
    match w.mesh {
        None => crate::model::hex(&w.id.0),
        Some(m) => {
            let mut s = crate::model::hex(&m.0);
            s.push('/');
            s.push_str(&crate::model::hex(&w.id.0));
            s
        }
    }
}

fn parse_who(s: &str) -> Option<Who> {
    match s.split_once('/') {
        None => Some(Who::local(PrincipalId(hex32(s)?))),
        Some((m, id)) => Some(Who {
            mesh: Some(MeshId(hex32(m)?)),
            id: PrincipalId(hex32(id)?),
        }),
    }
}

fn subject_text(s: &SubjectText) -> String {
    match s {
        SubjectText::Who(w) => who_text(w),
        SubjectText::Group(g) => ["group/", &crate::model::hex(g)].concat(),
        SubjectText::Services(s) => ["scope/", &crate::model::hex(&s.0), "/services"].concat(),
        SubjectText::Members => String::from("members"),
        SubjectText::Authenticated => String::from("authenticated"),
        SubjectText::Anyone => String::from("anyone"),
    }
}

fn parse_subject(s: &str) -> Option<SubjectText> {
    Some(match s {
        "members" => SubjectText::Members,
        "authenticated" => SubjectText::Authenticated,
        "anyone" => SubjectText::Anyone,
        _ => {
            if let Some(g) = s.strip_prefix("group/") {
                SubjectText::Group(hex32(g)?)
            } else if let Some(rest) = s.strip_prefix("scope/") {
                SubjectText::Services(ScopeId(hex32(rest.strip_suffix("/services")?)?))
            } else {
                SubjectText::Who(parse_who(s)?)
            }
        }
    })
}

/// An instance's name: 1 to 64 of `a-z 0-9 . -`.
fn is_instance(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'.' || c == b'-')
}

/// An upper-case HTTP method: 1 to 32 of `A-Z`.
fn is_method(s: &str) -> bool {
    (1..=32).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_uppercase())
}

/// A lower-case HTTP field name: 1 to 64 of RFC 9110's token characters, no upper case.
fn is_field(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || b"!#$%&'*+-.^_`|~".contains(&c)
        })
}

fn action_word(a: &Action) -> &str {
    match a {
        Action::Discover => "discover",
        Action::Connect => "connect",
        Action::Invoke => "invoke",
        Action::Read => "read",
        Action::Write => "write",
        Action::Delete => "delete",
        Action::Manage => "manage",
        Action::Grant => "grant",
        Action::Own(w) => w,
    }
}

// ---------------------------------------------------------------------------------------------
// Encoding.

/// Writes items in the bytewise order of their encodings: an ascending array.
fn ascending(e: &mut Enc, mut items: Vec<Vec<u8>>) {
    items.sort();
    items.dedup();
    e.array(items.len());
    for i in items {
        e.raw(&i);
    }
}

fn enc_kind(e: &mut Enc, k: &Kind) {
    match k {
        Kind::System(k) => e.text(k.word()),
        Kind::App { service, word } => {
            e.array(2);
            e.bytes(&service.0);
            e.text(word);
        }
    }
}

pub(crate) fn enc_target(e: &mut Enc, t: &Target) {
    match t {
        Target::Kind(k) => {
            e.map(1);
            e.uint(2);
            enc_kind(e, k);
        }
        Target::KindIn(s, k) => {
            e.map(2);
            e.uint(1);
            e.bytes(&s.0);
            e.uint(2);
            enc_kind(e, k);
        }
        Target::Scope(s) => {
            e.map(1);
            e.uint(1);
            e.bytes(&s.0);
        }
        Target::Resource(r) => {
            let n = count(&[true, true, r.scope.is_some(), r.sub.is_some()]);
            e.map(n);
            if let Some(s) = r.scope {
                e.uint(1);
                e.bytes(&s.0);
            }
            e.uint(2);
            enc_kind(e, &r.kind);
            e.uint(3);
            match &r.id {
                ResourceId::Bytes(b) => e.bytes(b),
                ResourceId::Text(t) => e.text(t),
            }
            if let Some(sub) = &r.sub {
                e.uint(4);
                e.text(sub);
            }
        }
    }
}

fn enc_conditions(e: &mut Enc, c: &Conditions) {
    let n = [
        c.fresh.is_some(),
        c.rate.is_some(),
        c.via.is_some(),
        c.methods.is_some(),
        c.toward.is_some(),
        c.image.is_some(),
        c.replicas.is_some(),
        c.count.is_some(),
    ]
    .into_iter()
    .filter(|p| *p)
    .count();
    e.map(n);
    if let Some(f) = c.fresh {
        e.uint(1);
        e.uint(f);
    }
    if let Some(r) = c.rate {
        e.uint(2);
        e.array(2);
        e.uint(u64::from(r.n));
        e.uint(u64::from(r.period_s));
    }
    if let Some(v) = &c.via {
        e.uint(3);
        ascending(e, v.iter().map(|v| encoded(|e| e.text(v.word()))).collect());
    }
    if let Some(m) = &c.methods {
        e.uint(4);
        ascending(e, m.iter().map(|m| encoded(|e| e.text(m))).collect());
    }
    if let Some(t) = &c.toward {
        e.uint(5);
        enc_target(e, t);
    }
    if let Some(i) = &c.image {
        e.uint(7);
        ascending(e, i.iter().map(|h| encoded(|e| e.bytes(h))).collect());
    }
    if let Some(r) = c.replicas {
        e.uint(8);
        e.uint(u64::from(r));
    }
    if let Some(n) = c.count {
        e.uint(9);
        e.uint(u64::from(n));
    }
}

fn enc_terms(e: &mut Enc, t: &GrantTerms) {
    let n = [t.field.is_some(), t.wait.is_some(), t.body.is_some()]
        .into_iter()
        .filter(|p| *p)
        .count();
    e.map(n);
    if let Some(f) = &t.field {
        e.uint(1);
        e.text(f);
    }
    if let Some(w) = t.wait {
        e.uint(2);
        e.uint(w);
    }
    if let Some(b) = t.body {
        e.uint(3);
        e.uint(b);
    }
}

fn enc_key(e: &mut Enc, k: &CoseKey) {
    let (crv, x) = match k {
        CoseKey::Ed25519(x) => (6, x),
        CoseKey::X25519(x) => (4, x),
    };
    e.map(1);
    e.uint(1);
    e.map(3);
    e.uint(1);
    e.uint(1);
    e.int(-1);
    e.uint(crv);
    e.int(-2);
    e.bytes(x);
}

fn enc_ids(e: &mut Enc, ids: &[RecordId]) {
    ascending(e, ids.iter().map(|i| encoded(|e| e.bytes(&i.0))).collect());
}

impl Claims {
    /// The claims' encoding: the payload.
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut e = Enc::default();
        let present = [
            self.iss.is_some(),
            self.sub.is_some(),
            self.aud.is_some(),
            self.exp.is_some(),
            self.nbf.is_some(),
            self.iat.is_some(),
            self.cti.is_some(),
            self.cnf.is_some(),
            self.kind.is_some(),
            self.parents.is_some(),
            self.actions.is_some(),
            self.target.is_some(),
            self.conditions.is_some(),
            self.terms.is_some(),
            self.ends.is_some(),
            self.stated.is_some(),
            self.invite.is_some(),
            self.act.is_some(),
            self.may_act.is_some(),
            self.under.is_some(),
            self.seal.is_some(),
            self.version.is_some(),
        ];
        e.map(present.into_iter().filter(|p| *p).count());
        if let Some(w) = &self.iss {
            e.uint(1);
            e.text(&who_text(w));
        }
        if let Some(s) = &self.sub {
            e.uint(2);
            e.text(&subject_text(s));
        }
        if let Some(w) = &self.aud {
            e.uint(3);
            e.text(&who_text(w));
        }
        for (key, t) in [(4, self.exp), (5, self.nbf), (6, self.iat)] {
            if let Some(t) = t {
                e.uint(key);
                e.uint(t);
            }
        }
        if let Some(c) = &self.cti {
            e.uint(7);
            e.bytes(c);
        }
        if let Some(k) = &self.cnf {
            e.uint(8);
            enc_key(&mut e, k);
        }
        if let Some(k) = self.kind {
            e.int(KIND);
            e.uint(k.number());
        }
        if let Some(p) = &self.parents {
            e.int(PARENTS);
            enc_ids(&mut e, p);
        }
        if let Some(a) = &self.actions {
            e.int(ACTIONS);
            ascending(
                &mut e,
                a.iter()
                    .map(|a| encoded(|e| e.text(action_word(a))))
                    .collect(),
            );
        }
        if let Some(t) = &self.target {
            e.int(TARGET);
            enc_target(&mut e, t);
        }
        if let Some(c) = &self.conditions {
            e.int(CONDITIONS);
            enc_conditions(&mut e, c);
        }
        if let Some(t) = &self.terms {
            e.int(TERMS);
            enc_terms(&mut e, t);
        }
        if let Some(ends) = &self.ends {
            e.int(ENDS);
            enc_ids(&mut e, ends);
        }
        if let Some(s) = &self.stated {
            e.int(STATED);
            let n = count(&[true, true, s.scope.is_some(), s.thing.is_some(), s.lease]);
            e.map(n);
            e.uint(1);
            e.text(s.kind.word());
            if let Some(scope) = s.scope {
                e.uint(2);
                e.bytes(&scope.0);
            }
            e.uint(3);
            e.text(&s.name);
            if let Some(t) = s.thing {
                e.uint(4);
                e.bytes(&t);
            }
            if s.lease {
                e.uint(5);
                e.bool(true);
            }
        }
        if let Some(i) = &self.invite {
            e.int(INVITE);
            e.bytes(i);
        }
        if let Some(a) = &self.act {
            e.int(ACT);
            e.map(count(&[a.instance.is_some(), a.caller.is_some()]));
            if let Some(i) = &a.instance {
                e.uint(1);
                e.text(i);
            }
            if let Some(w) = &a.caller {
                e.uint(2);
                e.text(&who_text(w));
            }
        }
        if let Some(w) = &self.may_act {
            e.int(MAY_ACT);
            e.text(&who_text(w));
        }
        if let Some(u) = &self.under {
            e.int(UNDER);
            e.bytes(&u.0);
        }
        if let Some(s) = &self.seal {
            e.int(SEAL);
            e.array(3);
            e.uint(s.version);
            e.array(s.recipients.len());
            for r in &s.recipients {
                e.array(3);
                e.bytes(&r.key);
                e.bytes(&r.enc);
                e.bytes(&r.wrapped);
            }
            e.bytes(&s.ciphertext);
        }
        if let Some(v) = &self.version {
            e.int(VERSION);
            e.array(2);
            e.uint(v.number);
            e.bytes(&v.value.0);
        }
        e.out
    }
}

// ---------------------------------------------------------------------------------------------
// Decoding.

/// The claim `seal`: `[version ≥ 1, [+ [key, enc, wrapped]] ascending by key, ciphertext]`, each
/// length exact, the value at most [`MAX_VALUE`] bytes.
fn dec_seal(d: &mut Dec<'_>) -> Result<Seal, Bad> {
    if d.array()? != 3 {
        return Err(Bad::Shape);
    }
    let version = d.uint()?;
    if version == 0 {
        return Err(Bad::Shape);
    }
    // Each stanza's encoding begins with its key, so their bytewise order is the keys'.
    let recipients = d.ascending(|d| {
        if d.array()? != 3 {
            return Err(Bad::Shape);
        }
        let r = Stanza {
            key: d.bytes_n()?,
            enc: d.bytes_n()?,
            wrapped: d.bytes_n()?,
        };
        d.end();
        Ok(r)
    })?;
    if recipients.is_empty() {
        return Err(Bad::Shape);
    }
    let ciphertext = d.bytes()?;
    match ciphertext.len().checked_sub(TAG) {
        None => return Err(Bad::Shape),
        Some(n) if n > MAX_VALUE => return Err(Bad::Long),
        Some(_) => {}
    }
    d.end();
    Ok(Seal {
        version,
        recipients,
        ciphertext: ciphertext.to_vec(),
    })
}

/// The claim `version`: `[number ≥ 1, the sealed value's record id]`.
fn dec_version(d: &mut Dec<'_>) -> Result<VersionClaim, Bad> {
    if d.array()? != 2 {
        return Err(Bad::Shape);
    }
    let number = d.uint()?;
    if number == 0 {
        return Err(Bad::Shape);
    }
    let value = RecordId(d.bytes_n()?);
    d.end();
    Ok(VersionClaim { number, value })
}

fn dec_who(d: &mut Dec<'_>) -> Result<Who, Bad> {
    parse_who(d.text()?).ok_or(Bad::Text)
}

/// A target map (`spec/records.md`, section 3, "A target").
pub(crate) fn dec_target(d: &mut Dec<'_>) -> Result<Target, Bad> {
    let (mut scope, mut kind, mut id, mut sub) = (None, None, None, None);
    d.closed_map(|d, key| {
        match key {
            1 => scope = Some(ScopeId(d.bytes_n()?)),
            2 => kind = Some(dec_any_kind(d)?),
            3 => id = Some(dec_id(d)?),
            4 => {
                let s = d.text()?;
                if s.is_empty() {
                    return Err(Bad::Text);
                }
                sub = Some(s.to_owned());
            }
            _ => return Err(Bad::Unknown),
        }
        Ok(())
    })?;
    match (scope, kind, id, sub) {
        (None, Some(k), None, None) => Ok(Target::Kind(k)),
        (Some(s), Some(k), None, None) if k.scoping() != Scoping::None => Ok(Target::KindIn(s, k)),
        (Some(s), None, None, None) => Ok(Target::Scope(s)),
        (scope, Some(kind), Some(id), sub) => {
            let placed = match kind.scoping() {
                Scoping::None => scope.is_none(),
                _ => scope.is_some(),
            };
            if !placed {
                return Err(Bad::Shape);
            }
            Ok(Target::Resource(Resource {
                scope,
                kind,
                id,
                sub,
            }))
        }
        _ => Err(Bad::Shape),
    }
}

/// A kind: a system kind's word, or `[service id, word]`.
fn dec_any_kind(d: &mut Dec<'_>) -> Result<Kind, Bad> {
    match d.peek()? {
        3 => SystemKind::from_word(d.text()?)
            .map(Kind::System)
            .ok_or(Bad::Text),
        4 => {
            if d.array()? != 2 {
                return Err(Bad::Shape);
            }
            let service = PrincipalId(d.bytes_n()?);
            let word = d.text()?;
            if !is_word(word) {
                return Err(Bad::Text);
            }
            d.end();
            Ok(Kind::App {
                service,
                word: word.to_owned(),
            })
        }
        _ => Err(Bad::Shape),
    }
}

/// A resource's id: 32 bytes, or a text.
fn dec_id(d: &mut Dec<'_>) -> Result<ResourceId, Bad> {
    match d.peek()? {
        2 => Ok(ResourceId::Bytes(d.bytes_n()?)),
        3 => {
            let t = d.text()?;
            if t.is_empty() {
                return Err(Bad::Text);
            }
            Ok(ResourceId::Text(t.to_owned()))
        }
        _ => Err(Bad::Shape),
    }
}

fn nonempty<T>(v: Vec<T>) -> Result<Vec<T>, Bad> {
    if v.is_empty() { Err(Bad::Shape) } else { Ok(v) }
}

fn dec_conditions(d: &mut Dec<'_>) -> Result<Conditions, Bad> {
    let mut c = Conditions::default();
    let mut any = false;
    d.closed_map(|d, key| {
        any = true;
        match key {
            1 => c.fresh = Some(d.uint()?),
            2 => {
                if d.array()? != 2 {
                    return Err(Bad::Shape);
                }
                let (n, period_s) = (d.u32()?, d.u32()?);
                d.end();
                if n == 0 || period_s == 0 {
                    return Err(Bad::Shape);
                }
                c.rate = Some(Rate { n, period_s });
            }
            3 => {
                let v = d.ascending(|d| Via::from_word(d.text()?).ok_or(Bad::Text))?;
                c.via = Some(nonempty(v)?.into_iter().collect());
            }
            4 => {
                let m = d.ascending(|d| {
                    let m = d.text()?;
                    if is_method(m) {
                        Ok(m.to_owned())
                    } else {
                        Err(Bad::Text)
                    }
                })?;
                c.methods = Some(nonempty(m)?.into_iter().collect());
            }
            5 => {
                let t = dec_target(d)?;
                if t.kind() != Some(&Kind::System(SystemKind::Destination)) {
                    return Err(Bad::Shape);
                }
                c.toward = Some(t);
            }
            7 => {
                let i = d.ascending(|d| d.bytes_n::<32>())?;
                c.image = Some(nonempty(i)?.into_iter().collect());
            }
            8 => c.replicas = Some(d.u32()?),
            9 => c.count = Some(d.u32()?),
            _ => return Err(Bad::Unknown),
        }
        Ok(())
    })?;
    if any { Ok(c) } else { Err(Bad::Shape) }
}

fn dec_terms(d: &mut Dec<'_>) -> Result<GrantTerms, Bad> {
    let mut t = GrantTerms::default();
    let mut any = false;
    d.closed_map(|d, key| {
        any = true;
        match key {
            1 => {
                let f = d.text()?;
                if !is_field(f) {
                    return Err(Bad::Text);
                }
                t.field = Some(f.to_owned());
            }
            2 => t.wait = Some(d.uint()?),
            3 => t.body = Some(d.uint()?),
            // Key 4 (`seal`) is reserved (`spec/records.md`, section 4): refused as any other. It
            // is encryption at rest's (`spec/later.md`, section 3), not a sealed value's (kind
            // 16): it waits for a box's disks to be sealed, and for where a box's key comes from
            // at its start, which no rung has decided.
            _ => return Err(Bad::Unknown),
        }
        Ok(())
    })?;
    if any { Ok(t) } else { Err(Bad::Shape) }
}

fn dec_key(d: &mut Dec<'_>) -> Result<CoseKey, Bad> {
    let mut key = None;
    d.closed_map(|d, k| {
        if k != 1 {
            return Err(Bad::Unknown);
        }
        let (mut kty, mut crv, mut x) = (None, None, None);
        d.closed_map(|d, k| {
            match k {
                1 => kty = Some(d.uint()?),
                -1 => crv = Some(d.uint()?),
                -2 => x = Some(d.bytes_n::<32>()?),
                _ => return Err(Bad::Unknown),
            }
            Ok(())
        })?;
        key = match (kty, crv, x) {
            (Some(1), Some(6), Some(x)) => Some(CoseKey::Ed25519(x)),
            (Some(1), Some(4), Some(x)) => Some(CoseKey::X25519(x)),
            _ => return Err(Bad::Shape),
        };
        Ok(())
    })?;
    key.ok_or(Bad::Shape)
}

fn dec_ids(d: &mut Dec<'_>) -> Result<Vec<RecordId>, Bad> {
    nonempty(d.ascending(|d| Ok(RecordId(d.bytes_n()?)))?)
}

fn dec_stated(d: &mut Dec<'_>) -> Result<Stated, Bad> {
    let (mut kind, mut scope, mut name, mut thing, mut lease) = (None, None, None, None, false);
    d.closed_map(|d, key| {
        match key {
            1 => kind = Some(SystemKind::from_word(d.text()?).ok_or(Bad::Text)?),
            2 => scope = Some(ScopeId(d.bytes_n()?)),
            3 => {
                let n = d.text()?;
                if !is_word(n) {
                    return Err(Bad::Text);
                }
                name = Some(n.to_owned());
            }
            4 => thing = Some(d.bytes_n()?),
            // Written only as `true`: one spelling of a secret that is not a lease.
            5 => {
                if !d.bool()? {
                    return Err(Bad::Shape);
                }
                lease = true;
            }
            _ => return Err(Bad::Unknown),
        }
        Ok(())
    })?;
    let (Some(kind), Some(name)) = (kind, name) else {
        return Err(Bad::Shape);
    };
    if !stateable(kind) || (kind.scoping() == Scoping::None) != scope.is_none() {
        return Err(Bad::Shape);
    }
    if lease && kind != SystemKind::Secret {
        return Err(Bad::Shape);
    }
    Ok(Stated {
        kind,
        scope,
        name,
        thing,
        lease,
    })
}

impl Claims {
    /// Decodes a payload: one closed map of claims, nothing after it.
    pub(crate) fn decode(payload: &[u8]) -> Result<Claims, Bad> {
        let mut d = Dec::new(payload);
        let mut c = Claims::default();
        d.closed_map(|d, key| {
            match key {
                ISS => c.iss = Some(dec_who(d)?),
                SUB => c.sub = Some(parse_subject(d.text()?).ok_or(Bad::Text)?),
                AUD => c.aud = Some(dec_who(d)?),
                EXP => c.exp = Some(d.time()?),
                NBF => c.nbf = Some(d.time()?),
                IAT => c.iat = Some(d.time()?),
                CTI => {
                    let b = d.bytes()?;
                    if b.len() != 16 && b.len() != 32 {
                        return Err(Bad::Shape);
                    }
                    c.cti = Some(b.to_vec());
                }
                CNF => c.cnf = Some(dec_key(d)?),
                KIND => {
                    c.kind = Some(RecordKind::from_number(d.uint()?).ok_or(Bad::Unknown)?);
                }
                PARENTS => c.parents = Some(dec_ids(d)?),
                ACTIONS => {
                    let a = d.ascending(|d| Action::parse(d.text()?).ok_or(Bad::Text))?;
                    c.actions = Some(nonempty(a)?.into_iter().collect());
                }
                TARGET => c.target = Some(dec_target(d)?),
                CONDITIONS => c.conditions = Some(dec_conditions(d)?),
                TERMS => c.terms = Some(dec_terms(d)?),
                ENDS => c.ends = Some(dec_ids(d)?),
                STATED => c.stated = Some(dec_stated(d)?),
                INVITE => c.invite = Some(d.bytes()?.to_vec()),
                ACT => {
                    let (mut instance, mut caller) = (None, None);
                    d.closed_map(|d, k| {
                        match k {
                            1 => {
                                let i = d.text()?;
                                if !is_instance(i) {
                                    return Err(Bad::Text);
                                }
                                instance = Some(i.to_owned());
                            }
                            2 => caller = Some(dec_who(d)?),
                            _ => return Err(Bad::Unknown),
                        }
                        Ok(())
                    })?;
                    c.act = Some(Act { instance, caller });
                }
                MAY_ACT => c.may_act = Some(dec_who(d)?),
                UNDER => c.under = Some(RecordId(d.bytes_n()?)),
                SEAL => c.seal = Some(dec_seal(d)?),
                VERSION => c.version = Some(dec_version(d)?),
                _ => return Err(Bad::Unknown),
            }
            Ok(())
        })?;
        d.finish()?;
        Ok(c)
    }

    /// Whether the claims are what their kind must and may hold (`spec/records.md`, section 4),
    /// in the mesh `mesh` (none for a seed): every principal of this mesh written as one, never
    /// as `<this mesh>/<id>`.
    pub(crate) fn check(&self, mesh: Option<MeshId>) -> Result<RecordKind, Bad> {
        use RecordKind as R;
        let kind = self.kind.ok_or(Bad::Shape)?;
        // Which claims are present, as bits in the order of the table.
        let has = [
            self.iss.is_some(),
            self.sub.is_some(),
            self.aud.is_some(),
            self.exp.is_some(),
            self.nbf.is_some(),
            self.iat.is_some(),
            self.cti.is_some(),
            self.cnf.is_some(),
            self.parents.is_some(),
            self.actions.is_some(),
            self.target.is_some(),
            self.conditions.is_some(),
            self.terms.is_some(),
            self.ends.is_some(),
            self.stated.is_some(),
            self.invite.is_some(),
            self.act.is_some(),
            self.may_act.is_some(),
            self.under.is_some(),
            self.seal.is_some(),
            self.version.is_some(),
        ];
        let present = has
            .iter()
            .enumerate()
            .filter(|(_, p)| **p)
            .fold(0u32, |m, (i, _)| m | (1u32 << i));
        const I: u32 = 1 << 0;
        const S: u32 = 1 << 1;
        const AU: u32 = 1 << 2;
        const E: u32 = 1 << 3;
        const N: u32 = 1 << 4;
        const T: u32 = 1 << 5;
        const C: u32 = 1 << 6;
        const K: u32 = 1 << 7;
        const P: u32 = 1 << 8;
        const A: u32 = 1 << 9;
        const G: u32 = 1 << 10;
        const CO: u32 = 1 << 11;
        const TE: u32 = 1 << 12;
        const EN: u32 = 1 << 13;
        const ST: u32 = 1 << 14;
        const IN: u32 = 1 << 15;
        const AC: u32 = 1 << 16;
        const M: u32 = 1 << 17;
        const U: u32 = 1 << 18;
        const SE: u32 = 1 << 19;
        const V: u32 = 1 << 20;
        let (required, optional) = match kind {
            R::Seed => (K | C, 0),
            R::Membership => (I | P | S | K, IN | T | C),
            R::Statement => (I | P | ST, T | C),
            R::Binding => (I | P | S | K, E | T | C),
            R::Name => (I | P | ST, T | C),
            R::GroupMember => (I | P | S | G, T | C),
            R::Grant => (I | P | S | A | G, CO | TE | E | N | T | C),
            R::Delegation => (I | P | M | A | G | E, CO | TE | N | U | T | C),
            R::TakingBack => (I | P | EN, 0),
            R::SealingKey => (I | P | K, T | C),
            R::SecretVersion => (I | P | G | V, T | C),
            R::Invite => (I | P | C, T),
            R::Context => (I | AU | E | T | C | AC | P, S | U),
            R::Instance => (I | S | K | AC | E | T | P, 0),
            R::Sealed => (I | S | T | P | SE, 0),
        };
        if present & required != required || present & !(required | optional) != 0 {
            return Err(Bad::Unknown);
        }
        // A principal of this mesh has one spelling.
        let foreign_here = |w: &Option<Who>| w.is_some_and(|w| w.mesh.is_some() && w.mesh == mesh);
        let sub_who = match self.sub {
            Some(SubjectText::Who(w)) => Some(w),
            _ => None,
        };
        if foreign_here(&sub_who)
            || foreign_here(&self.may_act)
            || foreign_here(&self.act.as_ref().and_then(|a| a.caller))
        {
            return Err(Bad::Text);
        }
        // Issuers, audiences: principals of this mesh.
        if self.iss.is_some_and(|w| w.mesh.is_some()) || self.aud.is_some_and(|w| w.mesh.is_some())
        {
            return Err(Bad::Text);
        }
        let cti = self.cti.as_ref().map(Vec::len);
        let ed = matches!(self.cnf, Some(CoseKey::Ed25519(_)));
        let local_sub = sub_who.is_some_and(|w| w.mesh.is_none());
        let ok = match kind {
            R::Seed => ed && cti == Some(32),
            R::Membership | R::Binding => ed && local_sub,
            R::Statement => self.stated.as_ref().is_some_and(|s| s.thing.is_none()),
            R::Name => self
                .stated
                .as_ref()
                .is_some_and(|s| s.thing.is_some() && !s.lease),
            R::GroupMember => {
                local_sub
                    && matches!(&self.target, Some(Target::Resource(r))
                        if r.kind == Kind::System(SystemKind::Group)
                            && matches!(r.id, ResourceId::Bytes(_))
                            && r.sub.is_none())
            }
            R::Grant | R::Delegation => true,
            R::TakingBack => true,
            R::SealingKey => matches!(self.cnf, Some(CoseKey::X25519(_))),
            // The secret it is a version of: one stated secret, in its scope, whole.
            R::SecretVersion => matches!(&self.target, Some(Target::Resource(r))
                if r.scope.is_some()
                    && r.kind == Kind::System(SystemKind::Secret)
                    && matches!(r.id, ResourceId::Bytes(_))
                    && r.sub.is_none()),
            R::Invite => cti == Some(16),
            R::Context => {
                // Handed to one instance; a context of nobody names no one it is for.
                let act = self.act.as_ref();
                let nobody = act.is_some_and(|a| a.caller.is_none());
                cti == Some(16)
                    && act.is_some_and(|a| a.instance.is_some())
                    && (!nobody || (self.sub.is_none() && self.under.is_none()))
                    && (self.sub.is_none() || local_or_foreign(self.sub))
                    && within(self.iat, self.exp, 60)
            }
            R::Instance => {
                ed && local_sub
                    && self.act.as_ref().is_some_and(|a| {
                        a.instance.is_some() && a.caller.is_some_and(|w| Some(w) == sub_who)
                    })
                    && within(self.iat, self.exp, 600)
            }
            // The secret it seals is named by its id, as a principal of this mesh is.
            R::Sealed => local_sub,
        };
        if ok { Ok(kind) } else { Err(Bad::Shape) }
    }
}

fn local_or_foreign(s: Option<SubjectText>) -> bool {
    matches!(s, Some(SubjectText::Who(_)))
}

/// Whether `exp` is after `iat` and at most `most` seconds after it.
fn within(iat: Option<u64>, exp: Option<u64>, most: u64) -> bool {
    match (iat, exp) {
        (Some(i), Some(e)) => e > i && e.saturating_sub(i) <= most,
        _ => false,
    }
}

// ---------------------------------------------------------------------------------------------
// The envelope.

/// Why bytes are not a record of this mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Unsealed {
    /// Longer than a record may be.
    TooLarge,
    /// Not the profile's CBOR, or not a COSE_Sign1 array.
    Encoding(Bad),
    /// A protected header of no profile, or an unprotected one that is not empty.
    Header,
    /// The protected header of a profile this box does not know: another algorithm.
    Profile,
    /// Claims that are not what their kind holds.
    Claims(Bad),
    /// A record of no mesh: not a seed, and the box has none.
    NoMesh,
    /// The signature does not hold under `kid`, or `kid` is no valid key.
    Signature,
}

/// A record, opened: its bytes as received, its id, the key that signed it, its claims.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Record {
    pub(crate) bytes: Vec<u8>,
    pub(crate) id: RecordId,
    pub(crate) kid: [u8; 32],
    pub(crate) kind: RecordKind,
    pub(crate) claims: Claims,
}

/// The external data: the profile's text, and the mesh id but for a seed.
fn external(mesh: Option<MeshId>) -> Vec<u8> {
    let mut aad = PROFILE_TEXT.to_vec();
    if let Some(m) = mesh {
        aad.extend_from_slice(&m.0);
    }
    aad
}

fn protected(kid: &[u8; 32]) -> Vec<u8> {
    let mut p = PROTECTED_HEAD.to_vec();
    p.extend_from_slice(kid);
    p
}

/// `ToBeSigned`: `["Signature1", protected, external_aad, payload]` (RFC 9052, section 4.4).
pub(crate) fn to_be_signed(kid: &[u8; 32], mesh: Option<MeshId>, payload: &[u8]) -> Vec<u8> {
    encoded(|e| {
        e.array(4);
        e.text("Signature1");
        e.bytes(&protected(kid));
        e.bytes(&external(mesh));
        e.bytes(payload);
    })
}

/// Whether 32 bytes are a valid key (`docs/protocol.md`, "Keys"): a canonical encoding of a
/// curve point not of small order.
pub(crate) fn valid_key(key: &[u8; 32]) -> bool {
    // p = 2^255 - 19, little-endian.
    let mut p = [0xffu8; 32];
    if let Some(first) = p.first_mut() {
        *first = 0xed;
    }
    if let Some(last) = p.last_mut() {
        *last = 0x7f;
    }
    let mut canonical = false;
    for (i, (&byte, &q)) in key.iter().zip(p.iter()).enumerate().rev() {
        let byte = if i == 31 { byte & 0x7f } else { byte };
        if byte != q {
            canonical = byte < q;
            break;
        }
    }
    canonical && VerifyingKey::from_bytes(key).is_ok_and(|k| !k.is_weak())
}

/// Strict Ed25519 (`docs/protocol.md`, "Signature verification"): `verify_strict` under a
/// valid key.
pub(crate) fn verify(key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
    valid_key(key)
        && VerifyingKey::from_bytes(key)
            .and_then(|k| k.verify_strict(message, &Signature::from_bytes(signature)))
            .is_ok()
}

/// Opens bytes as a record of mesh `mesh` (none while a box holds no seed): decodes the
/// envelope and the claims, checks the kind's shape, verifies the signature under `kid`.
pub(crate) fn open(bytes: &[u8], mesh: Option<MeshId>) -> Result<Record, Unsealed> {
    if bytes.len() > MAX_RECORD {
        return Err(Unsealed::TooLarge);
    }
    open_any(bytes, mesh)
}

/// Opens bytes as a sealed value (kind 16) of mesh `mesh`. Its bound is its own
/// (`spec/delivery.md`, section 4): a value of at most [`MAX_VALUE`] bytes and its tag, 119 bytes
/// a recipient, and the rest within a record's bound; the decoder reads every length against the
/// bytes left, so what it holds is never more than it was handed.
pub(crate) fn open_sealed(bytes: &[u8], mesh: MeshId) -> Result<Record, Unsealed> {
    let r = open_any(bytes, Some(mesh))?;
    let Some(seal) = r
        .claims
        .seal
        .as_ref()
        .filter(|_| r.kind == RecordKind::Sealed)
    else {
        return Err(Unsealed::Claims(Bad::Shape));
    };
    let stanzas = seal.recipients.len().saturating_mul(STANZA);
    let rest = bytes
        .len()
        .saturating_sub(seal.ciphertext.len())
        .saturating_sub(stanzas);
    if rest > MAX_RECORD {
        return Err(Unsealed::TooLarge);
    }
    Ok(r)
}

fn open_any(bytes: &[u8], mesh: Option<MeshId>) -> Result<Record, Unsealed> {
    let mut d = Dec::new(bytes);
    let enc = Unsealed::Encoding;
    if d.array().map_err(enc)? != 4 {
        return Err(Unsealed::Encoding(Bad::Shape));
    }
    let header = d.bytes().map_err(enc)?;
    let kid: [u8; 32] = match header.strip_prefix(&PROTECTED_HEAD[..]) {
        Some(k) => k.try_into().map_err(|_| Unsealed::Header)?,
        None => return Err(other_profile(header)),
    };
    if d.map().map_err(enc)? != 0 {
        return Err(Unsealed::Header);
    }
    d.end();
    let payload = d.bytes().map_err(enc)?;
    let signature: [u8; 64] = d.bytes_n().map_err(enc)?;
    d.end();
    d.finish().map_err(enc)?;
    let claims = Claims::decode(payload).map_err(Unsealed::Claims)?;
    let is_seed = claims.kind == Some(RecordKind::Seed);
    let mesh = if is_seed {
        None
    } else {
        Some(mesh.ok_or(Unsealed::NoMesh)?)
    };
    let kind = claims.check(mesh).map_err(Unsealed::Claims)?;
    if is_seed && claims.cnf != Some(CoseKey::Ed25519(kid)) {
        return Err(Unsealed::Claims(Bad::Shape));
    }
    let tbs = to_be_signed(&kid, mesh, payload);
    if !verify(&kid, &tbs, &signature) && !mutated!(SignatureUnchecked) {
        return Err(Unsealed::Signature);
    }
    Ok(Record {
        bytes: bytes.to_vec(),
        id: RecordId(Sha256::digest(&tbs).into()),
        kid,
        kind,
        claims,
    })
}

/// A protected header that is not profile 1's: of another profile if it is a map whose `alg`
/// is another integer, else of none.
fn other_profile(header: &[u8]) -> Unsealed {
    let mut d = Dec::new(header);
    let mut alg = None;
    let read = d.closed_map(|d, k| {
        match k {
            1 => alg = Some(d.key()?),
            4 => {
                d.bytes()?;
            }
            _ => return Err(Bad::Unknown),
        }
        Ok(())
    });
    match (read, d.finish(), alg) {
        (Ok(()), Ok(()), Some(a)) if a != -19 => Unsealed::Profile,
        _ => Unsealed::Header,
    }
}

/// Signs claims into a record of mesh `mesh` (none for a seed) with `signer`: the bytes a
/// record is carried as.
pub(crate) fn seal(claims: &Claims, mesh: Option<MeshId>, signer: &dyn Sign) -> Vec<u8> {
    let kid = signer.public();
    let payload = claims.encode();
    let tbs = to_be_signed(&kid, mesh, &payload);
    let signature = signer.sign(&tbs);
    encoded(|e| {
        e.array(4);
        e.bytes(&protected(&kid));
        e.map(0);
        e.bytes(&payload);
        e.bytes(&signature);
    })
}

/// How many are true: a map's length from what it holds.
fn count(present: &[bool]) -> usize {
    present.iter().filter(|p| **p).count()
}
