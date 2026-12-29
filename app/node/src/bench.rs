//! The workbench as an app's screens have it: its card, the line beside it while one sits at it, and the file it is in.
//!
//! It is one file, of hundreds of megabytes, and there is one of it. A file that is added gets a place in a directory of the
//! app's own, each under a number no other had there (`3.wasm`), since the box reads it while it runs; `is` there has the number of
//! the one that is worked at.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use screens::{From, Own, Place, WORKBENCH};

use crate::home::Home;
use crate::node::Shown;
use crate::workbench::{Next, Workbench};

/// What it is called to people where nothing says so of itself.
const NAME: &str = "Workbench";

/// What a workbench tells beside what it writes: words for its person.
const NOTICE: u16 = 7770;

/// How it is with it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Is {
    /// Another program's.
    Theirs,
    /// The box's, as that says.
    Box(Workbench),
    /// A file is copied, to be the next.
    Comes,
}

/// The workbench, or that there is none, and what it said of itself since it was opened.
#[derive(Debug)]
pub struct Bench {
    is: Is,
    /// What the last one was called, for as long as the box says nothing of it.
    called: Option<String>,
    /// Another, that the box makes ready while one sits at this one.
    next: Option<Next>,
    /// It was named at the start, and is neither changed nor removed here.
    named: bool,
    files: Files,
    /// Where the machine code of its pieces is kept, if that is to go with it.
    code: Option<PathBuf>,
    /// What no workbench needs any more is still to go from there, and an environment that is made ready may need it.
    clears: bool,
    /// The file that was worked at before the last change.
    before: Option<PathBuf>,
    /// Why it is not joined, while it is not.
    joins: Option<Arc<str>>,
    /// What its view says, before there is anything on its screen.
    view_says: Option<Arc<str>>,
    /// Its last word to its person, until it takes that back.
    notice: Option<Arc<str>>,
    /// Where what is said to it goes, as it says that itself.
    goes: Arc<str>,
}

impl Bench {
    /// Another program's.
    pub fn theirs(files: Files) -> Self {
        Self::new(Is::Theirs, true, files)
    }

    /// The box's, if that has one; it may be `named` by whoever started the program. What is in `files` and is not worked at
    /// goes, half copies too.
    pub fn of_the_box(files: Files, named: bool) -> Self {
        files.sweeps();
        Self::new(Is::Box(Workbench::No), named, files)
    }

    fn new(is: Is, named: bool, files: Files) -> Self {
        Self {
            is,
            called: None,
            next: None,
            named,
            files,
            code: None,
            clears: false,
            before: None,
            joins: None,
            view_says: None,
            notice: None,
            goes: "".into(),
        }
    }

    /// Has the machine code that no workbench there needs any more go from this directory, the box's compile cache, once the
    /// box runs with another or with none. Whatever else is there and was not used since that run began goes too, and is
    /// compiled anew when it is asked for.
    pub fn clears(self, code: PathBuf) -> Self {
        Self {
            code: Some(code),
            ..self
        }
    }

    /// Where its files lie.
    pub fn files(&self) -> &Files {
        &self.files
    }

    /// Takes what the box says of it now. Whether that is news; and why one that was added is not to be had, if it is not.
    pub fn hears_of(&mut self, shown: &Shown) -> (bool, Option<String>) {
        let news = self.says_box(shown.workbench.clone(), shown.next.clone());
        if news {
            let there = matches!(self.is, Is::Box(Workbench::Here(_) | Workbench::No));
            self.clears = there && self.is_settled();
        }
        if self.clears && !shown.makes_devenv() {
            self.clears = false;
            if let Some((code, since)) = self.code.as_ref().zip(shown.began) {
                unused(code, since);
            }
        }
        if !news {
            return (false, None);
        }
        let fails = self.fails();
        if fails.is_some() {
            // The one before is that of the next start too.
            let _ = self.files.turns(self.before.as_deref());
        }
        if self.is_settled() {
            // The box has let go of the one before.
            self.files.sweeps();
        }
        (
            true,
            fails.map(|why| format!("The workbench was not added: {why}")),
        )
    }

    /// Has the box work at the workbench in this file from now on, or at none. The file is one of [`Bench::files`].
    ///
    /// # Errors
    /// It is no workbench's, or that is not kept for the next start.
    pub fn works_at(&mut self, home: &Arc<Home>, file: Option<PathBuf>) -> Result<(), String> {
        let told = home.works_at(file.clone());
        self.turned(told, file.as_deref())
    }

    /// Takes the workbench away, and what was worked on there with it. The owner has been asked.
    ///
    /// # Errors
    /// It could not be deleted, or not be marked to be.
    pub fn deletes_work(&mut self, home: &Arc<Home>) -> Result<(), String> {
        let told = home.deletes_work();
        self.turned(told, None)
    }

    /// The box was told of this one, or that there is none.
    fn turned(&mut self, told: Result<(), String>, file: Option<&Path>) -> Result<(), String> {
        self.comes(false);
        told?;
        self.before = self.files.is();
        let turned = self.files.turns(file);
        turned.map_err(|error| format!("It is not kept for the next start: {error}"))
    }

    /// The box says this of it now, and of the one that is to take its place. Whether that is news.
    fn says_box(&mut self, now: Workbench, next: Option<Next>) -> bool {
        let is = Is::Box(now);
        // Until the copy is there, the one before runs on.
        let news =
            !matches!(self.is, Is::Theirs | Is::Comes) && (&self.is, &self.next) != (&is, &next);
        if news {
            (self.is, self.next) = (is, next);
            if let Is::Box(Workbench::Here(says) | Workbench::Comes(says, _)) = &self.is {
                self.called = Some(says.name.clone());
            }
            if let Some(Next::Comes(says, _)) = &self.next {
                self.called = Some(says.name.clone());
            }
        }
        news
    }

    /// Why the other one cannot be had, for which the box stays with this one.
    fn fails(&self) -> Option<Arc<str>> {
        match &self.next {
            Some(Next::Fails(why)) => Some(Arc::clone(why)),
            _ => None,
        }
    }

    /// Whether the box has just the one, and reads no other file.
    fn is_settled(&self) -> bool {
        !matches!(self.next, Some(Next::Comes(..)))
            && !matches!(self.is, Is::Comes | Is::Box(Workbench::Changes))
    }

    /// A file is being copied, or that is over.
    pub fn comes(&mut self, on: bool) {
        self.is = match on {
            true => Is::Comes,
            false => Is::Box(Workbench::Changes),
        };
    }

    /// Whether there is one that another would take the place of.
    pub fn is_there(&self) -> bool {
        self.is != Is::Box(Workbench::No)
    }

    /// Why no other can be had in its place now.
    pub fn stays(&self) -> Option<&'static str> {
        let comes = matches!(self.is, Is::Comes | Is::Box(Workbench::Changes));
        if self.named {
            Some("The workbench here was named at the start of Bramble, and stays")
        } else if comes || matches!(self.next, Some(Next::Comes(..))) {
            Some("Another workbench is being made ready")
        } else {
            None
        }
    }

    /// Its card, if there is one.
    pub fn card(&self) -> Option<Own> {
        let (name, about, unopened) = match &self.is {
            // The box makes its first ready.
            Is::Box(Workbench::No) => match &self.next {
                Some(Next::Comes(says, _)) => (&*says.name, String::new(), None),
                _ => return None,
            },
            Is::Box(Workbench::Here(says) | Workbench::Comes(says, _)) => {
                (&*says.name, format!("Workbench, {}", says.version), None)
            }
            Is::Box(Workbench::Fails(why)) => (NAME, String::new(), Some(Arc::clone(why))),
            Is::Box(Workbench::Changes) => {
                (self.called.as_deref().unwrap_or(NAME), String::new(), None)
            }
            Is::Theirs | Is::Comes => (NAME, String::new(), None),
        };
        let from = match &self.is {
            Is::Comes | Is::Box(Workbench::No | Workbench::Changes | Workbench::Comes(..)) => {
                From::Coming
            }
            _ if self.named => From::Beside,
            _ => From::File,
        };
        let parts = match (&self.is, &self.next) {
            (Is::Box(Workbench::Comes(_, parts)), _) | (_, Some(Next::Comes(_, parts))) => {
                Some((parts.done, parts.all))
            }
            _ => None,
        };
        Some(Own {
            id: WORKBENCH.into(),
            name: name.into(),
            about: about.into(),
            from,
            mark: "".into(),
            shows: None,
            unopened,
            parts,
            hears: false,
            goes: Arc::clone(&self.goes),
            place: Place::Inside,
        })
    }

    /// It is opened.
    ///
    /// # Errors
    /// It cannot be, and why.
    pub fn opens(&mut self) -> Result<(), Arc<str>> {
        if let Is::Box(Workbench::Fails(why)) = &self.is {
            return Err(Arc::clone(why));
        }
        (self.joins, self.notice) = (Some("Connecting".into()), None);
        self.view_says = None;
        Ok(())
    }

    /// Its view is joined to it, or is not, and why.
    pub fn joins(&mut self, why: Option<&str>) {
        self.joins = why.map(Arc::from);
    }

    /// It tells what is no part of its screen: a number, and words.
    pub fn tells(&mut self, number: u16, words: &str) {
        if number == NOTICE {
            self.notice = (!words.is_empty()).then(|| words.into());
        }
    }

    /// Where what is said to it goes, in its own words.
    pub fn hears(&mut self, goes: &str) {
        self.goes = goes.into();
    }

    /// Where what is said to it goes, if its person was not told that yet: to be read and agreed to before the microphone is
    /// opened for it ([`Bench::told`]).
    pub fn asks_to_hear(&self) -> Option<Arc<str>> {
        let new = !self.goes.is_empty() && self.files.told().as_deref() != Some(&*self.goes);
        new.then(|| Arc::clone(&self.goes))
    }

    /// Its person was told this, and is not asked again until it is another.
    pub fn told(&self, goes: &str) {
        // Else they are asked once more.
        let _ = self.files.tells(goes);
    }

    /// Its view says this of itself, or nothing.
    pub fn hears_view(&mut self, says: &str) {
        self.view_says = (!says.is_empty()).then(|| says.into());
    }

    /// The line beside it.
    pub fn says(&self) -> Arc<str> {
        let says = [&self.joins, &self.view_says, &self.notice];
        let first = says.into_iter().flatten().next();
        first.map_or_else(|| "".into(), Arc::clone)
    }
}

/// Takes the machine code away that was not used `since`: a compile cache says of each when it was used last, as its time.
fn unused(code: &Path, since: SystemTime) {
    for file in fs::read_dir(code).into_iter().flatten().flatten() {
        let its = file.path().extension().is_some_and(|is| is == "cwasm");
        let used = file.metadata().and_then(|meta| meta.modified());
        if its && used.is_ok_and(|used| used < since) {
            let _ = fs::remove_file(file.path());
        }
    }
}

/// Where the files of those that were added lie.
#[derive(Clone, Debug)]
pub struct Files(PathBuf);

impl Files {
    /// Those in the app's own directory.
    pub fn at(dir: &Path) -> Self {
        Self(dir.join("workbench"))
    }

    /// The one that is worked at.
    pub fn is(&self) -> Option<PathBuf> {
        let number: u32 = fs::read_to_string(self.0.join("is")).ok()?.parse().ok()?;
        Some(self.0.join(format!("{number}.wasm")))
    }

    /// What its person was told last of where their words go.
    fn told(&self) -> Option<String> {
        fs::read_to_string(self.0.join("told")).ok()
    }

    fn tells(&self, goes: &str) -> io::Result<()> {
        fs::create_dir_all(&self.0)?;
        fs::write(self.0.join("told"), goes)
    }

    /// Copies this file here, whole or not at all. It takes as long as the disk does.
    ///
    /// # Errors
    /// What the system says; then nothing of it is here.
    pub fn copies(&self, from: &Path) -> io::Result<PathBuf> {
        let part = self.part()?;
        let copied = fs::copy(from, &part).and_then(|_| {
            // What was read only where it came from is this program's here.
            File::options().append(true).open(&part)?.sync_all()
        });
        self.whole(copied, &part)
    }

    /// Moves this file here, which is whole and on the same disk.
    ///
    /// # Errors
    /// What the system says; then it is where it was.
    pub fn takes(&self, whole: &Path) -> io::Result<PathBuf> {
        let file = self.part()?.with_extension("wasm");
        fs::rename(whole, &file)?;
        Ok(file)
    }

    /// The name of one more that is not whole yet.
    fn part(&self) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.0)?;
        let number = |file: &PathBuf| file.file_stem()?.to_str()?.parse::<u32>().ok();
        let last = self.all().iter().filter_map(number).max().unwrap_or(0);
        Ok(self.0.join(format!("{}.part", last + 1)))
    }

    fn whole(&self, written: io::Result<()>, part: &Path) -> io::Result<PathBuf> {
        let file = part.with_extension("wasm");
        let done = written.and_then(|()| fs::rename(part, &file));
        done.map(|()| file).inspect_err(|_| {
            let _ = fs::remove_file(part);
        })
    }

    /// This is the one that is worked at from now on, or none is.
    pub fn turns(&self, to: Option<&Path>) -> io::Result<()> {
        let is = self.0.join("is");
        match to.and_then(Path::file_stem) {
            Some(number) => {
                let part = self.0.join("is.part");
                fs::write(&part, number.to_string_lossy().as_bytes())?;
                fs::rename(part, is)
            }
            None if is.exists() => fs::remove_file(is),
            None => Ok(()),
        }
    }

    /// Takes away all but that one, as far as nobody has it open.
    pub fn sweeps(&self) {
        let is = self.is();
        for file in self.all() {
            if Some(&file) != is.as_ref() {
                let _ = fs::remove_file(file);
            }
        }
    }

    fn all(&self) -> Vec<PathBuf> {
        let files = fs::read_dir(&self.0).into_iter().flatten().flatten();
        let files = files.map(|file| file.path());
        let its = |file: &PathBuf| {
            file.extension()
                .is_some_and(|is| is == "wasm" || is == "part")
        };
        files.filter(its).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_line_is_the_nearest_to_now() {
        let mut bench = Bench::theirs(Files::at(Path::new("none")));
        bench.opens().unwrap();
        assert_eq!(&*bench.says(), "Connecting");
        bench.joins(None);
        assert_eq!(&*bench.says(), "");
        bench.tells(NOTICE, "The home is nearly full");
        bench.joins(Some("It is starting."));
        assert_eq!(&*bench.says(), "It is starting.");
        bench.joins(None);
        bench.hears_view("Starting");
        bench.tells(0, "a title");
        assert_eq!(&*bench.says(), "Starting", "nothing is seen yet");
        bench.hears_view("");
        assert_eq!(&*bench.says(), "The home is nearly full");
        bench.tells(NOTICE, "");
        bench.hears("It goes to its maker.");
        bench.tells(7771, "1");
        assert_eq!(&*bench.says(), "", "that is for its page");
        assert_eq!(&*bench.card().unwrap().goes, "It goes to its maker.");
    }

    #[test]
    fn who_speaks_is_told_first_and_once() {
        let dir = std::env::temp_dir().join(format!("bramble-told-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut bench = Bench::theirs(Files::at(&dir));
        assert!(bench.asks_to_hear().is_none(), "it says nothing of it");
        bench.hears("It goes to its maker.");
        let goes = bench.asks_to_hear().expect("a sentence");
        assert_eq!(&*goes, "It goes to its maker.");
        assert!(bench.asks_to_hear().is_some(), "nobody agreed yet");
        bench.told(&goes);
        let mut next = Bench::theirs(Files::at(&dir));
        next.hears(&goes);
        assert!(bench.asks_to_hear().is_none() && next.asks_to_hear().is_none());
        next.hears("It goes to another.");
        assert!(next.asks_to_hear().is_some());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn its_card_is_as_the_box_says() {
        let mut bench = Bench::of_the_box(Files::at(Path::new("none")), false);
        assert!(bench.card().is_none() && !bench.is_there());
        bench.comes(true);
        assert!(!bench.says_box(Workbench::No, None), "a copy is under way");
        assert_eq!(bench.card().unwrap().from, From::Coming);
        assert!(bench.stays().is_some());
        bench.comes(false);
        assert!(bench.says_box(Workbench::Fails("It is gone.".into()), None));
        let card = bench.card().unwrap();
        assert_eq!(
            (card.from, card.unopened.as_deref()),
            (From::File, Some("It is gone."))
        );
        assert_eq!(&*bench.opens().err().unwrap(), "It is gone.");
        assert!(bench.stays().is_none() && bench.is_there());
    }

    #[test]
    fn another_is_made_ready_beside_it() {
        let says = |version: &str| {
            let (name, about, version) = ("lines".into(), "A shell".into(), version.into());
            Arc::new(crate::workbench::Says {
                name,
                about,
                version,
            })
        };
        let parts = |done, all| crate::workbench::Parts { done, all };
        let mut bench = Bench::of_the_box(Files::at(Path::new("none")), false);
        bench.says_box(Workbench::Comes(says("7"), parts(2, 9)), None);
        let card = bench.card().unwrap();
        assert_eq!((card.from, card.parts), (From::Coming, Some((2, 9))));
        assert!(bench.stays().is_none(), "it is given up for another");

        // The very first is made ready beside a box that has none, and is seen.
        bench.says_box(Workbench::No, Some(Next::Comes(says("7"), parts(3, 9))));
        let card = bench.card().unwrap();
        assert_eq!((&*card.name, card.from), ("lines", From::Coming));
        assert_eq!(card.parts, Some((3, 9)));

        let comes = Next::Comes(says("8"), parts(3, 9));
        assert!(bench.says_box(Workbench::Here(says("7")), Some(comes)));
        let card = bench.card().unwrap();
        assert_eq!((card.from, card.parts), (From::File, Some((3, 9))));
        assert!(bench.opens().is_ok() && bench.stays().is_some() && !bench.is_settled());

        let fails = Next::Fails("It is none.".into());
        assert!(bench.says_box(Workbench::Here(says("7")), Some(fails)));
        assert_eq!(bench.fails().as_deref(), Some("It is none."));
        assert!(bench.stays().is_none() && bench.card().unwrap().parts.is_none());
    }

    #[test]
    fn machine_code_goes_that_the_last_run_did_not_use() {
        let dir = std::env::temp_dir().join(format!("bramble-code-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let hour = std::time::Duration::from_secs(3600);
        let began = SystemTime::now() - hour;
        for (name, used) in [
            ("a.cwasm", began - hour),
            ("b.cwasm", began + hour),
            ("c", began - hour),
        ] {
            let file = File::create(dir.join(name)).unwrap();
            file.set_modified(used).unwrap();
        }
        unused(&dir, began);
        let there = ["a.cwasm", "b.cwasm", "c"].map(|name| dir.join(name).exists());
        assert_eq!(there, [false, true, true]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn one_file_is_worked_at_and_the_others_go() {
        let dir = std::env::temp_dir().join(format!("bramble-bench-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let files = Files::at(&dir);
        assert!(files.is().is_none());
        files.turns(None).unwrap();
        fs::create_dir_all(&dir).unwrap();
        let from = dir.join("from");
        fs::write(&from, "one").unwrap();
        let one = files.copies(&from).unwrap();
        files.turns(Some(&one)).unwrap();
        fs::write(&from, "two").unwrap();
        let two = files.copies(&from).unwrap();
        assert_eq!(files.is().as_ref(), Some(&one), "until it is turned to");
        files.turns(Some(&two)).unwrap();
        fs::write(two.with_file_name("9.part"), "cut").unwrap();
        files.sweeps();
        assert_eq!(files.all(), std::slice::from_ref(&two));
        assert_eq!(fs::read(files.is().unwrap()).unwrap(), b"two");
        assert!(files.copies(&dir.join("none")).is_err());
        let three = files.takes(&from).unwrap();
        assert!(three != two && !from.exists());
        files.turns(None).unwrap();
        files.sweeps();
        assert!(files.is().is_none() && files.all().is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }
}
