//! What a view keeps from one opening to the next: a few small values by name, `wasi:keyvalue`'s store
//! (`wit/deps/keyvalue`, decision 0107).
//!
//! Where that lies is the caller's: it hands in the bytes of last time and gets new ones by
//! [`Word::Kept`](crate::Word::Kept) when they are to be put down. The form of the bytes is this
//! module's: `KEPT`, a version, how many, then each name and value with its length, the names in order;
//! at the end FNV-1a over all of it, so that a file cut or half written is known for one.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use wasmtime::Result;
use wasmtime::component::{HasSelf, Linker, Resource};

use crate::state::State;

mod bindings {
    #![allow(missing_docs, unreachable_pub)]
    wasmtime::component::bindgen!({
        inline: "package bramble:kept; world keeps { import wasi:keyvalue/store@0.2.0-draft2; }",
        path: "../../wit/deps/keyvalue",
        world: "bramble:kept/keeps",
        with: { "wasi:keyvalue/store.bucket": super::Bucket },
        imports: { default: trappable },
    });
}
use bindings::wasi::keyvalue::store::{self, Error, KeyResponse};

/// The one store there is, by the name every view opens it.
const NAME: &str = "view";
/// The most a view keeps: the bytes of its names and values together, and how many there are.
const BYTES: usize = 65_536;
const NAMES: usize = 256;
/// Changes are put down together, this long after the first of them; at once when nobody sees the view.
const SOON: Duration = Duration::from_secs(1);

const HEAD: &[u8] = b"KEPT\x01";

/// The store as a view holds it. There is one, so it says nothing.
#[allow(unreachable_pub)] // the bindings give it on
pub struct Bucket;

#[derive(Default)]
pub(crate) struct Kept {
    all: BTreeMap<String, Vec<u8>>,
    /// When the first change came that nobody was told of.
    changed: Option<Instant>,
}

impl Kept {
    /// What [`Kept::bytes`] gave. Anything else, a damaged one and nothing at all too, is an empty store.
    pub(crate) fn new(bytes: &[u8]) -> Self {
        Self {
            all: read(bytes).unwrap_or_default(),
            changed: None,
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let mut out = HEAD.to_vec();
        out.extend((self.all.len() as u16).to_le_bytes());
        for (name, value) in &self.all {
            for part in [name.as_bytes(), value] {
                out.extend((part.len() as u32).to_le_bytes());
                out.extend_from_slice(part);
            }
        }
        out.extend(sum(&out).to_le_bytes());
        out
    }

    fn set(&mut self, name: String, value: Vec<u8>) -> Result<(), String> {
        let old = self.all.get(&name);
        if old == Some(&value) {
            return Ok(());
        }
        let size = |(name, value): (&String, &Vec<u8>)| name.len() + value.len();
        let others: usize = self.all.iter().filter(|(n, _)| **n != name).map(size).sum();
        if others + size((&name, &value)) > BYTES {
            return Err(format!("a view keeps {BYTES} bytes, its names among them"));
        }
        if old.is_none() && self.all.len() == NAMES {
            return Err(format!("a view keeps {NAMES} values"));
        }
        self.all.insert(name, value);
        self.changed.get_or_insert_with(Instant::now);
        Ok(())
    }

    fn delete(&mut self, name: &str) {
        if self.all.remove(name).is_some() {
            self.changed.get_or_insert_with(Instant::now);
        }
    }

    /// When what changed is to be put down.
    pub(crate) fn due(&self, seen: bool) -> Option<Instant> {
        self.changed.map(|at| if seen { at + SOON } else { at })
    }

    /// The bytes to put down, if anything changed since the last.
    pub(crate) fn taken(&mut self) -> Option<Vec<u8>> {
        self.changed.take().map(|_| self.bytes())
    }
}

fn sum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xCBF2_9CE4_8422_2325, |sum, byte| {
        (sum ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01B3)
    })
}

/// One form for each store: what [`Kept::bytes`] would not give is refused.
fn read(bytes: &[u8]) -> Option<BTreeMap<String, Vec<u8>>> {
    let (body, end) = bytes.split_last_chunk::<8>()?;
    if sum(body) != u64::from_le_bytes(*end) {
        return None;
    }
    let (count, mut rest) = body.strip_prefix(HEAD)?.split_first_chunk::<2>()?;
    let mut part = || {
        let (long, after) = rest.split_first_chunk::<4>()?;
        let (part, after) = after.split_at_checked(u32::from_le_bytes(*long) as usize)?;
        rest = after;
        Some(part.to_vec())
    };
    let mut all = BTreeMap::new();
    let mut left = BYTES;
    for _ in 0..u16::from_le_bytes(*count) {
        let name = String::from_utf8(part()?).ok()?;
        let value = part()?;
        left = left.checked_sub(name.len() + value.len())?;
        if all.last_key_value().is_some_and(|(last, _)| *last >= name) {
            return None;
        }
        all.insert(name, value);
    }
    (rest.is_empty() && all.len() <= NAMES).then_some(all)
}

impl State {
    fn kept(&mut self) -> Result<&mut Kept, Error> {
        self.keep.as_mut().ok_or(Error::AccessDenied)
    }
}

impl store::Host for State {
    fn open(&mut self, name: String) -> Result<Result<Resource<Bucket>, Error>> {
        Ok(self.kept().and_then(|_| {
            if name == NAME {
                Ok(Resource::new_own(0))
            } else {
                Err(Error::NoSuchStore)
            }
        }))
    }
}

impl store::HostBucket for State {
    fn get(&mut self, _: Resource<Bucket>, name: String) -> Result<Result<Option<Vec<u8>>, Error>> {
        Ok(self.kept().map(|kept| kept.all.get(&name).cloned()))
    }

    fn set(
        &mut self,
        _: Resource<Bucket>,
        name: String,
        value: Vec<u8>,
    ) -> Result<Result<(), Error>> {
        let set = |kept: &mut Kept| kept.set(name, value).map_err(Error::Other);
        Ok(self.kept().and_then(set))
    }

    fn delete(&mut self, _: Resource<Bucket>, name: String) -> Result<Result<(), Error>> {
        Ok(self.kept().map(|kept| kept.delete(&name)))
    }

    fn exists(&mut self, _: Resource<Bucket>, name: String) -> Result<Result<bool, Error>> {
        Ok(self.kept().map(|kept| kept.all.contains_key(&name)))
    }

    /// All of them at once: they are few.
    fn list_keys(
        &mut self,
        _: Resource<Bucket>,
        _: Option<String>,
    ) -> Result<Result<KeyResponse, Error>> {
        Ok(self.kept().map(|kept| KeyResponse {
            keys: kept.all.keys().cloned().collect(),
            cursor: None,
        }))
    }

    fn drop(&mut self, _: Resource<Bucket>) -> Result<()> {
        Ok(())
    }
}

pub(crate) fn link(linker: &mut Linker<State>) -> Result<()> {
    store::add_to_linker::<_, HasSelf<State>>(linker, |state| state)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some() -> Kept {
        let mut kept = Kept::default();
        kept.set("round".into(), vec![1, 2, 3]).unwrap();
        kept.set("a name, ä".into(), vec![]).unwrap();
        kept
    }

    #[test]
    fn what_was_put_down_is_there_again() {
        for kept in [Kept::default(), some()] {
            assert_eq!(Kept::new(&kept.bytes()).all, kept.all);
        }
        // The form, which no later version may read otherwise.
        let head = b"KEPT\x01\x02\0\x0a\0\0\0a name, \xc3\xa4\0\0\0\0\x05\0\0\0round\x03\0\0\0\x01\x02\x03";
        let bytes = some().bytes();
        assert_eq!(bytes[..bytes.len() - 8], head[..]);
        assert_eq!(
            bytes[bytes.len() - 8..],
            0x2E8C_4C44_9D84_7CE1u64.to_le_bytes()
        );
    }

    #[test]
    fn a_cut_a_changed_and_a_foreign_one_are_empty() {
        let whole = some().bytes();
        for cut in 0..whole.len() {
            assert!(Kept::new(&whole[..cut]).all.is_empty(), "cut at {cut}");
            let mut changed = whole.clone();
            changed[cut] ^= 0x10;
            assert!(Kept::new(&changed).all.is_empty(), "changed at {cut}");
        }
        let signed = |mut body: Vec<u8>| {
            body.extend(sum(&body).to_le_bytes());
            Kept::new(&body).all
        };
        let body = &whole[..whole.len() - 8];
        assert_eq!(signed(body.to_vec()).len(), 2);
        // More after it, one name twice, more than a view keeps, a length without its bytes.
        assert!(signed([body, b"\0"].concat()).is_empty());
        assert!(
            signed(b"KEPT\x01\x02\0\x01\0\0\0a\0\0\0\0\x01\0\0\0a\0\0\0\0".to_vec()).is_empty()
        );
        let large = [&b"KEPT\x01\x01\0\0\0\0\0\x01\0\x01\0"[..], &[0; BYTES + 1]].concat();
        assert!(signed(large).is_empty());
        assert!(signed(b"KEPT\x01\x01\0\xff\xff\xff\xff".to_vec()).is_empty());
        assert!(signed(b"KEPT\x02\0\0".to_vec()).is_empty());
    }

    #[test]
    fn what_is_too_much_changes_nothing() {
        let mut kept = some();
        assert!(kept.taken().is_some());
        let before = kept.bytes();
        assert!(kept.set("round".into(), vec![0; BYTES]).is_err());
        assert!((kept.bytes() == before) && kept.taken().is_none());
        // Names count; and in place of an old value the new one has its room.
        let left = BYTES - "round".len() - "a name, ä".len();
        kept.set("round".into(), vec![0; left]).unwrap();
        kept.set("round".into(), vec![1; left]).unwrap();
        assert!(kept.set(String::from("b"), vec![]).is_err());
        assert_eq!(Kept::new(&kept.bytes()).all, kept.all);
        kept.delete("round");

        let mut many = Kept::default();
        for i in 0..NAMES {
            many.set(i.to_string(), vec![0]).unwrap();
        }
        assert!(many.set("one more".into(), vec![0]).is_err());
        many.set("7".into(), vec![1]).unwrap();
        assert_eq!(Kept::new(&many.bytes()).all, many.all);
    }

    #[test]
    fn what_did_not_change_is_not_put_down() {
        let mut kept = some();
        assert!(kept.due(true) > kept.due(false));
        assert!(kept.taken().is_some());
        kept.set("round".into(), vec![1, 2, 3]).unwrap();
        kept.delete("another");
        assert_eq!((kept.due(true), kept.taken()), (None, None));
        kept.delete("round");
        assert_eq!(Kept::new(&kept.taken().unwrap()).all.len(), 1);
    }
}
