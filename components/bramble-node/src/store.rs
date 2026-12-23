//! What the node needs from its host besides sockets and clocks: a keyed store, an object disk
//! and random bytes. In the component they are `bramble:node/state`, `bramble:node/objects` and
//! `wasi:random`; in tests, memory and a counter.

use std::fmt;

use bramble_store::ObjectHash;

/// The longest key the store takes, in bytes.
pub const MAX_KEY: usize = 1024;
/// The longest value the store takes, in bytes.
pub const MAX_VALUE: usize = 1 << 20;
/// The most changes in one [`StateStore::write`].
pub const MAX_WRITE_CHANGES: usize = 4096;
/// The most bytes of keys and values in one [`StateStore::write`], and in one page of
/// [`StateStore::scan`].
pub const MAX_CALL_BYTES: usize = 8 << 20;
/// The most records one [`StateStore::scan`] returns.
pub const MAX_SCAN: u32 = 4096;

/// Records as keys and values, in ascending key order.
pub type Records = Vec<(Vec<u8>, Vec<u8>)>;

/// One change in a [`StateStore::write`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// Store the value under the key, replacing what was there.
    Set(Vec<u8>, Vec<u8>),
    /// Remove the key, if present.
    Delete(Vec<u8>),
}

impl Change {
    /// The bytes this change counts against [`MAX_CALL_BYTES`]: its key and value.
    pub fn len(&self) -> usize {
        match self {
            Change::Set(k, v) => k.len() + v.len(),
            Change::Delete(k) => k.len(),
        }
    }

    /// Whether the change carries no bytes at all (an empty key, which no store takes).
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The node's keyed store: values by key, keys and values bytes, keys ordered bytewise.
///
/// The contract is the one `bramble:node/state` states, with its limits per call
/// ([`MAX_KEY`], [`MAX_VALUE`], [`MAX_WRITE_CHANGES`], [`MAX_CALL_BYTES`], [`MAX_SCAN`]): a
/// `write` applies its changes all or none and is durable when it returns `Ok`; `scan` reads a
/// prefix a page at a time, in ascending key order. Each consumer of the node keeps its records
/// under a prefix of its own (`gossip/`, `state/`).
pub trait StateStore {
    /// The value under `key`, if any.
    fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError>;
    /// Applies `changes` in order, all or none; durable when it returns.
    fn write(&mut self, changes: Vec<Change>) -> Result<(), StoreError>;
    /// Up to `limit` records under `prefix` after the key `after`, ascending; empty at the end.
    fn scan(
        &mut self,
        prefix: &[u8],
        after: Option<&[u8]>,
        limit: u32,
    ) -> Result<Records, StoreError>;
}

/// Every record under `prefix`, page by page, with the prefix taken off the keys.
pub fn scan_all<S: StateStore + ?Sized>(
    store: &mut S,
    prefix: &[u8],
) -> Result<Records, StoreError> {
    let mut all: Records = Vec::new();
    loop {
        let after = all.last().map(|(k, _)| [prefix, k].concat());
        let page = store.scan(prefix, after.as_deref(), MAX_SCAN)?;
        if page.is_empty() {
            return Ok(all);
        }
        for (key, value) in page {
            match key.strip_prefix(prefix) {
                // A key at or before `after` would make the reading go round for ever.
                Some(rest) if all.last().is_none_or(|(k, _)| rest > k.as_slice()) => {
                    all.push((rest.to_vec(), value));
                }
                _ => return Err(StoreError("scan returned a key out of order".to_owned())),
            }
        }
    }
}

/// Splits `changes` into writes that each keep the per-call limits, in order.
pub fn batches(changes: Vec<Change>) -> Vec<Vec<Change>> {
    let mut out: Vec<Vec<Change>> = Vec::new();
    let mut bytes = 0;
    for change in changes {
        let len = change.len();
        match out.last_mut() {
            Some(batch) if batch.len() < MAX_WRITE_CHANGES && bytes + len <= MAX_CALL_BYTES => {
                bytes += len;
                batch.push(change);
            }
            _ => {
                bytes = len;
                out.push(vec![change]);
            }
        }
    }
    out
}

/// Why the store did not do what was asked, in words for people.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreError(pub String);

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StoreError {}

/// Fresh random bytes: keys, nonces, token ids, link challenges and backoff jitter.
pub trait Entropy {
    /// Fills `bytes` with fresh random bytes.
    fn fill(&mut self, bytes: &mut [u8]);
}

/// The largest file an [`ObjectDisk`] takes, and the longest read: 16 MiB, the disk contract's
/// bound on one call (the store's files are at most a chunk, 1 MiB: decision 0072).
pub const MAX_OBJECT: u32 = 16 << 20;
/// The most objects one [`ObjectDisk::held`] returns.
pub const MAX_HELD: u32 = 4096;

/// The node's object disk: whole objects by hash, apart from the keyed store.
///
/// The contract is the one `bramble:node/objects` states: `keep` is durable when it returns
/// `Ok`, and an object is kept whole or not at all; `read` gives up to `len` bytes from
/// `offset`, or `None` for an object the disk does not hold; `remove` of an object that is not
/// there is no error; `held` lists objects a page at a time, in ascending order of hash. The
/// disk checks nothing about the bytes: the store checks every object against its hash.
pub trait ObjectDisk {
    /// Writes `bytes` under `hash`, durably.
    fn keep(&mut self, hash: &ObjectHash, bytes: &[u8]) -> Result<(), StoreError>;
    /// Up to `len` bytes of `hash` from `offset`; `None` if the disk does not hold it.
    fn read(
        &mut self,
        hash: &ObjectHash,
        offset: u32,
        len: u32,
    ) -> Result<Option<Vec<u8>>, StoreError>;
    /// Drops `hash`.
    fn remove(&mut self, hash: &ObjectHash) -> Result<(), StoreError>;
    /// Up to `limit` objects after `after`, ascending, with their sizes; empty at the end.
    fn held(
        &mut self,
        after: Option<&ObjectHash>,
        limit: u32,
    ) -> Result<Vec<(ObjectHash, u32)>, StoreError>;
}

/// Every object on `disk`, page by page.
pub fn held_all<D: ObjectDisk + ?Sized>(
    disk: &mut D,
) -> Result<Vec<(ObjectHash, u32)>, StoreError> {
    let mut all: Vec<(ObjectHash, u32)> = Vec::new();
    loop {
        let after = all.last().map(|(h, _)| *h);
        let page = disk.held(after.as_ref(), MAX_HELD)?;
        if page.is_empty() {
            return Ok(all);
        }
        for (hash, size) in page {
            // A hash at or before `after` would make the reading go round for ever.
            if all.last().is_some_and(|(h, _)| hash <= *h) {
                return Err(StoreError("held returned a hash out of order".to_owned()));
            }
            all.push((hash, size));
        }
    }
}

/// An object disk in memory, shared by its clones so that a test keeps it across a box's
/// restarts. For the tests.
#[cfg(test)]
#[derive(Clone, Debug, Default)]
pub(crate) struct MemoryDisk(
    pub(crate) std::rc::Rc<std::cell::RefCell<std::collections::BTreeMap<ObjectHash, Vec<u8>>>>,
);

#[cfg(test)]
impl ObjectDisk for MemoryDisk {
    fn keep(&mut self, hash: &ObjectHash, bytes: &[u8]) -> Result<(), StoreError> {
        if bytes.len() > MAX_OBJECT as usize {
            return Err(StoreError("too large".to_owned()));
        }
        self.0.borrow_mut().insert(*hash, bytes.to_vec());
        Ok(())
    }

    fn read(
        &mut self,
        hash: &ObjectHash,
        offset: u32,
        len: u32,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.0.borrow().get(hash).map(|b| {
            let start = (offset as usize).min(b.len());
            let end = start.saturating_add(len as usize).min(b.len());
            b[start..end].to_vec()
        }))
    }

    fn remove(&mut self, hash: &ObjectHash) -> Result<(), StoreError> {
        self.0.borrow_mut().remove(hash);
        Ok(())
    }

    fn held(
        &mut self,
        after: Option<&ObjectHash>,
        limit: u32,
    ) -> Result<Vec<(ObjectHash, u32)>, StoreError> {
        use std::ops::Bound;
        let start = after.map_or(Bound::Unbounded, |a| Bound::Excluded(*a));
        Ok(self
            .0
            .borrow()
            .range((start, Bound::Unbounded))
            .take(limit as usize)
            .map(|(h, b)| (*h, b.len() as u32))
            .collect())
    }
}

/// A store in memory, keeping the limits of `bramble:node/state`. For the tests.
#[cfg(test)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MemoryStore(pub(crate) std::collections::BTreeMap<Vec<u8>, Vec<u8>>);

#[cfg(test)]
impl StateStore for MemoryStore {
    fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.0.get(key).cloned())
    }

    fn write(&mut self, changes: Vec<Change>) -> Result<(), StoreError> {
        let total: usize = changes.iter().map(Change::len).sum();
        let over = changes.iter().any(|c| match c {
            Change::Set(k, v) => k.len() > MAX_KEY || v.len() > MAX_VALUE,
            Change::Delete(k) => k.len() > MAX_KEY,
        });
        if over || changes.len() > MAX_WRITE_CHANGES || total > MAX_CALL_BYTES {
            return Err(StoreError("too large".to_owned()));
        }
        for change in changes {
            match change {
                Change::Set(k, v) => {
                    self.0.insert(k, v);
                }
                Change::Delete(k) => {
                    self.0.remove(&k);
                }
            }
        }
        Ok(())
    }

    fn scan(
        &mut self,
        prefix: &[u8],
        after: Option<&[u8]>,
        limit: u32,
    ) -> Result<Records, StoreError> {
        if limit == 0 || limit > MAX_SCAN {
            return Err(StoreError("too large".to_owned()));
        }
        let start = match after {
            Some(a) if a >= prefix => std::ops::Bound::Excluded(a.to_vec()),
            _ => std::ops::Bound::Included(prefix.to_vec()),
        };
        let mut page = Vec::new();
        let mut bytes = 0;
        let limit = usize::try_from(limit).unwrap_or(usize::MAX);
        for (k, v) in self.0.range((start, std::ops::Bound::Unbounded)) {
            if !k.starts_with(prefix) || page.len() >= limit {
                break;
            }
            if !page.is_empty() && bytes + k.len() + v.len() > MAX_CALL_BYTES {
                break;
            }
            bytes += k.len() + v.len();
            page.push((k.clone(), v.clone()));
        }
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prefix_is_read_whole_page_by_page() {
        let mut store = MemoryStore::default();
        let mut changes = Vec::new();
        for i in 0..10_000u32 {
            changes.push(Change::Set(
                [b"state/".as_slice(), &i.to_be_bytes()].concat(),
                vec![1; 10],
            ));
        }
        changes.push(Change::Set(b"gossip/stored".to_vec(), vec![2]));
        changes.push(Change::Set(b"statf".to_vec(), vec![3]));
        let parts = batches(changes);
        assert_eq!(parts.len(), 3, "4,096 changes per write at most");
        for part in parts {
            store.write(part).unwrap();
        }
        let all = scan_all(&mut store, b"state/").unwrap();
        assert_eq!(all.len(), 10_000);
        assert_eq!(all[0].0, 0u32.to_be_bytes().to_vec());
        assert_eq!(scan_all(&mut store, b"gossip/").unwrap().len(), 1);
        assert!(scan_all(&mut store, b"none/").unwrap().is_empty());
    }

    #[test]
    fn an_object_disk_is_listed_whole_page_by_page() {
        let mut disk = MemoryDisk::default();
        for i in 0..5_000u32 {
            let bytes = i.to_be_bytes();
            disk.keep(&ObjectHash::of(&bytes), &bytes).unwrap();
        }
        let all = held_all(&mut disk).unwrap();
        assert_eq!(all.len(), 5_000, "two pages of at most {MAX_HELD}");
        assert!(all.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(all.iter().all(|(_, size)| *size == 4));
        let (hash, _) = all[7];
        assert_eq!(disk.read(&hash, 1, 10).unwrap().map(|b| b.len()), Some(3));
        assert_eq!(disk.read(&hash, 9, 10).unwrap(), Some(Vec::new()));
        disk.remove(&hash).unwrap();
        disk.remove(&hash).unwrap();
        assert_eq!(disk.read(&hash, 0, 4).unwrap(), None);
    }

    #[test]
    fn batches_keep_the_byte_limit() {
        let big = || Change::Set(vec![1], vec![0; MAX_VALUE]);
        let parts = batches((0..20).map(|_| big()).collect());
        assert!(
            parts
                .iter()
                .all(|p| p.iter().map(Change::len).sum::<usize>() <= MAX_CALL_BYTES)
        );
        assert_eq!(parts.iter().map(Vec::len).sum::<usize>(), 20);
    }
}
