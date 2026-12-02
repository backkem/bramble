//! Listing: the current objects under a prefix, in key order, a bounded page at a time.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::ops::Bound;

use crate::{Error, MAX_KEY, Named};

/// The most entries in one page of a listing (S3's own bound for `max-keys`).
pub const MAX_PAGE: u16 = 1_000;

/// The longest delimiter, in bytes.
pub const MAX_DELIMITER: usize = 32;

/// What a listing asks for: one page of the current objects whose keys start with `prefix`.
///
/// Keys come in byte order. With a `delimiter`, every key that holds it after the prefix is
/// rolled up into one **common prefix**: the key up to and including the first delimiter after
/// the prefix, listed once in its place, as S3 lists them. Each object and each common prefix is
/// one entry of the page.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct List {
    /// Only keys that start with these bytes: 0 to [`MAX_KEY`] bytes (empty: every key).
    pub prefix: Vec<u8>,
    /// Roll keys up at the first of these bytes after the prefix: 1 to [`MAX_DELIMITER`]
    /// bytes, or `None`.
    pub delimiter: Option<Vec<u8>>,
    /// Start at the first key not less than this: the [`Listing::next`] of the page before,
    /// or empty for the first page. 0 to `MAX_KEY + 1` bytes (one more, so that a caller can
    /// start just after a key by appending a zero byte to it).
    pub from: Vec<u8>,
    /// The most entries in the page: 0 to [`MAX_PAGE`].
    pub limit: u16,
}

impl List {
    pub(crate) fn check(&self) -> Result<(), Error> {
        let delimiter = self
            .delimiter
            .as_ref()
            .is_none_or(|d| (1..=MAX_DELIMITER).contains(&d.len()));
        let ok = self.prefix.len() <= MAX_KEY
            && delimiter
            && self.from.len() <= MAX_KEY.saturating_add(1)
            && self.limit <= MAX_PAGE;
        if ok { Ok(()) } else { Err(Error::List) }
    }
}

/// One page of a listing.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Listing {
    /// The page's entries, in key order (a common prefix in the place of its first key).
    pub entries: Vec<Listed>,
    /// Where the next page starts (its [`List::from`]), if there is more: always the key of
    /// the first entry not in this page. `None` once the listing is complete.
    pub next: Option<Vec<u8>>,
}

/// One entry of a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Listed {
    /// An object: its key, and what the index names under it.
    Object {
        /// The object key.
        key: Vec<u8>,
        /// Its hash, size and content type.
        named: Named,
    },
    /// A common prefix: the keys that start with it, rolled up at the delimiter.
    Prefix(Vec<u8>),
}

impl Listed {
    /// The key or the common prefix.
    pub fn key(&self) -> &[u8] {
        match self {
            Self::Object { key, .. } | Self::Prefix(key) => key,
        }
    }
}

/// One page of `index`, which `list` has been checked against. Each entry costs one search of
/// the index, so a page costs at most `limit + 1` searches however many keys a common prefix
/// rolls up.
pub(crate) fn page(index: &BTreeMap<Vec<u8>, Named>, list: &List) -> Listing {
    let mut entries = Vec::new();
    let start = if list.from > list.prefix {
        &list.from
    } else {
        &list.prefix
    };
    let mut at: Bound<Vec<u8>> = Bound::Included(start.clone());
    let limit = usize::from(list.limit);
    let next = loop {
        let lower = match &at {
            Bound::Included(k) => Bound::Included(k.as_slice()),
            Bound::Excluded(k) => Bound::Excluded(k.as_slice()),
            Bound::Unbounded => Bound::Unbounded,
        };
        let Some((key, named)) = index.range::<[u8], _>((lower, Bound::Unbounded)).next() else {
            break None;
        };
        if !key.starts_with(&list.prefix) {
            break None;
        }
        if entries.len() >= limit {
            break Some(key.clone());
        }
        let rest = key.get(list.prefix.len()..).unwrap_or_default();
        let group = list
            .delimiter
            .as_deref()
            .and_then(|d| find(rest, d).map(|i| i.saturating_add(d.len())))
            .and_then(|end| key.get(..list.prefix.len().saturating_add(end)));
        match group {
            Some(group) => {
                let group = group.to_vec();
                let after = successor(&group);
                entries.push(Listed::Prefix(group));
                match after {
                    Some(after) => at = Bound::Included(after),
                    None => break None,
                }
            }
            None => {
                entries.push(Listed::Object {
                    key: key.clone(),
                    named: named.clone(),
                });
                at = Bound::Excluded(key.clone());
            }
        }
    };
    Listing { entries, next }
}

/// Where `needle` first occurs in `hay`. `needle` is short (at most [`MAX_DELIMITER`] bytes).
fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

/// The least byte string greater than every string that starts with `p`, if there is one: `p`
/// without its trailing `0xff` bytes, its last byte raised by one.
fn successor(p: &[u8]) -> Option<Vec<u8>> {
    let mut out = p.to_vec();
    while let Some(last) = out.pop() {
        if last < u8::MAX {
            out.push(last.saturating_add(1));
            return Some(out);
        }
    }
    None
}
