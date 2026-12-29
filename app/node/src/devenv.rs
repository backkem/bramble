//! The development environments of the box's workbench (Bramble's decisions 0117 and 0124): files that say so of themselves,
//! installed by the box's own code. The box takes one at a start, so it starts anew for it; what is made of an
//! environment's code is made while it runs, a piece at a time, and what was cut short is gone on with at the next start.

use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};

use bramble_native_host::devenv as host;
pub use bramble_native_host::devenv::{Free, Installed};
use screens::{Arrives, Comes, Devenv, Instead, Made};

use crate::home::Home;
use crate::join::sentence;
use crate::node::{Node, Shown};
use crate::workbench::Next;

/// The environment in this file, if it is one; none for any other file.
///
/// # Errors
/// It is one, or a component, that is wrong or not whole, in a sentence.
pub fn find(file: &Path) -> Result<Option<Installed>, String> {
    host::find(file).map_err(|why| sentence(&why))
}

/// How the box's host calls the device of one ([`Making::device`](bramble_native_host::Making)).
const BESIDE: &str = "beside-";

impl Shown {
    /// The one that this device of the box is, if it is one's.
    pub(crate) fn devenv(&mut self, device: &str) -> Option<&mut Devenv> {
        let name = device.strip_prefix(BESIDE)?;
        self.devenvs.iter_mut().find(|devenv| *devenv.name == *name)
    }

    /// The box runs no more: what of them is not ready is gone on with when it does.
    pub(crate) fn devenvs_wait(&mut self) {
        for devenv in &mut self.devenvs {
            if matches!(devenv.made, Made::Comes(..)) {
                devenv.made = Made::Waits;
            }
        }
    }

    /// Whether one is being made ready.
    pub(crate) fn makes_devenv(&self) -> bool {
        let mut all = self.devenvs.iter();
        all.any(|devenv| matches!(devenv.made, Made::Comes(..)))
    }

    /// Whether the box runs, or ran last, with a workbench, and does not make another ready.
    fn is_settled(&self) -> bool {
        self.runs_with.is_some() && !matches!(self.next, Some(Next::Comes(..)))
    }
}

impl Node {
    /// Those that are installed in the box at `dir` now. For a run that begins (`anew`) all are still to be made ready; else
    /// those are that were not there, or not in this version, and they wait for the next.
    pub(crate) fn finds_devenvs(&self, dir: &Path, anew: bool) {
        let all: Vec<_> = host::installed(dir).into_iter().flatten().collect();
        let runs = self.running();
        self.change(|shown| {
            let was = std::mem::take(&mut shown.devenvs);
            let still = |new: &Installed| {
                let same = |was: &&Devenv| {
                    *was.name == *new.devenv.name && *was.version == *new.devenv.version
                };
                was.iter().find(same).filter(|_| !anew)
            };
            let all = all.iter().map(|new| Devenv {
                name: (&*new.devenv.name).into(),
                version: (&*new.devenv.version).into(),
                made: still(new).map_or(Made::Comes(0, 0), |was| was.made.clone()),
            });
            shown.devenvs = all.collect();
            if !runs {
                shown.devenvs_wait();
            }
            shown.waits = !anew;
            if !anew {
                shown.starts_with_another();
            }
        });
    }

    /// This one is on its way into the box.
    fn devenv_comes(&self, new: &Installed) {
        let comes = Devenv {
            name: (&*new.devenv.name).into(),
            version: (&*new.devenv.version).into(),
            made: Made::Comes(0, 0),
        };
        self.change(|shown| {
            shown.devenvs.retain(|devenv| devenv.name != comes.name);
            shown.devenvs.push(comes);
            shown.devenvs.sort_by(|a, b| a.name.cmp(&b.name));
        });
    }
}

impl Home {
    /// What its owner is to be asked before this one is installed ([`Comes::asks`], [`Comes::says`]), on a device with so
    /// much free ([`free`](bramble_native_host::free::at) says it, where the caller knows no better).
    ///
    /// # Errors
    /// It cannot be had now, and why.
    pub fn asks_devenv(&self, new: &Installed, free: Free) -> Result<Comes, String> {
        let name = &new.devenv.name;
        let (place, node) = (self.place(), self.node());
        if place.workbench.is_none() {
            return Err(format!(
                "{name} is a development environment, for a workbench, and there is none here yet. Add that first."
            ));
        }
        let shown = node.shown();
        let runs = node.running() && shown.runs_with.is_some();
        if runs && !shown.is_settled() {
            return Err("Another workbench is being made ready.".to_owned());
        }
        host::has_place(&place.dir, new).map_err(|why| sentence(&why))?;
        Ok(Comes {
            name: (&**name).into(),
            instead: Instead::Devenv(Arrives {
                again: shown.devenvs.iter().any(|devenv| *devenv.name == **name),
                anew: runs,
                works: runs && node.works(),
                tight: new.tight(free).map(|why| sentence(&why).into()),
            }),
        })
    }

    /// Installs the environment in this file, in the place of one of its name; its owner has been asked. The box starts anew
    /// with it, if it runs with a workbench. A file that is `whole` and lies on the box's disk is moved, and is gone if it is
    /// refused; any other is copied, and stays.
    pub fn adds_devenv(self: &Arc<Self>, file: PathBuf, whole: bool) {
        self.node().unopened(None);
        self.works("a development environment", move |home| {
            let _alone = home.devenvs.lock().unwrap_or_else(PoisonError::into_inner);
            let dir = home.place().dir;
            let added = host::read(&file).and_then(|new| {
                home.node().devenv_comes(&new);
                match whole {
                    true => host::take(&dir, &file),
                    false => host::add(&dir, &file).map(|(new, _)| new),
                }
            });
            match added {
                Ok(new) => {
                    let (name, version) = (&new.devenv.name, &new.devenv.version);
                    let said = format!("installed the development environment {name}, {version}");
                    home.node().tell(&said);
                    home.has_other_devenvs(&dir);
                }
                Err(why) => {
                    if whole {
                        let _ = std::fs::remove_file(&file);
                    }
                    home.node().finds_devenvs(&dir, false);
                    home.fails(&format!("The development environment was not added: {why}"));
                }
            }
        });
    }

    /// Takes the environment of this name out of the box, ready or not; its owner has been asked. The box starts anew without
    /// it, if it runs with a workbench.
    pub fn removes_devenv(self: &Arc<Self>, name: Arc<str>) {
        self.node().unopened(None);
        self.works("a development environment", move |home| {
            let _alone = home.devenvs.lock().unwrap_or_else(PoisonError::into_inner);
            let dir = home.place().dir;
            match host::remove(&dir, &name) {
                Ok(()) => {
                    let said = format!("removed the development environment {name}");
                    home.node().tell(&said);
                    home.has_other_devenvs(&dir);
                }
                Err(why) => home.fails(&format!("{name} was not removed: {why}")),
            }
        });
    }

    fn has_other_devenvs(&self, dir: &Path) {
        self.node().finds_devenvs(dir, false);
        self.starts_with_devenvs();
    }

    /// The box starts anew, if it runs with a workbench and there are environments installed that this run knows nothing of. One
    /// that makes another workbench ready does so for that, and with both.
    pub(crate) fn starts_with_devenvs(&self) {
        let shown = self.node().shown();
        if self.node().running() && shown.waits && shown.is_settled() {
            self.starts_with_workbench();
        }
    }
}
