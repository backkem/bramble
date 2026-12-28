//! The development environments installed in a box (decision 0117): files of one form
//! (`bramble-devenv`) in `<box dir>/devenvs/`, one for each, called `<name>.wasm` as it calls itself.
//!
//! [`add`], [`take`] and [`remove`] change what is there; a box with a workbench starts one device beside it
//! for each at its next start. A file is software its owner chose, and none of the box's own: a box
//! that is [`forgotten`](crate::forget()) keeps it, and no device of the box may open the folder.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bramble_devenv::{Layout, Refused, Says};
use sha2::{Digest as _, Sha256};

pub use bramble_devenv::{Devenv, Workbench};

use crate::files::Inside;

/// The folder in a box's directory that holds them.
pub(crate) const FOLDER: &str = "devenvs";
/// How the name of a file there begins that is not whole yet.
const HALF: char = '~';

/// An environment's file, read.
#[derive(Clone, Debug)]
pub struct Installed {
    /// What it says of itself.
    pub devenv: Devenv,
    /// Its file.
    pub file: PathBuf,
    /// The file's length.
    pub bytes: u64,
    /// How many bytes of it a host compiles at once at most: the component, or a piece of its code (decision 0119) that is larger.
    pub largest: u64,
    /// How many bytes of it are compiled in all: the component and its pieces.
    pub compiled: u64,
}

/// What a machine has to give, in bytes; `None` where nobody could say, which is then not judged.
#[derive(Clone, Copy, Debug, Default)]
pub struct Free {
    /// Memory.
    pub memory: Option<u64>,
    /// Room on the disk that holds the box.
    pub disk: Option<u64>,
}

/// What a compile takes beside what it takes for the code.
const COMPILER: u64 = 50 * MB;
const MB: u64 = 1_000_000;

impl Installed {
    /// About how much memory making its machine code takes, and how much of the disk it takes with that code. Measured, not
    /// known: 25 times what is compiled at once (0117, 0119), and four times all that is compiled, beside the file itself.
    #[must_use]
    pub fn wants(&self) -> (u64, u64) {
        let memory = self.largest.saturating_mul(25).saturating_add(COMPILER);
        let disk = self.compiled.saturating_mul(4).saturating_add(self.bytes);
        (memory, disk)
    }

    /// Why it may be too large for a machine with so much free, in words. It keeps nobody from installing it: whoever does
    /// may know better, and memory comes and goes.
    #[must_use]
    pub fn tight(&self, free: Free) -> Option<String> {
        let (memory, disk) = self.wants();
        let short = [
            ("of memory", memory, free.memory),
            ("on the disk", disk, free.disk),
        ];
        let short = short.into_iter().filter_map(|(of, wants, free)| {
            let free = free.filter(|free| *free < wants)?;
            let (wants, free) = (wants.div_ceil(MB), free / MB);
            Some(format!("about {wants} MB {of}, where {free} MB are free"))
        });
        let short: Vec<_> = short.collect();
        let name = &self.devenv.name;
        (!short.is_empty())
            .then(|| format!("{name} may not fit here: it takes {}", short.join(", and ")))
    }
}

/// The file `path`, its length, and where its parts are.
fn parts<S: Says>(path: &Path) -> Result<(File, u64, Layout<S>), String> {
    parted(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn parted<S: Says>(path: &Path) -> Result<(File, u64, Layout<S>), Box<dyn std::error::Error>> {
    let mut file = File::open(path)?;
    let bytes = file.metadata()?.len();
    let mut range = |at: u64, n: u32| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        file.seek(SeekFrom::Start(at))?;
        let mut read = Vec::new();
        (&mut file).take(n.into()).read_to_end(&mut read)?;
        Ok(read)
    };
    let layout = bramble_devenv::read(bytes, &mut range)?;
    Ok((file, bytes, layout))
}

/// What there is of an environment's file, if a box may have a device of its name and port.
fn fitting((file, bytes, layout): (File, u64, Layout)) -> Result<(File, u64, Layout), String> {
    let refused = bramble_box::Beside {
        name: layout.says.name.clone(),
        port: layout.says.port,
    };
    refused.check().map_err(|e| e.to_string())?;
    Ok((file, bytes, layout))
}

fn layout(path: &Path) -> Result<(File, u64, Layout), String> {
    fitting(parts(path)?)
}

/// A component its owner brought, in a file that is held open: read when it is compiled, and each of its
/// pieces (decision 0119) apart, so that no more of the file is in memory than what is compiled then.
#[derive(Clone, Debug)]
pub(crate) struct Part {
    inside: Arc<Inside>,
    component: u64,
    /// Where each piece of its code begins, and its length, by its import's name.
    pieces: Arc<BTreeMap<String, (u64, u64)>>,
}

impl Part {
    /// The component `path`, which says nothing of itself.
    pub(crate) fn open(path: &Path) -> Result<Part, String> {
        Ok(opened::<()>(path)?.1)
    }

    /// How many bytes of it are compiled whole, and how many pieces are beside them.
    pub(crate) fn sizes(&self) -> (u64, usize) {
        (self.component, self.pieces.len())
    }

    /// The bytes that are compiled whole.
    pub(crate) fn component(&self) -> std::io::Result<Vec<u8>> {
        self.inside.range(0, self.component)
    }

    /// The piece of this name.
    pub(crate) fn piece(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        let at = self.pieces.get(name);
        at.map(|&(at, len)| self.inside.range(at, len)).transpose()
    }
}

/// What the file `path` says of itself, its component and its files, as a host uses them.
pub(crate) fn opened<S: Says>(path: &Path) -> Result<(S, Part, Arc<Inside>), String> {
    let (file, _, layout) = parts::<S>(path)?;
    let by_name = |all: Vec<(String, u64, u64)>| -> BTreeMap<_, _> {
        all.into_iter().map(|(n, at, len)| (n, (at, len))).collect()
    };
    let inside = Arc::new(Inside {
        file: Mutex::new(file),
        parts: by_name(layout.files),
    });
    let part = Part {
        inside: Arc::clone(&inside),
        component: layout.component,
        pieces: Arc::new(by_name(layout.pieces)),
    };
    Ok((layout.says, part, inside))
}

/// An environment's file as its host uses it.
pub(crate) fn open(path: &Path) -> Result<(Devenv, Part, Arc<Inside>), String> {
    layout(path)?;
    opened(path)
}

/// What the file `path` is, if it is an environment's; why not, in words.
pub fn read(path: &Path) -> Result<Installed, String> {
    layout(path).map(|parts| of(path, parts))
}

/// The same for a file that may be anything: none for one that does not say it is an environment, and why, in words
/// without the path, for one that does and is wrong, or that is a component cut short.
pub fn find(path: &Path) -> Result<Option<Installed>, String> {
    match parted(path) {
        Ok(parts) => fitting(parts).map(|parts| Some(of(path, parts))),
        Err(e) => match e.downcast_ref::<Refused>() {
            Some(Refused::NotAComponent | Refused::SaysNothing(_)) => Ok(None),
            _ => Err(e.to_string()),
        },
    }
}

fn of(path: &Path, (_, bytes, layout): (File, u64, Layout)) -> Installed {
    let pieces = layout.pieces.iter().map(|(_, _, length)| *length);
    let largest = pieces.clone().fold(layout.component, u64::max);
    let compiled = pieces.fold(layout.component, u64::saturating_add);
    Installed {
        devenv: layout.says,
        file: path.to_owned(),
        bytes,
        largest,
        compiled,
    }
}

/// What the workbench's one file `path` (decision 0119) says of itself, if it is one; why not, in words.
pub fn workbench(path: &Path) -> Result<Workbench, String> {
    parts(path).map(|(_, _, layout)| layout.says)
}

/// Those installed in the box at `dir`, by name; for a file there that is none, why not.
pub fn installed(dir: &Path) -> Vec<Result<Installed, String>> {
    let entries = fs::read_dir(dir.join(FOLDER)).into_iter().flatten();
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "wasm"))
        .collect();
    files.sort_unstable();
    let named = |found: Installed| {
        let stem = found.file.file_stem().and_then(|s| s.to_str());
        if stem == Some(&found.devenv.name) {
            Ok(found)
        } else {
            Err(format!(
                "{}: it calls itself {}",
                found.file.display(),
                found.devenv.name
            ))
        }
    };
    let all = files.iter().map(|f| read(f).and_then(named));
    all.collect()
}

/// Whether the box at `dir` can have this one too, or why not, in words.
pub fn has_place(dir: &Path, new: &Installed) -> Result<(), String> {
    let there = installed(dir);
    let others = (there.iter().flatten()).filter(|i| i.devenv.name != new.devenv.name);
    if others.count() >= bramble_box::MAX_BESIDE {
        return Err(format!(
            "{} are installed already, and a box takes no more: remove one first",
            bramble_box::MAX_BESIDE
        ));
    }
    Ok(())
}

/// Moves the environment's file `from`, which is whole and on the box's disk, into the box at `dir`, as [`add`] copies one.
/// What is refused stays where it is.
pub fn take(dir: &Path, from: &Path) -> Result<Installed, String> {
    let new = read(from)?;
    has_place(dir, &new)?;
    let folder = dir.join(FOLDER);
    let to = folder.join(format!("{}.wasm", new.devenv.name));
    let moved = fs::create_dir_all(&folder).and_then(|()| fs::rename(from, &to));
    #[cfg(unix)]
    let moved = moved.and_then(|()| File::open(&folder)?.sync_all());
    moved.map_err(|e| format!("moving it to {}: {e}", to.display()))?;
    Ok(Installed { file: to, ..new })
}

/// Takes away what is there of copies that were cut short. Nobody may be adding one meanwhile.
pub fn sweep(dir: &Path) {
    let entries = fs::read_dir(dir.join(FOLDER)).into_iter().flatten();
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(HALF) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Copies the environment's file `from` into the box at `dir`, in the place of one of its name, and
/// returns it with its SHA-256 as hex. Whole or not at all: it takes its name once it is flushed.
/// The box takes it at its next start.
pub fn add(dir: &Path, from: &Path) -> Result<(Installed, String), String> {
    let new = read(from)?;
    has_place(dir, &new)?;
    let folder = dir.join(FOLDER);
    let to = folder.join(format!("{}.wasm", new.devenv.name));
    let beside = folder.join(format!("{HALF}{}", new.devenv.name));
    let copied = (|| -> std::io::Result<String> {
        fs::create_dir_all(&folder)?;
        let (mut from, mut out) = (File::open(from)?, File::create(&beside)?);
        let (mut hash, mut buf) = (Sha256::new(), vec![0; 1 << 20]);
        loop {
            let n = from.read(&mut buf)?;
            let Some(bytes) = buf.get(..n).filter(|b| !b.is_empty()) else {
                break;
            };
            hash.update(bytes);
            out.write_all(bytes)?;
        }
        out.sync_all()?;
        drop(out);
        fs::rename(&beside, &to)?;
        #[cfg(unix)]
        File::open(&folder)?.sync_all()?;
        let hex = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        Ok(hex)
    })();
    let hash = copied.map_err(|e| {
        let _ = fs::remove_file(&beside);
        format!("copying it to {}: {e}", to.display())
    })?;
    Ok((Installed { file: to, ..new }, hash))
}

/// Takes the environment `name` out of the box at `dir`: its device does not start again, and what it kept in
/// the box (`<dir>/beside-<name>/`) stays, for the next of that name.
pub fn remove(dir: &Path, name: &str) -> Result<(), String> {
    // Only what is a name leads to a file of the folder's.
    let is_name = bramble_box::Beside {
        name: name.to_owned(),
        port: 1,
    };
    is_name.check().map_err(|e| e.to_string())?;
    let file = dir.join(FOLDER).join(format!("{name}.wasm"));
    fs::remove_file(&file).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("no environment {name:?} is installed"),
        _ => format!("{}: {e}", file.display()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(name: &str) -> String {
        format!(
            "bramble-devenv 1\nname {name}\nabout Apps\nversion 1\nat 8080\nmark {name}.json\n\
             verb check a\nverb test b\nverb build c\nguide app d\n"
        )
    }

    fn file(name: &str, held: &[u8]) -> Vec<u8> {
        let devenv = Devenv::parse(&text(name)).unwrap();
        let mut all = b"\0asm\x0d\0\x01\0".to_vec();
        all.extend(bramble_devenv::description(&devenv).unwrap());
        all.extend(bramble_devenv::file_head("settings", held.len() as u64).unwrap());
        all.extend(held);
        all
    }

    #[test]
    fn what_does_not_fit_is_said_with_both_numbers() {
        let file = |component: u64, pieces: &[u64]| Installed {
            devenv: Devenv::parse(&text("js")).unwrap(),
            file: PathBuf::new(),
            bytes: 130 * MB,
            largest: pieces.iter().copied().fold(component, u64::max),
            compiled: component + pieces.iter().sum::<u64>(),
        };
        let cut = file(2 * MB, &[MB; 24]);
        assert_eq!(cut.wants(), (100 * MB, 234 * MB));
        assert_eq!(file(26 * MB, &[]).wants(), (700 * MB, 234 * MB), "in one");
        assert_eq!(file(MB, &[3 * MB]).wants().0, 125 * MB, "a piece is larger");
        let tight = |memory, disk| cut.tight(Free { memory, disk });
        assert_eq!(tight(Some(100 * MB), Some(234 * MB)), None);
        assert_eq!(tight(None, None), None, "nobody could say");
        assert_eq!(
            tight(Some(100 * MB - 1), Some(20 * MB)).unwrap(),
            "js may not fit here: it takes about 100 MB of memory, where 99 MB are free, and about 234 MB on the disk, where 20 MB are free"
        );
        let disk = tight(None, Some(0)).unwrap();
        assert!(disk.contains("disk") && !disk.contains("memory"), "{disk}");
        // Numbers a file states, whatever they are.
        assert_eq!(file(u64::MAX, &[]).wants().0, u64::MAX);
    }

    /// Told apart from any other file by what it says of itself; one that is wrong is that, and not something else.
    #[test]
    fn it_is_found_among_other_files() {
        let path = std::env::temp_dir().join(format!("bramble-find-{}", std::process::id()));
        let found = |bytes: &[u8]| {
            fs::write(&path, bytes).unwrap();
            find(&path).map(|found| found.map(|i| i.devenv.name))
        };
        let whole = file("js", b"one");
        assert_eq!(found(&whole), Ok(Some("js".to_owned())));
        let bench = Workbench::parse("bramble-workbench 1\nname a\nabout b\nversion 1\n").unwrap();
        let bench = bramble_devenv::workbench_description(&bench).unwrap();
        let bench = [b"\0asm\x0d\0\x01\0".as_slice(), &bench].concat();
        for other in [
            &bench[..],
            b"\0asm\x01\0\0\0",
            b"\0asm\x0d\0\x01\0",
            b"text",
            b"",
        ] {
            assert_eq!(found(other), Ok(None));
        }
        let wrong = String::from_utf8_lossy(&whole).replace("at 8080", "at eigh");
        for wrong in [wrong.as_bytes(), &whole[..whole.len() - 1]] {
            let why = found(wrong).unwrap_err();
            assert!(
                why.contains("not in the form") && !why.contains("bramble-find"),
                "{why}"
            );
        }
        fs::remove_file(&path).unwrap();
        assert!(find(&path).is_err());
    }

    #[test]
    fn environments_are_added_listed_replaced_and_removed() {
        let dir = std::env::temp_dir().join(format!("bramble-devenvs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let from = dir.join("download.wasm");
        let names = |dir: &Path| -> Vec<_> {
            let all = installed(dir).into_iter();
            all.map(|i| i.map_or_else(|e| e, |i| i.devenv.name))
                .collect()
        };
        assert!(names(&dir).is_empty());
        for (name, held) in [("js", "one"), ("abc", "x"), ("js", "two!")] {
            fs::write(&from, file(name, held.as_bytes())).unwrap();
            let (new, hash) = add(&dir, &from).unwrap();
            assert_eq!((new.devenv.name.as_str(), hash.len()), (name, 64));
        }
        assert_eq!(names(&dir), ["abc", "js"]);

        // The files in it are read by ranges, and the component is what is before them.
        let (_, component, inside) = open(&dir.join("devenvs").join("js.wasm")).unwrap();
        assert_eq!(component.component().unwrap(), b"\0asm\x0d\0\x01\0");
        assert_eq!(component.piece("code-1").unwrap(), None);
        assert_eq!(
            inside.read("settings", 1, 100).unwrap(),
            Some(b"wo!".to_vec())
        );
        assert_eq!(inside.read("settings", 4, 1).unwrap(), Some(Vec::new()));
        assert_eq!(inside.read("other", 0, 1).unwrap(), None);
        // A file that is replaced while it is open is read as it was.
        fs::write(&from, file("js", b"three")).unwrap();
        add(&dir, &from).unwrap();
        assert_eq!(
            inside.read("settings", 0, 9).unwrap(),
            Some(b"two!".to_vec())
        );
        drop(inside);

        fs::write(&from, b"\0asm\x0d\0\x01\0").unwrap();
        assert!(
            add(&dir, &from)
                .unwrap_err()
                .contains("no development environment")
        );
        assert_eq!(names(&dir), ["abc", "js"], "nothing left of what is none");
        for n in 0..6u8 {
            let name = format!("e-{}", char::from(b'a' + n));
            fs::write(&from, file(&name, b"")).unwrap();
            add(&dir, &from).unwrap();
        }
        fs::write(&from, file("ninth", b"")).unwrap();
        assert!(add(&dir, &from).unwrap_err().contains("remove one first"));
        assert!(take(&dir, &from).unwrap_err().contains("remove one first"));
        assert!(from.is_file(), "it stays where it was");

        // One that is moved there, and what a cut copy left.
        fs::write(&from, file("js", b"four")).unwrap();
        let four = take(&dir, &from).unwrap();
        assert!(four.file.is_file() && !from.exists());
        fs::write(dir.join(FOLDER).join("~cut"), b"half").unwrap();
        sweep(&dir);
        assert_eq!(fs::read_dir(dir.join(FOLDER)).unwrap().count(), 8);
        assert_eq!(names(&dir).len(), 8);

        assert!(remove(&dir, "../download").is_err());
        assert!(remove(&dir, "none").unwrap_err().contains("installed"));
        remove(&dir, "js").unwrap();
        assert!(!names(&dir).contains(&"js".to_owned()));
        let _ = fs::remove_dir_all(&dir);
    }
}
