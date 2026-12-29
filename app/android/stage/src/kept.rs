//! The views that were added to this app: what each is called, its file as it was given, and what was compiled of it
//! here.
//!
//! A view that was added has a **place** here, which is known by an id of its own and outlives its file: a later version
//! of the view is put there instead of it, and whatever else is the place's stays. A **file** is known by its SHA-256, as
//! on every host. All lies in one directory of the app's own, where nobody else writes:
//!
//! - `ID.view`: a place: its file's SHA-256, what its mark is drawn from, and its name, a line each. While that is there,
//!   the view is; it comes last and goes first.
//! - `HASH.wasm`: a file.
//! - `HASH.ENGINE.code`: its machine code, made by the engine that `ENGINE` stands for, behind its own SHA-256. An app
//!   with another engine finds none and compiles again.
//! - `ID.keeps`: what the view at that place keeps from one opening to the next, whichever version of it is there.
//!
//! A view that is built in has a place too, by its own name, with nothing but the last of these. So has one that is
//! **lent**: its file lies elsewhere in the app, by the word of whoever has it there, as those of the mesh's apps do
//! (decision 0125). Its machine code is here for as long as its file is lent, and what it keeps until it is
//! forgotten: that a file is not lent just now says nothing of that.
//!
//! Nothing is written under its own name before it is whole: a write that was cut leaves a file that nothing reads.
//! What belongs to no place goes.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use sha2::{Digest as _, Sha256};

/// How a file is called before it is whole.
const PART: &str = "part-";
/// How the id of a place begins.
const PLACE: &str = "added-";
/// How the id of the place begins of a view whose file is lent.
pub const LENT: &str = "mesh-";

/// A view that was added.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Kept {
    /// Its place, by which it is known whichever version of it is there: `added-` and a number. None is given twice
    /// while the app runs.
    pub id: String,
    /// Its file's SHA-256, in small letters.
    pub sha256: String,
    /// The SHA-256 of the file that was put there first, from which its mark is drawn: so it keeps that too.
    pub mark: String,
    /// What it is called.
    pub name: String,
}

/// Where they lie.
#[derive(Debug)]
pub struct Shelf {
    dir: PathBuf,
    /// The places of those that are built in.
    built: Vec<&'static str>,
    /// The number of the last place that was given.
    last: AtomicU32,
    /// Held while a place changes: what is being put there belongs to none yet, and would be swept.
    alone: Mutex<()>,
    /// The files that lie elsewhere, by their SHA-256.
    lent: Mutex<BTreeMap<String, PathBuf>>,
    /// The places of such views that may be kept for: opened, and not forgotten since.
    guests: Mutex<BTreeSet<String>>,
}

impl Shelf {
    /// The one in `dir`, which is made when something is first put there, of an app with these `built` in and these `lent`
    /// ([`Shelf::lends`]). What a write that was cut left behind, or a taking away, goes: so there is one for a process,
    /// made before anything is added.
    pub fn at(
        dir: PathBuf,
        built: Vec<&'static str>,
        lent: impl IntoIterator<Item = (String, PathBuf)>,
    ) -> Self {
        let last = AtomicU32::new(0);
        let alone = Mutex::new(());
        let shelf = Self {
            dir,
            built,
            last,
            alone,
            lent: Mutex::new(lent.into_iter().collect()),
            guests: Mutex::default(),
        };
        let numbers = shelf.all().into_iter().filter_map(|kept| number(&kept.id));
        let last = numbers.max().unwrap_or(0);
        shelf.last.store(last, Ordering::Relaxed);
        shelf.sweep();
        shelf
    }

    /// All there are, by their names.
    pub fn all(&self) -> Vec<Kept> {
        let ids = self
            .names()
            .filter_map(|name| name.strip_suffix(".view").map(str::to_owned));
        let mut all: Vec<Kept> = ids.filter_map(|id| self.get(&id)).collect();
        all.sort_by_key(|kept| (kept.name.clone(), number(&kept.id)));
        all
    }

    /// The one at this place, if there is one.
    pub fn get(&self, id: &str) -> Option<Kept> {
        number(id)?;
        let said = fs::read_to_string(self.path(id, "view")).ok()?;
        let mut lines = said.splitn(3, '\n');
        let (sha256, mark, name) = (lines.next()?, lines.next()?, lines.next()?);
        let whole = is_hash(sha256) && is_hash(mark) && self.path(sha256, "wasm").is_file();
        whole.then(|| Kept {
            id: id.to_owned(),
            sha256: sha256.to_owned(),
            mark: mark.to_owned(),
            name: name.to_owned(),
        })
    }

    /// Puts a view that is called `name` in a place of its own, or in the place of `instead`, which it is a later version
    /// of. If that one was taken away meanwhile, it has a place of its own.
    ///
    /// # Errors
    /// What the system says of a file that cannot be written; then all is as it was.
    pub fn keep(&self, name: &str, file: &[u8], instead: Option<&str>) -> io::Result<Kept> {
        let sha256 = hash(file);
        let _alone = self.alone.lock().unwrap_or_else(PoisonError::into_inner);
        let place = instead.and_then(|id| self.get(id));
        let (id, mark) = match place {
            Some(was) => (was.id, was.mark),
            None => {
                let next = self.last.fetch_add(1, Ordering::Relaxed) + 1;
                (format!("{PLACE}{next}"), sha256.clone())
            }
        };
        self.write(&self.path(&sha256, "wasm"), &[file])?;
        let said = format!("{sha256}\n{mark}\n{name}");
        self.write(&self.path(&id, "view"), &[said.as_bytes()])?;
        self.sweep();
        Ok(Kept {
            id,
            sha256,
            mark,
            name: name.to_owned(),
        })
    }

    /// Takes the view at this place away, and all that is of it alone.
    ///
    /// # Errors
    /// What the system says; then it is there still.
    pub fn remove(&self, id: &str) -> io::Result<()> {
        if number(id).is_none() {
            return Ok(());
        }
        let _alone = self.alone.lock().unwrap_or_else(PoisonError::into_inner);
        match fs::remove_file(self.path(id, "view")) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => {
                self.sweep();
                Ok(())
            }
        }
    }

    /// The views whose files lie elsewhere are these now, by their SHA-256: what was compiled of any other goes. A file that
    /// is not what its hash says is not run.
    pub fn lends(&self, all: impl IntoIterator<Item = (String, PathBuf)>) {
        let _alone = self.alone.lock().unwrap_or_else(PoisonError::into_inner);
        *self.lent() = all.into_iter().collect();
        self.sweep();
    }

    fn lent(&self) -> MutexGuard<'_, BTreeMap<String, PathBuf>> {
        self.lent.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn guests(&self) -> MutexGuard<'_, BTreeSet<String>> {
        self.guests.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A view is opened at this place: if it is one of those that are lent, it may keep something from now on.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn opens(&self, id: &str) {
        if is_guest(id) {
            self.guests().insert(id.to_owned());
        }
    }

    /// What the views kept that are lent goes, of all of them; and one that is on the screen still keeps nothing more.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn forgets_lent(&self) {
        let _alone = self.alone.lock().unwrap_or_else(PoisonError::into_inner);
        self.guests().clear();
        for name in self.names().filter(|name| is_of_a_guest(name)) {
            let _ = fs::remove_file(self.dir.join(name));
        }
    }

    /// The file of this hash, which it is by that hash.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn file(&self, sha256: &str) -> io::Result<Vec<u8>> {
        let path = self.path(sha256, "wasm");
        let elsewhere = self.lent().get(sha256).cloned();
        let file = fs::read(elsewhere.filter(|_| !path.is_file()).unwrap_or(path))?;
        if hash(&file) == sha256 {
            Ok(file)
        } else {
            Err(io::Error::other("it is not the file that was put there"))
        }
    }

    /// What [`Shelf::keep_code`] was given of this file for this engine, whole and unchanged; or none.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn code(&self, sha256: &str, engine: &str) -> Option<Vec<u8>> {
        let mut code = fs::read(self.path(sha256, &format!("{engine}.code"))).ok()?;
        let said = code.hash_behind()?;
        (Sha256::digest(&code)[..] == said).then_some(code)
    }

    /// Keeps what the engine that `engine` stands for made of the file of this hash, in the place of what any made
    /// before.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn keep_code(&self, sha256: &str, engine: &str, code: &[u8]) -> io::Result<()> {
        let path = self.path(sha256, &format!("{engine}.code"));
        self.write(&path, &[code, &Sha256::digest(code)])?;
        let others = self.names().filter(|name| {
            name.starts_with(sha256) && name.ends_with(".code") && self.dir.join(name) != path
        });
        for name in others {
            let _ = fs::remove_file(self.dir.join(name));
        }
        Ok(())
    }

    /// Whether there is a place of this id: one of those that were added, of those built in, or of one that is lent.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn is_place(&self, id: &str) -> bool {
        self.built.contains(&id) || self.guests().contains(id) || self.get(id).is_some()
    }

    /// What the view at this place keeps.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn kept_for(&self, id: &str) -> io::Result<Vec<u8>> {
        fs::read(self.path(id, "keeps"))
    }

    /// Has the view at this place keep this from now on. Where there is no such place any more, nothing is written.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn keep_for(&self, id: &str, bytes: &[u8]) -> io::Result<()> {
        let _alone = self.alone.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.is_place(id) {
            return Ok(());
        }
        self.write(&self.path(id, "keeps"), &[bytes])
    }

    fn path(&self, whose: &str, what: &str) -> PathBuf {
        self.dir.join(format!("{whose}.{what}"))
    }

    fn names(&self) -> impl Iterator<Item = String> + use<> {
        let files = fs::read_dir(&self.dir).into_iter().flatten();
        files.filter_map(|file| file.ok()?.file_name().into_string().ok())
    }

    /// Takes away what is neither a place's nor its file's.
    fn sweep(&self) {
        let all = self.all().into_iter();
        let built = self.built.iter().map(|id| (*id).to_owned());
        let theirs = all.flat_map(|kept| [kept.id, kept.sha256]).chain(built);
        let lent: Vec<String> = self.lent().keys().cloned().collect();
        let theirs = theirs.chain(lent);
        let theirs: BTreeSet<String> = theirs.collect();
        for name in self.names() {
            let whose = name.split('.').next().unwrap_or_default();
            if !theirs.contains(whose) && !is_of_a_guest(&name) {
                let _ = fs::remove_file(self.dir.join(name));
            }
        }
    }

    /// Writes `path` with these `parts`, at once or not at all.
    fn write(&self, path: &Path, parts: &[&[u8]]) -> io::Result<()> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        fs::create_dir_all(&self.dir)?;
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let part = self.dir.join(format!("{PART}{next}"));
        let written = || -> io::Result<()> {
            let mut file = File::create(&part)?;
            for bytes in parts {
                file.write_all(bytes)?;
            }
            file.sync_all()?;
            drop(file);
            fs::rename(&part, path)
        };
        written().inspect_err(|_| {
            let _ = fs::remove_file(&part);
        })
    }
}

/// The number of a place, if this is the id of one.
fn number(id: &str) -> Option<u32> {
    let number = id.strip_prefix(PLACE)?.parse().ok()?;
    (format!("{PLACE}{number}") == id).then_some(number)
}

/// Whether this may be the id of a place of a view that is lent: letters that may be in a file's name.
fn is_guest(id: &str) -> bool {
    let letter = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    id.strip_prefix(LENT)
        .is_some_and(|name| (1..=63).contains(&name.len()) && name.bytes().all(letter))
}

/// Whether this is the name of a file that such a view keeps its things in.
fn is_of_a_guest(name: &str) -> bool {
    name.strip_suffix(".keeps").is_some_and(is_guest)
}

/// A file's SHA-256, as a view is known by.
pub fn hash(file: &[u8]) -> String {
    let hash = Sha256::digest(file);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The hash behind some bytes, off them.
trait Said {
    fn hash_behind(&mut self) -> Option<Vec<u8>>;
}

impl Said for Vec<u8> {
    fn hash_behind(&mut self) -> Option<Vec<u8>> {
        let at = self.len().checked_sub(Sha256::output_size())?;
        Some(self.split_off(at))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A directory of the test's own, gone after it.
    pub(crate) struct Dir(pub(crate) PathBuf);

    impl Dir {
        pub(crate) fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("bramble-stage-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }

        /// Of an app with one built in.
        pub(crate) fn shelf(&self) -> Shelf {
            self.lending(&[])
        }

        /// The same, with these lent.
        pub(crate) fn lending(&self, lent: &[(String, PathBuf)]) -> Shelf {
            Shelf::at(self.0.clone(), vec!["thicket"], lent.iter().cloned())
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
        assert_eq!(dir.shelf().all(), []);
        let spin = dir.shelf().keep("Spin", b"a view", None).expect("kept");
        let bees = dir.shelf().keep("Bees", b"another", None).expect("kept");
        // By another start of the app too, and by their names.
        assert_eq!(dir.shelf().all(), [bees.clone(), spin.clone()]);
        assert_eq!(dir.shelf().file(&spin.sha256).expect("read"), b"a view");

        let shelf = dir.shelf();
        let code = shelf.keep_code(&spin.sha256, "one", b"code");
        code.expect("kept");
        fs::write(shelf.path(&spin.id, "more"), b"its own").expect("written");
        shelf.remove(&spin.id).expect("removed");
        assert_eq!(shelf.all(), std::slice::from_ref(&bees));
        assert_eq!(shelf.names().count(), 2, "a place and its file");
        // Its place is not another's afterwards.
        let next = shelf.keep("Spin", b"a view", None).expect("kept");
        assert_ne!(next.id, spin.id);
    }

    #[test]
    fn a_later_version_takes_the_place_of_the_one_before() {
        let dir = Dir::new("later");
        let shelf = dir.shelf();
        let first = shelf.keep("Spin", b"one", None).expect("kept");
        let other = shelf.keep("Spin", b"other", None).expect("kept");
        let more = shelf.path(&first.id, "more");
        fs::write(&more, b"its own").expect("written");

        let id = Some(first.id.as_str());
        let second = shelf.keep("Spin", b"two", id).expect("kept");
        assert_eq!((&second.id, &second.mark), (&first.id, &first.mark));
        assert_eq!(second.sha256, hash(b"two"));
        assert_eq!(shelf.all(), [second.clone(), other.clone()]);
        assert!(shelf.file(&first.sha256).is_err(), "nobody has it now");
        assert!(more.is_file(), "what is the place's stays");
        assert_eq!(dir.shelf().all(), [second, other]);

        // Taken away while the later one was made ready: that is added all the same.
        shelf.remove(&first.id).expect("removed");
        let third = shelf.keep("Spin", b"three", id).expect("kept");
        assert_ne!(third.id, first.id);
        assert!(!more.exists());
    }

    #[test]
    fn machine_code_is_its_engines_and_whole() {
        let dir = Dir::new("code");
        let shelf = dir.shelf();
        let Kept { sha256, .. } = shelf.keep("Spin", b"a view", None).expect("kept");
        assert_eq!(shelf.code(&sha256, "one"), None);
        shelf.keep_code(&sha256, "one", b"for one").expect("kept");
        assert_eq!(shelf.code(&sha256, "one").as_deref(), Some(&b"for one"[..]));
        assert_eq!(shelf.code(&sha256, "two"), None);
        shelf.keep_code(&sha256, "two", b"for two").expect("kept");
        assert_eq!(shelf.code(&sha256, "one"), None, "nobody needs it now");

        let path = shelf.path(&sha256, "two.code");
        let whole = fs::read(&path).expect("read");
        for bad in 0..whole.len() {
            fs::write(&path, &whole[..bad]).expect("written");
            assert_eq!(shelf.code(&sha256, "two"), None, "cut at {bad}");
            let mut other = whole.clone();
            other[bad] ^= 1;
            fs::write(&path, &other).expect("written");
            assert_eq!(shelf.code(&sha256, "two"), None, "another byte at {bad}");
        }
    }

    #[test]
    fn what_was_cut_is_not_there_and_goes() {
        let dir = Dir::new("cut");
        let shelf = dir.shelf();
        let bees = shelf.keep("Bees", b"another", None).expect("kept");
        let gone = hash(b"a view");
        // An app that ended in the middle of adding one, and one that did in the middle of taking one away.
        for name in [
            "part-0".to_owned(),
            format!("{gone}.wasm"),
            format!("{gone}.one.code"),
            "added-7.more".to_owned(),
        ] {
            fs::write(dir.0.join(name), b"half").expect("written");
        }
        assert_eq!(shelf.all(), std::slice::from_ref(&bees));
        let shelf = dir.shelf();
        assert_eq!(shelf.all(), std::slice::from_ref(&bees));
        assert_eq!(shelf.names().count(), 2);
        // A file that became another is not run.
        fs::write(shelf.path(&bees.sha256, "wasm"), b"other").expect("written");
        assert!(shelf.file(&bees.sha256).is_err());
        // No name leads out of the directory.
        assert_eq!(shelf.get("../../else"), None);
        assert_eq!(shelf.get("added-07"), None);
        assert!(shelf.remove("../../else").is_ok());
    }

    #[test]
    fn one_that_is_lent_has_its_code_here_while_it_is_and_its_things_until_they_are_forgotten() {
        let (dir, elsewhere) = (Dir::new("lent"), Dir::new("lent-from"));
        fs::create_dir_all(&elsewhere.0).expect("a directory");
        let lent = |bytes: &[u8]| {
            let file = elsewhere.0.join(hash(bytes));
            fs::write(&file, bytes).expect("written");
            (hash(bytes), file)
        };
        let (one, two) = (lent(b"one"), lent(b"two"));
        let shelf = dir.lending(std::slice::from_ref(&one));
        assert_eq!(shelf.all(), [], "no card of this app's");
        assert_eq!(shelf.file(&one.0).expect("read"), b"one");
        assert!(shelf.file(&two.0).is_err());
        shelf.keep_code(&one.0, "one", b"code").expect("kept");
        let place = "mesh-sparks";
        assert!(!shelf.is_place(place), "it was not opened");
        shelf.opens(place);
        shelf.keep_for(place, b"a little").expect("kept");

        // By the next start, and beside one that is added.
        let shelf = dir.lending(std::slice::from_ref(&one));
        shelf.keep("Bees", b"bees", None).expect("kept");
        let code = shelf.code(&one.0, "one");
        assert_eq!(code.as_deref(), Some(&b"code"[..]));
        // A later version: only the code of that is wanted, and it finds what the first kept.
        shelf.lends([two.clone()]);
        assert_eq!(shelf.code(&one.0, "one"), None);
        assert_eq!(shelf.file(&two.0).expect("read"), b"two");
        assert_eq!(shelf.kept_for(place).expect("there"), b"a little");
        // A file that became another is not run.
        fs::write(&two.1, b"other").expect("written");
        assert!(shelf.file(&two.0).is_err());

        // None is lent now, which says nothing of what they kept.
        let shelf = dir.shelf();
        shelf.opens(place);
        assert_eq!(shelf.kept_for(place).expect("there"), b"a little");
        shelf.forgets_lent();
        shelf.keep_for(place, b"more").expect("nothing to write");
        assert!(shelf.kept_for(place).is_err());
        assert_eq!(shelf.all().len(), 1, "what is added stays");
        // No name leads out of the directory.
        for id in ["mesh-", "mesh-../else", "mesh-A", "else"] {
            shelf.opens(id);
            assert!(!shelf.is_place(id), "{id}");
        }
    }
}
