//! The apps that were added to this computer: each one's file as it was given, and what it is called.
//!
//! An app has a **place** here, known by an id of its own that outlives its file: a later version is put there instead of
//! it, and whatever goes by the place stays, its mark and what its view keeps. All lies in one directory:
//!
//! - `ID.app`: a place: its file's SHA-256, what its mark is drawn from, and its name, a line each. While that is there the
//!   app is; it comes last and goes first.
//! - `HASH.wasm`: a file.
//!
//! Nothing has its own name before it is whole, and what belongs to no place goes.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use sha2::{Digest as _, Sha256};

/// How the id of a place begins.
const PLACE: &str = "added-";

/// An app that was added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Added {
    /// Its place: `added-` and a number.
    pub(crate) id: String,
    /// Its file's SHA-256, in small letters.
    pub(crate) sha256: String,
    /// That of the file that was put there first, of which its mark is drawn.
    pub(crate) mark: String,
    /// What it is called.
    pub(crate) name: String,
}

/// Where they lie. One program has it at a time.
#[derive(Debug)]
pub(crate) struct Shelf {
    dir: PathBuf,
    /// The number of the last place that was given: none is given twice while the program runs.
    last: u32,
}

impl Shelf {
    /// The one in `dir`, which is made when something is first put there. What a write that was cut left behind goes.
    pub(crate) fn at(dir: PathBuf) -> Self {
        let mut shelf = Self { dir, last: 0 };
        let numbers = shelf.all().into_iter().filter_map(|app| number(&app.id));
        shelf.last = numbers.max().unwrap_or(0);
        shelf.sweep();
        shelf
    }

    /// All there are.
    pub(crate) fn all(&self) -> Vec<Added> {
        let ids = self.names().filter_map(|name| {
            let id = name.strip_suffix(".app")?;
            self.get(id)
        });
        ids.collect()
    }

    /// The one at this place, if there is one.
    pub(crate) fn get(&self, id: &str) -> Option<Added> {
        number(id)?;
        let said = fs::read_to_string(self.dir.join(format!("{id}.app"))).ok()?;
        let mut lines = said.splitn(3, '\n').map(str::to_owned);
        let (sha256, mark, name) = (lines.next()?, lines.next()?, lines.next()?);
        let whole = is_hash(&sha256) && is_hash(&mark) && self.file(&sha256).is_file();
        whole.then(|| Added {
            id: id.to_owned(),
            sha256,
            mark,
            name,
        })
    }

    /// The file of this hash.
    pub(crate) fn file(&self, sha256: &str) -> PathBuf {
        self.dir.join(format!("{sha256}.wasm"))
    }

    /// Puts an app that is called `name` in the place `instead`, of which it is a later version, or in one of its own.
    ///
    /// # Errors
    /// What the system says of a file that cannot be written; then all is as it was.
    pub(crate) fn put(
        &mut self,
        name: &str,
        file: &[u8],
        instead: Option<&str>,
    ) -> io::Result<Added> {
        let sha256 = hash(file);
        let (id, mark) = match instead.and_then(|id| self.get(id)) {
            Some(was) => (was.id, was.mark),
            None => {
                self.last += 1;
                (format!("{PLACE}{}", self.last), sha256.clone())
            }
        };
        self.write(&self.file(&sha256), file)?;
        let said = format!("{sha256}\n{mark}\n{name}");
        self.write(&self.dir.join(format!("{id}.app")), said.as_bytes())?;
        self.sweep();
        Ok(Added {
            id,
            sha256,
            mark,
            name: name.to_owned(),
        })
    }

    /// Takes the app at this place away.
    ///
    /// # Errors
    /// What the system says; then it is there still.
    pub(crate) fn remove(&self, id: &str) -> io::Result<()> {
        if number(id).is_some() {
            fs::remove_file(self.dir.join(format!("{id}.app")))?;
            self.sweep();
        }
        Ok(())
    }

    fn names(&self) -> impl Iterator<Item = String> + use<> {
        let files = fs::read_dir(&self.dir).into_iter().flatten();
        files.filter_map(|file| file.ok()?.file_name().into_string().ok())
    }

    /// Takes away what is neither a place nor its file.
    fn sweep(&self) {
        let all = self.all().into_iter();
        let theirs =
            all.flat_map(|app| [format!("{}.app", app.id), format!("{}.wasm", app.sha256)]);
        let theirs: BTreeSet<String> = theirs.collect();
        for name in self.names().filter(|name| !theirs.contains(name)) {
            let _ = fs::remove_file(self.dir.join(name));
        }
    }

    /// Writes this at once or not at all.
    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let part = path.with_extension("part");
        let written = File::create(&part).and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        });
        let written = written.and_then(|()| fs::rename(&part, path));
        written.inspect_err(|_| {
            let _ = fs::remove_file(&part);
        })
    }
}

/// The number of a place, if this is the id of one.
pub(crate) fn number(id: &str) -> Option<u32> {
    let number = id.strip_prefix(PLACE)?.parse().ok()?;
    (format!("{PLACE}{number}") == id).then_some(number)
}

/// A file's SHA-256, by which an app is known.
pub(crate) fn hash(file: &[u8]) -> String {
    let hash = Sha256::digest(file);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory of the test's own, gone after it.
    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let dir = format!("bramble-shelf-{}-{name}", std::process::id());
            let dir = std::env::temp_dir().join(dir);
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }

        /// As another start finds it.
        fn shelf(&self) -> Shelf {
            Shelf::at(self.0.clone())
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn what_is_added_is_there_until_it_is_taken_away() {
        let dir = Dir::new("added");
        let mut shelf = dir.shelf();
        let spin = shelf.put("Spin", b"a view", None).unwrap();
        let bees = shelf.put("Bees", b"another", None).unwrap();
        assert_eq!(dir.shelf().all(), [spin.clone(), bees.clone()]);
        assert_eq!(fs::read(shelf.file(&spin.sha256)).unwrap(), b"a view");
        shelf.remove(&spin.id).unwrap();
        assert_eq!(dir.shelf().all(), std::slice::from_ref(&bees));
        assert_eq!(shelf.names().count(), 2, "a place and its file");
        let next = shelf.put("Spin", b"a view", None).unwrap();
        assert_ne!(next.id, spin.id, "its place is not another's afterwards");
        // No name leads out of the directory.
        assert_eq!(shelf.get("../../else"), None);
        assert_eq!(shelf.get("added-07"), None);
    }

    #[test]
    fn a_later_version_takes_the_place_of_the_one_before() {
        let dir = Dir::new("later");
        let mut shelf = dir.shelf();
        let first = shelf.put("Spin", b"one", None).unwrap();
        let other = shelf.put("Spin", b"other", None).unwrap();
        let second = shelf.put("Spin", b"two", Some(&first.id)).unwrap();
        assert_eq!((&second.id, &second.mark), (&first.id, &first.mark));
        assert_eq!(second.sha256, hash(b"two"));
        assert_eq!(dir.shelf().all(), [second, other]);
        assert!(!shelf.file(&first.sha256).exists(), "nobody has it now");
        // Taken away meanwhile, it has a place of its own.
        shelf.remove(&first.id).unwrap();
        let third = shelf.put("Spin", b"three", Some(&first.id)).unwrap();
        assert_ne!(third.id, first.id);
    }

    #[test]
    fn what_was_cut_is_not_there_and_goes() {
        let dir = Dir::new("cut");
        let bees = dir.shelf().put("Bees", b"another", None).unwrap();
        for name in [
            "added-7.part",
            "added-9.app",
            &format!("{}.wasm", hash(b"a view")),
        ] {
            fs::write(dir.0.join(name), b"half").unwrap();
        }
        let shelf = dir.shelf();
        assert_eq!(shelf.all(), std::slice::from_ref(&bees));
        assert_eq!(shelf.names().count(), 2);
    }
}
