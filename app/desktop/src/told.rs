//! What the program was started with: its options beside the window's, and where the box is.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bramble_native_host::{Compiler, Machine};
use home::{Home, Node, Place, Reach};
use screens::Here;

use crate::bench::{Named, VIEW};
use home::bench::Files;

/// The program, and its directory.
pub(crate) const NAME: &str = "bramble-desktop";
/// Where the machine's browser opens the mesh's apps: one of this program's own, so that a page keeps its address and a
/// `brambled` beside it its port.
const PORT: u16 = 47090;
/// What a box is made of, where it was built in (`build.rs`).
const BUILT: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/components.rs"));
/// Where a mesh meets that is begun here, if the build named it.
const RELAY: Option<&str> = option_env!("BRAMBLE_RELAY");

/// What was said.
#[derive(Debug)]
pub(crate) struct Told {
    /// The apps of this computer's own.
    pub(crate) files: Vec<String>,
    /// No box runs, and there is a mesh to look at all the same.
    pub(crate) made_up: bool,
    /// The app's directory.
    pub(crate) dir: PathBuf,
    /// The workbench that was named.
    pub(crate) workbench: Option<Named>,
    components: Option<PathBuf>,
    relay: Option<String>,
    reach: Reach,
    port: u16,
}

/// Reads the words that are not the window's; the app's things are in `dir`.
pub(crate) fn told(words: Vec<String>, dir: PathBuf) -> Result<Told, String> {
    let mut told = Told {
        files: Vec::new(),
        made_up: false,
        dir,
        workbench: None,
        components: None,
        relay: RELAY.filter(|relay| !relay.is_empty()).map(str::to_owned),
        reach: Reach::default(),
        port: PORT,
    };
    let mut words = words.into_iter();
    while let Some(word) = words.next() {
        let mut value = || words.next().ok_or_else(|| format!("{word} wants a value"));
        match word.as_str() {
            "--made-up" => told.made_up = true,
            "--components" => told.components = Some(value()?.into()),
            "--relay" => told.relay = Some(value()?).filter(|relay| relay != "none"),
            "--workbench" => told.workbench = Some(Named::of(value()?)?),
            "--way-out" => told.reach.grant = value()?,
            "--roots" => {
                let file = value()?;
                let text = std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?;
                told.reach.roots = Some(text);
            }
            "--stun" => told.reach.stun = Some(value()?).filter(|stun| stun != "none"),
            "--port" => {
                let port = value()?;
                told.port = port.parse().map_err(|_| format!("{word}: {port}"))?;
            }
            other if other.starts_with("--") => return Err(format!("{other} is no option")),
            _ => told.files.push(word),
        }
    }
    Ok(told)
}

/// What this computer calls itself.
fn system() -> String {
    let name = std::env::var("COMPUTERNAME").ok();
    let name = name.or_else(|| std::fs::read_to_string("/etc/hostname").ok());
    name.unwrap_or_default()
}

/// The components beside the program, where none are built in and nobody says.
fn beside() -> Result<PathBuf, String> {
    let program = std::env::current_exe().map_err(|e| format!("the program's place: {e}"))?;
    let dir = program
        .parent()
        .unwrap_or(Path::new("."))
        .join("components");
    match dir.is_dir() {
        true => Ok(dir),
        false => Err("this program was built without the box's components: name their directory by --components".into()),
    }
}

/// Two programs with one box would each write its disks.
fn alone(dir: &Path) -> Result<File, String> {
    let wrong = |e: std::io::Error| format!("{}: {e}", dir.display());
    std::fs::create_dir_all(dir).map_err(wrong)?;
    let file = File::create(dir.join("running")).map_err(wrong)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => {
            Err(format!("another program has the box in {}", dir.display()))
        }
        Err(TryLockError::Error(e)) => Err(wrong(e)),
    }
}

/// A file that says whether the box goes on without a window.
const KEEPS: &str = "keeps-running";

/// What is in it once its owner has said that the box is not to.
const NOT: &[u8] = b"not";

/// Whether nobody has ever said if it is to.
pub(crate) fn never_said(dir: &Path) -> bool {
    !dir.join(KEEPS).exists()
}

/// Whether the box of the app in this directory goes on when its window is closed.
pub(crate) fn keeps(dir: &Path) -> bool {
    std::fs::read(dir.join(KEEPS)).is_ok_and(|said| said != NOT)
}

/// Has it so from now on.
pub(crate) fn keeps_on(dir: &Path, on: bool) -> Result<(), String> {
    let file = dir.join(KEEPS);
    let says = if on { &[] } else { NOT };
    let done = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&file, says));
    done.map_err(|e| format!("{}: {e}", file.display()))
}

impl Told {
    /// The view by which one sits at a workbench.
    pub(crate) fn terminal(&self) -> Result<Arc<[u8]>, String> {
        let built = BUILT.iter().find(|(name, _)| *name == VIEW);
        if let (None, Some((_, bytes))) = (&self.components, built) {
            return Ok((*bytes).into());
        }
        let from = self.components.clone().map_or_else(beside, Ok)?.join(VIEW);
        let bytes = std::fs::read(&from);
        bytes
            .map(Into::into)
            .map_err(|e| format!("{}: {e}", from.display()))
    }

    /// The directory of the box whose workbench is shown.
    pub(crate) fn bench_at(&self) -> PathBuf {
        match &self.workbench {
            Some(Named::Behind(dir)) => dir.clone(),
            _ => self.dir.join("box"),
        }
    }

    /// The box, not started, and what keeps its directory for this program alone while it is had; `changed` is called when
    /// what there is to show of it did, on any thread.
    pub(crate) fn home(
        &self,
        changed: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<(Arc<Home>, File), String> {
        let dir = self.dir.clone();
        let (components, built) = match &self.components {
            Some(components) => (components.clone(), &[][..]),
            None if BUILT.is_empty() => (beside()?, BUILT),
            None => (dir.join("components"), BUILT),
        };
        let alone = alone(&dir)?;
        let compiled = dir.join("compiled");
        let place = Place {
            here: Here::Computer,
            dir: dir.join("box"),
            components,
            built,
            machine: Arc::new(move || {
                Arc::new(Compiler::open(Some(compiled.clone()))) as Arc<dyn Machine>
            }),
            engine: None,
            port: self.port,
            name: None,
            low_power: false,
            reach: self.reach.clone(),
            zone: None,
            workbench: match &self.workbench {
                Some(Named::In(file)) => Some(file.clone()),
                Some(Named::Behind(_)) => None,
                None => Files::at(&self.dir).is(),
            },
        };
        // What the box says is on its screen; a program with a window has nowhere else to say it.
        let node = Node::new(
            Here::Computer,
            Box::new(move || changed()),
            Box::new(|_| {}),
        );
        let home = Home::new(Arc::new(node), place, dir, system(), self.relay.clone());
        Ok((home, alone))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_is_one_programs() {
        let dir =
            std::env::temp_dir().join(format!("bramble-desktop-alone-{}", std::process::id()));
        let has = alone(&dir).unwrap();
        assert!(alone(&dir).unwrap_err().starts_with("another program"));
        drop(has);
        assert!(alone(&dir).is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn it_is_known_whether_anybody_said_if_it_goes_on() {
        let dir =
            std::env::temp_dir().join(format!("bramble-desktop-keeps-{}", std::process::id()));
        assert!(never_said(&dir) && !keeps(&dir));
        for on in [true, false, true] {
            keeps_on(&dir, on).unwrap();
            assert!(!never_said(&dir) && keeps(&dir) == on);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_programs_words_are_told_from_its_files() {
        let words = |words: &str| told(words.split(' ').map(str::to_owned).collect(), "d".into());
        let told = words("a.wasm --made-up --relay none --port 0 b.wasm").unwrap();
        assert_eq!(told.files, ["a.wasm", "b.wasm"]);
        assert!(told.made_up && told.relay.is_none() && told.port == 0);
        assert!(words("--port many").is_err());
        let bench = |named: &str| words(&format!("--workbench {named}")).unwrap().workbench;
        assert_eq!(bench("shell.wasm"), Some(Named::In("shell.wasm".into())));
        assert_eq!(words("--other").unwrap_err(), "--other is no option");
    }
}
