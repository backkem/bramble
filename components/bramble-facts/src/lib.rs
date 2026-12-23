//! Node facts: what a Bramble box says about itself, kept in the shared map under its own
//! owned key, and the one place their bytes are defined.
//!
//! Every box writes one record, [`Facts`], under [`key`]`(its node id)`: the owned key `0x00`,
//! the node id, then `facts`. Only that box may write it (`bramble-state`'s owned keys), and
//! every member holds every box's record. The node writes it when it first counts itself a
//! member, and again whenever what it would write differs from what the map holds. Readers
//! (the store, the reconciler, the front) take [`Facts::decode`] to every value under a key that
//! [`owner_of`] recognises.
//!
//! # What a box may state
//!
//! - Its **site label** ([`Site`], decision 0026): boxes that state the same label are at one
//!   site, and placement spreads copies and replicas over sites.
//! - The **front** field (decision 0030): the box may hold its site's front.
//! - **Runs images** ([`Facts::runs_images`], decision 0070): the box's host lets its node supply
//!   components, so it can run an app whose image is a reference; placement asks such an app
//!   only of boxes that state it.
//! - **Labels** (decision 0031): [`Facts::low_power`], the box runs on a battery or is otherwise
//!   short of power (a phone); [`Facts::ephemeral`], the box comes and goes and may come back
//!   without what it held (a browser tab). A box that states either is **in reserve**
//!   ([`Facts::reserve`]): placement takes it after the boxes of its site that are not, and so
//!   uses it where there is no other. A label makes no second kind of member: a box in reserve
//!   holds copies, runs replicas and holds a front like any other when placement gives it one.
//!
//! - Its **name** ([`Name`], decision 0093): what the box calls itself, for people to read.
//!   Text nobody checked, for a list on a screen and nothing else: nothing finds, addresses,
//!   places on or lets in a box by it, and two boxes may state one name.
//!
//! # Bytes
//!
//! ```text
//!  facts  = version (u8, 2) · count (u8) · field × count
//!  field  = tag (u8) · length (u16, big-endian) · bytes
//!  tag 1  = site: the box's site label (a DNS label, 1 to 63 bytes; decision 0026)
//!  tag 2  = front: no bytes; the box may hold its site's front (decision 0030)
//!  tag 3  = low power: no bytes (decision 0031)
//!  tag 4  = ephemeral: no bytes (decision 0031)
//!  tag 5  = runs images: no bytes; the box runs images by reference (decision 0070)
//!  tag 6  = name: the box's name for people, a [`Name`]'s UTF-8 (1 to 128 bytes; decision 0093)
//! ```
//!
//! Tags 1 to 6 are the fields defined; other tags are kept for what comes next (capacity, more
//! labels). A reader keeps fields it does not know, as bytes, so a box that writes more than a
//! reader understands is still read, and a reader from before a tag keeps that field as bytes.
//! Canonical: tags strictly ascending, nothing after the last field, a site field that is a
//! [`Site`], a front, low power, ephemeral or runs-images field of no bytes; decoding refuses anything
//! else.
//! At most [`MAX_LEN`] bytes.
//!
//! **A name never refuses a record.** A box with no name writes no name field, and an empty one is
//! never written. A name field that is not a [`Name`] reads as no name and its bytes are kept, as
//! an unknown field's are: a reader from before the name takes such a record, and if one that
//! knows it did not, the two would read one box's site and labels differently and place apps and
//! copies differently.
//!
//! Version 1 had a flags byte after the version, whose bit 0 said the box was *intermittent*:
//! never to be chosen at all. Version 2 replaces that flag by the two labels, which do not leave
//! a box out, and drops the byte: every yes-or-no fact is a field. A version 1 record is refused
//! like any other version this crate does not read (decision 0031).
//!
//! ```
//! use bramble_facts::{Facts, Site};
//!
//! let facts = Facts::new();
//! assert_eq!(facts.encode(), [2, 0]);
//! assert_eq!(Facts::decode(&[2, 0]), Ok(facts));
//! assert!(Facts::decode(&[1, 0, 0]).is_err(), "version 1");
//!
//! let home = Facts::new().with_site(Site::new("home").unwrap());
//! assert_eq!(home.encode(), [2, 1, 1, 0, 4, b'h', b'o', b'm', b'e']);
//! assert_eq!(Facts::decode(&home.encode()).unwrap().site().map(Site::as_str), Some("home"));
//!
//! let front = home.with_front();
//! assert_eq!(front.encode(), [2, 2, 1, 0, 4, b'h', b'o', b'm', b'e', 2, 0, 0]);
//! assert!(Facts::decode(&front.encode()).unwrap().front());
//!
//! // A phone at the cabin: low power, so in reserve.
//! let phone = Facts::new().with_site(Site::new("cabin").unwrap()).with_low_power();
//! assert_eq!(phone.encode(), [2, 2, 1, 0, 5, b'c', b'a', b'b', b'i', b'n', 3, 0, 0]);
//! let read = Facts::decode(&phone.encode()).unwrap();
//! assert!(read.low_power() && !read.ephemeral() && read.reserve());
//! ```
#![no_std]
#![deny(missing_docs)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects
    )
)]

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use bramble_keys::NodeId;
pub use bramble_name::Name;

/// The name of the facts record after the owner's prefix.
pub const NAME: &[u8] = b"facts";

/// The only version this crate writes and reads.
pub const VERSION: u8 = 2;

/// The longest record, in bytes: well under the shared map's 16 KiB values.
pub const MAX_LEN: usize = 4096;

/// The tag of the site field.
pub const SITE_TAG: u8 = 1;

/// The tag of the front field: the box may hold its site's front (decision 0030). It has no
/// bytes.
pub const FRONT_TAG: u8 = 2;

/// The tag of the low power label (decision 0031). It has no bytes.
pub const LOW_POWER_TAG: u8 = 3;

/// The tag of the ephemeral label (decision 0031). It has no bytes.
pub const EPHEMERAL_TAG: u8 = 4;

/// The tag of the runs-images field: the box runs images by reference, its host letting its node
/// supply components (decision 0070). It has no bytes.
pub const RUNS_IMAGES_TAG: u8 = 5;

/// The tag of the name field: the box's name for people, a [`Name`]'s UTF-8 (decision 0093).
pub const NAME_TAG: u8 = 6;

/// The longest site label, in bytes (a DNS label's longest).
pub const MAX_SITE: usize = 63;

/// The length of a facts key: the owned-key marker, the node id, the name.
const KEY_LEN: usize = 1 + 32 + NAME.len();

/// The key of `owner`'s facts in the shared map: `0x00`, its node id, `facts`.
pub fn key(owner: &NodeId) -> Vec<u8> {
    let mut key = Vec::with_capacity(KEY_LEN);
    key.push(0);
    key.extend_from_slice(owner.as_bytes());
    key.extend_from_slice(NAME);
    key
}

/// The node id whose facts live under `key`, if `key` is a facts key.
pub fn owner_of(key: &[u8]) -> Option<NodeId> {
    let rest = key.strip_prefix(&[0])?;
    let (id, name) = rest.split_first_chunk::<32>()?;
    (name == NAME).then(|| NodeId::from_bytes(*id).ok())?
}

/// A site label: the name a box gives the place it is at (a home, a cabin), so that placement
/// can spread copies and replicas over places. A DNS label in lower case: 1 to [`MAX_SITE`]
/// bytes of `a-z`, `0-9` and `-`, neither starting nor ending with `-`. Boxes that state the
/// same label are at one site; the label means nothing else.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Site(String);

impl Site {
    /// The label `text`, if it is one.
    pub fn new(text: &str) -> Option<Self> {
        Self::from_bytes(text.as_bytes())
    }

    /// The label whose bytes are `bytes`, if they are one.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let ok = (1..=MAX_SITE).contains(&bytes.len())
            && bytes
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
            && bytes.first() != Some(&b'-')
            && bytes.last() != Some(&b'-');
        // Only ASCII passed, so the bytes are UTF-8.
        let text = core::str::from_utf8(bytes).ok().filter(|_| ok)?;
        Some(Site(String::from(text)))
    }

    /// The label as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The label's bytes, as the record holds them.
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl fmt::Debug for Site {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Site({})", self.0)
    }
}

impl fmt::Display for Site {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a box says about itself.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Facts {
    site: Option<Site>,
    front: bool,
    low_power: bool,
    ephemeral: bool,
    runs_images: bool,
    name: Option<Name>,
    /// Fields this reader makes nothing of, by tag, kept as they came: those of later versions,
    /// and under [`NAME_TAG`], while `name` is none, a name field that is not a [`Name`]. Never
    /// holds another tag this crate defines.
    others: BTreeMap<u8, Vec<u8>>,
}

impl Facts {
    /// The facts of a box that states nothing: no site, no front, no label.
    pub fn new() -> Self {
        Self::default()
    }

    /// The same facts, stating that the box is at `site`.
    pub fn with_site(mut self, site: Site) -> Self {
        self.site = Some(site);
        self
    }

    /// The same facts, stating that the box may hold its site's front: its host puts it on its
    /// site's LAN with an edge on which it can take a second address and MAC, and it runs the
    /// layer 7 router (decision 0030).
    pub fn with_front(mut self) -> Self {
        self.front = true;
        self
    }

    /// The same facts, stating the low power label: the box runs on a battery or is otherwise
    /// short of power, so work placed on it costs more than on a box on mains (a phone).
    pub fn with_low_power(mut self) -> Self {
        self.low_power = true;
        self
    }

    /// The same facts, stating the ephemeral label: the box comes and goes, and may come back
    /// without what it held (a browser tab, whose page can be closed and its storage cleared).
    pub fn with_ephemeral(mut self) -> Self {
        self.ephemeral = true;
        self
    }

    /// The same facts, stating that the box runs images by reference: its host lets its node
    /// supply components it read from the store (decision 0070). Placement asks an app by
    /// reference only of boxes that state it; it is a hint, not a promise: a box that states it
    /// and cannot run the image fails as any replica does, and the others stand in.
    pub fn with_runs_images(mut self) -> Self {
        self.runs_images = true;
        self
    }

    /// The same facts, stating `name` as the box's name for people, or stating none.
    pub fn with_name(mut self, name: Option<Name>) -> Self {
        self.others.remove(&NAME_TAG);
        self.name = name;
        self
    }

    /// The name the box states, if it states one: for a list a person reads, and nothing else.
    pub fn name(&self) -> Option<&Name> {
        self.name.as_ref()
    }

    /// Whether the box states that it runs images by reference.
    pub fn runs_images(&self) -> bool {
        self.runs_images
    }

    /// Whether the box says it may hold its site's front.
    pub fn front(&self) -> bool {
        self.front
    }

    /// Whether the box states the low power label.
    pub fn low_power(&self) -> bool {
        self.low_power
    }

    /// Whether the box states the ephemeral label.
    pub fn ephemeral(&self) -> bool {
        self.ephemeral
    }

    /// Whether the box is in reserve: it states a label (low power or ephemeral), so placement
    /// takes it after the boxes of its site that state none, and the front's ranking after
    /// every box that states none (decision 0031).
    pub fn reserve(&self) -> bool {
        self.low_power || self.ephemeral
    }

    /// The site the box says it is at, if it says one.
    pub fn site(&self) -> Option<&Site> {
        self.site.as_ref()
    }

    /// The record's bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut fields: BTreeMap<u8, &[u8]> = self
            .others
            .iter()
            .map(|(tag, bytes)| (*tag, bytes.as_slice()))
            .collect();
        if let Some(site) = &self.site {
            fields.insert(SITE_TAG, site.as_bytes());
        }
        if let Some(name) = &self.name {
            fields.insert(NAME_TAG, name.as_bytes());
        }
        for (tag, stated) in [
            (FRONT_TAG, self.front),
            (LOW_POWER_TAG, self.low_power),
            (EPHEMERAL_TAG, self.ephemeral),
            (RUNS_IMAGES_TAG, self.runs_images),
        ] {
            if stated {
                fields.insert(tag, &[]);
            }
        }
        let mut out = Vec::with_capacity(2);
        out.push(VERSION);
        // `decode` keeps at most 255 fields of at most `MAX_LEN` bytes, and a site is short.
        out.push(u8::try_from(fields.len()).unwrap_or(u8::MAX));
        for (tag, bytes) in fields.iter().take(usize::from(u8::MAX)) {
            out.push(*tag);
            let len = u16::try_from(bytes.len()).unwrap_or(u16::MAX);
            out.extend_from_slice(&len.to_be_bytes());
            out.extend(bytes.iter().take(usize::from(len)));
        }
        out
    }

    /// Reads a record. Refuses another version, tags out of order, a site field that is not a
    /// [`Site`], a front, low power, ephemeral or runs-images field with bytes, a short or long
    /// record; never panics.
    pub fn decode(bytes: &[u8]) -> Result<Self, Malformed> {
        if bytes.len() > MAX_LEN {
            return Err(Malformed);
        }
        let [version, count, rest @ ..] = bytes else {
            return Err(Malformed);
        };
        let mut rest: &[u8] = rest;
        if *version != VERSION {
            return Err(Malformed);
        }
        let mut facts = Facts::new();
        let mut last: Option<u8> = None;
        for _ in 0..*count {
            let [tag, hi, lo, tail @ ..] = rest else {
                return Err(Malformed);
            };
            if last.is_some_and(|l| l >= *tag) {
                return Err(Malformed);
            }
            let len = usize::from(u16::from_be_bytes([*hi, *lo]));
            if tail.len() < len {
                return Err(Malformed);
            }
            let (field, tail) = tail.split_at(len);
            let flag = match *tag {
                SITE_TAG => {
                    facts.site = Some(Site::from_bytes(field).ok_or(Malformed)?);
                    None
                }
                FRONT_TAG => Some(&mut facts.front),
                LOW_POWER_TAG => Some(&mut facts.low_power),
                EPHEMERAL_TAG => Some(&mut facts.ephemeral),
                RUNS_IMAGES_TAG => Some(&mut facts.runs_images),
                NAME_TAG => {
                    facts.name = Name::from_bytes(field);
                    if facts.name.is_none() {
                        facts.others.insert(NAME_TAG, field.to_vec());
                    }
                    None
                }
                _ => {
                    facts.others.insert(*tag, field.to_vec());
                    None
                }
            };
            if let Some(flag) = flag {
                if !field.is_empty() {
                    return Err(Malformed);
                }
                *flag = true;
            }
            last = Some(*tag);
            rest = tail;
        }
        if !rest.is_empty() {
            return Err(Malformed);
        }
        Ok(facts)
    }
}

impl fmt::Debug for Facts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Facts")
            .field("site", &self.site)
            .field("front", &self.front)
            .field("low_power", &self.low_power)
            .field("ephemeral", &self.ephemeral)
            .field("runs_images", &self.runs_images)
            .field("name", &self.name)
            .field("unknown_fields", &self.others.len())
            .finish()
    }
}

/// A record that is not facts of a version this crate reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed;

impl fmt::Display for Malformed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a facts record of version 2")
    }
}

impl core::error::Error for Malformed {}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use alloc::vec;
    use bramble_keys::SecretKey;
    use proptest::prelude::*;

    #[test]
    fn golden_vectors() {
        assert_eq!(Facts::new().encode(), vec![2, 0]);
        // A site: tag 1, its length, its bytes.
        let cabin = Facts::new().with_site(Site::new("cabin-2").unwrap());
        assert_eq!(
            cabin.encode(),
            vec![2, 1, 1, 0, 7, b'c', b'a', b'b', b'i', b'n', b'-', b'2']
        );
        // A later writer's fields are kept and written back unchanged, around the site.
        let later = [2, 3, 1, 0, 1, b'a', 7, 0, 2, 9, 9, 8, 0, 0];
        let facts = Facts::decode(&later).unwrap();
        assert!(!facts.reserve());
        assert_eq!(facts.site().map(Site::as_str), Some("a"));
        assert_eq!(facts.encode(), later.to_vec());
        // The front field: tag 2 and no bytes, after the site.
        let front = Facts::new().with_front();
        assert_eq!(front.encode(), vec![2, 1, 2, 0, 0]);
        let both = Facts::new()
            .with_site(Site::new("cabin").unwrap())
            .with_front();
        assert_eq!(
            both.encode(),
            vec![2, 2, 1, 0, 5, b'c', b'a', b'b', b'i', b'n', 2, 0, 0]
        );
        assert!(Facts::decode(&both.encode()).unwrap().front());
        // The labels: tags 3 and 4, no bytes.
        assert_eq!(Facts::new().with_low_power().encode(), vec![2, 1, 3, 0, 0]);
        assert_eq!(Facts::new().with_ephemeral().encode(), vec![2, 1, 4, 0, 0]);
        // Runs images: tag 5, no bytes (decision 0070); with bytes it is refused.
        let runs = Facts::new().with_runs_images();
        assert_eq!(runs.encode(), vec![2, 1, 5, 0, 0]);
        assert!(Facts::decode(&[2, 1, 5, 0, 0]).unwrap().runs_images());
        assert!(!runs.reserve());
        assert_eq!(Facts::decode(&[2, 1, 5, 0, 1, 0]), Err(Malformed));
        // The name: tag 6, its length, its UTF-8 (decision 0093).
        let named = both
            .clone()
            .with_low_power()
            .with_name(Name::new("Zo\u{eb} 10a"));
        assert_eq!(
            named.encode(),
            [
                &[2, 4, 1, 0, 5][..],
                b"cabin",
                &[2, 0, 0, 3, 0, 0, 6, 0, 8, b'Z', b'o', 0xc3, 0xab],
                b" 10a",
            ]
            .concat()
        );
        assert_eq!(Facts::decode(&named.encode()), Ok(named));
        // A phone's tab at the cabin that may hold the front: everything at once.
        let tab = both.with_low_power().with_ephemeral();
        let bytes = vec![
            2, 4, 1, 0, 5, b'c', b'a', b'b', b'i', b'n', 2, 0, 0, 3, 0, 0, 4, 0, 0,
        ];
        assert_eq!(tab.encode(), bytes);
        let read = Facts::decode(&bytes).unwrap();
        assert!(read.front() && read.low_power() && read.ephemeral() && read.reserve());
    }

    /// A reader from before the name (decision 0031's version 2, tags 1 to 5) takes a record
    /// whatever its name field holds; so must this one, and read the rest of it the same.
    #[test]
    fn a_broken_name_is_no_name_and_the_rest_is_read() {
        for name in [
            &b""[..],
            b" ",
            b"a\nb",
            b"\xff",
            b"say \"hi\"",
            &[b'a'; 200],
        ] {
            let mut bytes = vec![2, 4, 1, 0, 4, b'h', b'o', b'm', b'e', 3, 0, 0, 5, 0, 0, 6];
            bytes.extend_from_slice(&u16::try_from(name.len()).unwrap().to_be_bytes());
            bytes.extend_from_slice(name);
            let facts = Facts::decode(&bytes).unwrap();
            assert_eq!(facts.name(), None, "{name:?}");
            assert_eq!(facts.site().map(Site::as_str), Some("home"));
            assert!(facts.low_power() && facts.runs_images() && !facts.ephemeral());
            assert_eq!(facts.encode(), bytes, "kept as it came");
            // Stated anew, the broken field goes; stating none writes no field.
            let named = facts.clone().with_name(Name::new("shed"));
            assert_eq!(Facts::decode(&named.encode()), Ok(named));
            assert_eq!(
                facts.with_name(None).encode(),
                bytes[..15]
                    .iter()
                    .enumerate()
                    .map(|(i, b)| if i == 1 { 3 } else { *b })
                    .collect::<Vec<u8>>()
            );
        }
    }

    #[test]
    fn either_label_puts_a_box_in_reserve() {
        assert!(!Facts::new().reserve());
        assert!(!Facts::new().with_front().reserve());
        assert!(Facts::new().with_low_power().reserve());
        assert!(Facts::new().with_ephemeral().reserve());
        assert!(Facts::new().with_low_power().with_ephemeral().reserve());
    }

    #[test]
    fn the_key_is_the_owners() {
        let id = SecretKey::from_bytes(&[4; 32]).node_id();
        let k = key(&id);
        assert_eq!(k.len(), 38);
        assert_eq!(k[0], 0);
        assert_eq!(&k[33..], b"facts");
        assert_eq!(owner_of(&k), Some(id));
        assert_eq!(owner_of(&k[..37]), None);
        assert_eq!(owner_of(b"facts"), None);
        assert_eq!(bramble_state::owned_key(&id, NAME).unwrap(), k);
    }

    #[test]
    fn what_is_refused() {
        for bad in [
            &[][..],
            &[2],
            // Version 1, with its flags byte, and any other version.
            &[1, 0, 0],
            &[1, 1, 0],
            &[3, 0],
            &[0, 0],
            // A field missing, a short field, tags out of order or twice, bytes after the end.
            &[2, 1],
            &[2, 1, 5, 0, 2, 1],
            &[2, 2, 5, 0, 0, 5, 0, 0],
            &[2, 2, 5, 0, 0, 4, 0, 0],
            &[2, 0, 0],
            // Sites that are not labels: empty, upper case, a leading or trailing hyphen.
            &[2, 1, 1, 0, 0],
            &[2, 1, 1, 0, 1, b'A'],
            &[2, 1, 1, 0, 2, b'-', b'a'],
            &[2, 1, 1, 0, 2, b'a', b'-'],
            &[2, 1, 1, 0, 1, b'.'],
            // A front, low power or ephemeral field with bytes.
            &[2, 1, 2, 0, 1, 0],
            &[2, 1, 3, 0, 1, 1],
            &[2, 1, 4, 0, 1, 1],
        ] {
            assert_eq!(Facts::decode(bad), Err(Malformed), "{bad:?}");
        }
    }

    #[test]
    fn site_labels() {
        assert!(Site::new("home").is_some());
        assert!(Site::new("a").is_some());
        assert!(Site::new("site-0").is_some());
        assert!(Site::new(&"a".repeat(MAX_SITE)).is_some());
        for bad in ["", "-a", "a-", "Home", "a b", "a.b", "é"] {
            assert_eq!(Site::new(bad), None, "{bad:?}");
        }
        assert_eq!(Site::new(&"a".repeat(MAX_SITE + 1)), None);
    }

    proptest! {
        #[test]
        fn decoding_is_canonical_and_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..40)) {
            if let Ok(facts) = Facts::decode(&bytes) {
                prop_assert_eq!(facts.encode(), bytes);
            }
        }

        /// The same, from records that start well: version 2 and a count, then fields with
        /// small tags, so that the defined fields are met often.
        #[test]
        fn decoding_fields_is_canonical(
            fields in proptest::collection::vec((0u8..8, proptest::collection::vec(any::<u8>(), 0..3)), 0..5),
        ) {
            let mut bytes = vec![VERSION, u8::try_from(fields.len()).unwrap()];
            for (tag, field) in &fields {
                bytes.push(*tag);
                bytes.extend_from_slice(&u16::try_from(field.len()).unwrap().to_be_bytes());
                bytes.extend_from_slice(field);
            }
            if let Ok(facts) = Facts::decode(&bytes) {
                prop_assert_eq!(facts.encode(), bytes);
            }
        }

        #[test]
        fn decoding_a_site_field_is_canonical(
            site in proptest::collection::vec(any::<u8>(), 0..70),
        ) {
            let mut bytes = vec![VERSION, 1, SITE_TAG];
            bytes.extend_from_slice(&u16::try_from(site.len()).unwrap().to_be_bytes());
            bytes.extend_from_slice(&site);
            match Facts::decode(&bytes) {
                Ok(facts) => {
                    prop_assert_eq!(facts.site().map(Site::as_bytes), Some(site.as_slice()));
                    prop_assert_eq!(facts.encode(), bytes);
                }
                Err(_) => prop_assert!(Site::from_bytes(&site).is_none()),
            }
        }

        #[test]
        fn round_trip(
            front in any::<bool>(),
            low_power in any::<bool>(),
            ephemeral in any::<bool>(),
            runs_images in any::<bool>(),
            name in "\\PC{0,33}",
            site in "[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?",
        ) {
            let mut facts = Facts::new();
            if front {
                facts = facts.with_front();
            }
            if low_power {
                facts = facts.with_low_power();
            }
            if ephemeral {
                facts = facts.with_ephemeral();
            }
            if runs_images {
                facts = facts.with_runs_images();
            }
            let name = Name::new(&name);
            facts = facts.with_name(name.clone());
            prop_assert_eq!(facts.name(), name.as_ref());
            prop_assert_eq!(facts.runs_images(), runs_images);
            prop_assert_eq!(facts.reserve(), low_power || ephemeral);
            prop_assert_eq!(Facts::decode(&facts.encode()), Ok(facts.clone()));
            let placed = facts.with_site(Site::new(&site).unwrap());
            prop_assert_eq!(Facts::decode(&placed.encode()), Ok(placed));
        }
    }
}
