//! Where one is.

use std::sync::Arc;

use look::Rolled;

/// The places there are always, for a device that is in a mesh.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    /// The mesh's apps. The one Back leaves the app from.
    #[default]
    Apps,
    /// Its boxes.
    Mesh,
    /// This phone's part in it.
    Settings,
}

impl Tab {
    pub(crate) const ALL: [Tab; 3] = [Tab::Apps, Tab::Mesh, Tab::Settings];

    const fn word(self) -> &'static str {
        match self {
            Tab::Apps => "apps",
            Tab::Mesh => "mesh",
            Tab::Settings => "settings",
        }
    }
}

/// What one goes into, and back from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    /// What there is to a phone that is in no mesh.
    Settings,
    /// What the box says.
    Says,
    /// The app of this name.
    App(Arc<str>),
    /// The box of this id.
    Box(Arc<str>),
    /// The workbench: its development environments.
    Bench,
}

impl Page {
    fn word(&self) -> String {
        match self {
            Page::Settings => "settings".to_owned(),
            Page::Says => "says".to_owned(),
            Page::Bench => "workbench".to_owned(),
            Page::App(name) => format!("app/{name}"),
            Page::Box(id) => format!("box/{id}"),
        }
    }

    fn of(word: &str) -> Option<Page> {
        match (word, word.split_once('/')) {
            ("settings", _) => Some(Page::Settings),
            ("says", _) => Some(Page::Says),
            ("workbench", _) => Some(Page::Bench),
            (_, Some(("app", name))) => Some(Page::App(name.into())),
            (_, Some(("box", id))) => Some(Page::Box(id.into())),
            _ => None,
        }
    }
}

/// What is on the sheet over a screen. Leaving the mesh is asked about twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asks {
    /// The way to add an app.
    Add,
    /// Whether an app is a later version of the one that has its name.
    Replace,
    /// Whether to remove an app.
    Remove,
    /// Whether to take one of the mesh's out of it.
    RemoveApp,
    /// Whether to remove a development environment.
    RemoveDevenv,
    /// Whether to delete what was worked on at a workbench that is gone.
    Work,
    /// The way to let another device into the mesh.
    Device,
    /// What this one is to be called.
    Name,
    /// Whether to leave it.
    Leave,
    /// Whether to delete what this phone holds of it.
    Delete,
}

/// A page, and how far it is scrolled.
#[derive(Clone, Debug)]
pub(crate) struct At {
    pub(crate) page: Page,
    pub(crate) rolled: Rolled,
}

/// Where one is. How far what it names is scrolled is one place in all its clones.
#[derive(Clone, Debug, Default)]
pub(crate) struct Nav {
    /// The place in the bar; none for a phone that is in no mesh, which has no bar.
    tab: Option<Tab>,
    /// How far each of the places is scrolled.
    pub(crate) tops: [Rolled; 3],
    /// The pages gone into from each of the places, and from the way into a mesh; none twice.
    paths: [Vec<At>; 4],
    asks: Option<Asks>,
}

impl Nav {
    fn path(&self) -> &Vec<At> {
        &self.paths[self.tab.map_or(3, |tab| tab as usize)]
    }

    fn path_mut(&mut self) -> &mut Vec<At> {
        &mut self.paths[self.tab.map_or(3, |tab| tab as usize)]
    }

    pub(crate) fn tab(&self) -> Option<Tab> {
        self.tab
    }

    /// The page one is at; none at the top of where one is.
    pub(crate) fn page(&self) -> Option<&At> {
        self.path().last()
    }

    /// How many pages one is in.
    pub(crate) fn deep(&self) -> usize {
        self.path().len()
    }

    /// Whether the boxes are listed here, where one of them is shown beside them.
    pub(crate) fn lists(&self) -> bool {
        self.tab == Some(Tab::Mesh) && self.deep() < 2
    }

    /// Whether one is at the same place in both.
    pub(crate) fn is(&self, other: &Nav) -> bool {
        let page = |nav: &Nav| nav.page().map(|at| at.page.clone());
        (self.tab, self.asks, page(self)) == (other.tab, other.asks, page(other))
    }

    pub(crate) fn asks(&self) -> Option<Asks> {
        self.asks
    }

    /// The phone is in a mesh, or in none: nothing is left of where one was in the other.
    pub(crate) fn within(&mut self, within: bool) {
        if self.tab.is_some() != within {
            *self = Nav {
                tab: within.then_some(Tab::Apps),
                ..Nav::default()
            };
        }
    }

    /// The first page there is no more, and all gone into from it, are gone.
    pub(crate) fn only(&mut self, there: impl Fn(&Page) -> bool) {
        for path in &mut self.paths {
            let gone = path.iter().position(|at| !there(&at.page));
            path.truncate(gone.unwrap_or(path.len()));
        }
    }

    /// To a place, where one was in it; to its top from the place itself, and there to where it begins.
    pub(crate) fn go(&mut self, tab: Tab) {
        self.asks = None;
        if self.tab == Some(tab) {
            let path = &mut self.paths[tab as usize];
            if path.is_empty() {
                self.tops[tab as usize].to_top();
            }
            path.clear();
        }
        self.tab = Some(tab);
    }

    /// Into a page; back to it if one came through it.
    pub(crate) fn enter(&mut self, page: Page) {
        let path = self.path_mut();
        match path.iter().position(|at| at.page == page) {
            Some(through) => path.truncate(through + 1),
            None => path.push(At {
                page,
                rolled: Rolled::new(),
            }),
        }
    }

    /// Into a page that takes the place of any other gone into there: one of a list beside it.
    pub(crate) fn pick(&mut self, page: Page) {
        self.path_mut().clear();
        self.enter(page);
    }

    pub(crate) fn ask(&mut self, asks: Option<Asks>) {
        self.asks = asks;
    }

    /// Where the way back leads from here; none out of the app. The sheet is closed first; then it goes up
    /// one page, and from the top of any other place to the apps, not through the places one came by.
    pub(crate) fn back(&self) -> Option<Nav> {
        let mut to = self.clone();
        if to.asks.take().is_some() || to.path_mut().pop().is_some() {
            return Some(to);
        }
        if matches!(to.tab, None | Some(Tab::Apps)) {
            return None;
        }
        to.tab = Some(Tab::Apps);
        to.paths[Tab::Apps as usize].clear();
        Some(to)
    }

    /// It as bytes, for when the system has ended the app and opens it again: the place and the pages gone into
    /// from it, a word a line. Neither the sheet nor how far it is scrolled is in them.
    pub(crate) fn to_bytes(&self) -> Vec<u8> {
        let place = self.tab.map_or("out", Tab::word).to_owned();
        let pages = self.path().iter().map(|at| at.page.word());
        let words: Vec<String> = [place].into_iter().chain(pages).collect();
        words.join("\n").into_bytes()
    }

    /// What [`Nav::to_bytes`] made of it, or where one is at first.
    pub(crate) fn kept(bytes: &[u8]) -> Nav {
        let mut words = str::from_utf8(bytes).unwrap_or("").split('\n');
        let place = words.next();
        let tab = Tab::ALL.into_iter().find(|tab| Some(tab.word()) == place);
        let mut nav = Nav {
            tab,
            ..Nav::default()
        };
        if tab.is_some() || place == Some("out") {
            words.filter_map(Page::of).for_each(|page| nav.enter(page));
        }
        nav
    }
}
