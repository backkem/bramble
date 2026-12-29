//! The workbench: a computer with a person's own tools that a box runs (decision 0096), at which one sits here as at any app.
//! What is on its screen draws itself, by a view that finds the workbench at a port of this computer (decision 0120). What there is
//! to say of it, and its file, is [`home::Bench`]'s.

use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bramble_native_host::WorkbenchKey;
use bramble_window::{Reached, Said, Where};
use home::Home;
use home::bench::Files;

/// The view, among the components.
pub(crate) const VIEW: &str = "node-bramble-tty-view.wasm";

/// Where the workbench comes from, as the command line says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Named {
    /// Another program on this computer runs it, a `brambled` with its box in this directory: where that answers and what opens it is
    /// in a file there (decision 0127).
    Behind(PathBuf),
    /// This box runs the one in this file, which stays where it is.
    In(PathBuf),
}

impl Named {
    pub(crate) fn of(word: String) -> Result<Self, String> {
        let at = PathBuf::from(word);
        match at.is_dir() {
            false => Ok(Self::In(at)),
            true if WorkbenchKey::read(&at).is_some() => Ok(Self::Behind(at)),
            true => Err(format!(
                "{}: no box here that has had a workbench, or its workbench-key is not to be read",
                at.display()
            )),
        }
    }
}

/// The workbench, and how one sits at it.
pub(crate) struct Bench {
    its: home::Bench,
    at: Where,
    /// The view one sits at it by, or why there is none.
    view: Result<Arc<[u8]>, String>,
}

impl Deref for Bench {
    type Target = home::Bench;

    fn deref(&self) -> &home::Bench {
        &self.its
    }
}

impl DerefMut for Bench {
    fn deref_mut(&mut self) -> &mut home::Bench {
        &mut self.its
    }
}

fn reached((port, host, key): (u16, String, String)) -> Reached {
    let key = Some(key);
    Reached { port, host, key }
}

impl Bench {
    /// The one of the box in this directory, which another program runs.
    pub(crate) fn behind(files: Files, dir: &Path, view: Result<Arc<[u8]>, String>) -> Self {
        let dir = dir.to_owned();
        Self {
            its: home::Bench::theirs(files),
            at: Arc::new(move || home::entry::terminal(&dir).map(reached)),
            view,
        }
    }

    /// The one of this box, if it has one; it may be `named` by the command line.
    pub(crate) fn of(
        home: &Arc<Home>,
        files: Files,
        named: bool,
        view: Result<Arc<[u8]>, String>,
    ) -> Self {
        let home = Arc::clone(home);
        let at = move || home.terminal().map(reached);
        Self {
            its: home::Bench::of_the_box(files, named),
            at: Arc::new(at),
            view,
        }
    }

    /// It is opened: the view one sits at it by, and where it is.
    ///
    /// # Errors
    /// It cannot be, and why.
    pub(crate) fn opens(&mut self) -> Result<(Arc<[u8]>, Where), Arc<str>> {
        let view = self.view.clone().map_err(Arc::<str>::from)?;
        self.its.opens()?;
        Ok((view, Arc::clone(&self.at)))
    }

    /// Takes what there is to say of it; gives back the address of a link that is followed.
    pub(crate) fn hears<'a>(&mut self, said: &'a Said) -> Option<&'a str> {
        match said {
            Said::Joins(why) => self.joins(Some(why)),
            Said::Joined => self.joins(None),
            Said::Told((number, words)) => self.tells(*number, words),
            Said::Hears(words) => self.its.hears(words),
            Said::Follow(address) => return Some(address),
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn what_its_view_says_is_its_line() {
        let files = Files::at(Path::new("none"));
        let mut bench = Bench::behind(files, Path::new("none"), Ok([].into()));
        bench.opens().unwrap();
        assert_eq!(&*bench.says(), "Connecting");
        bench.hears(&Said::Joined);
        bench.hears(&Said::Told((7770, "The home is nearly full".into())));
        assert_eq!(&*bench.says(), "The home is nearly full");
        bench.hears(&Said::Joins("It is starting.".into()));
        assert_eq!(&*bench.says(), "It is starting.");
        assert_eq!(bench.hears(&Said::Follow("a".into())), Some("a"));
    }
}
