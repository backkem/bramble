//! What the program has the system do for its owner: show a page in their browser, ask them for a file, have an icon by the
//! clock while its window is closed. With no window nobody is asked, no browser is opened and no icon shown: the remote
//! control says which file it is, is told the page, and chooses at the icon.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// What a file is picked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    /// The owner's key, to be read.
    Key,
    /// A file to copy the key to.
    KeyCopy,
    /// An app, to be added.
    App,
}

/// What is chosen at the icon by the clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    /// The window again.
    Open,
    /// The end of the program.
    Quit,
}

impl Choice {
    /// In the order of the menu.
    pub(crate) const ALL: [Self; 2] = [Self::Open, Self::Quit];

    /// What it is called there.
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::Open => "Open Bramble",
            Self::Quit => "Quit",
        }
    }
}

/// The ways of both.
#[derive(Clone)]
pub(crate) struct Hands {
    /// A person is before a window.
    seen: bool,
    wakes: Arc<dyn Fn() + Send + Sync>,
    did: Arc<Mutex<Did>>,
    /// The box whose workbench a browser is let into from here.
    dir: Arc<Path>,
}

#[derive(Default)]
struct Did {
    /// What is asked for and not answered.
    asked: Option<Pick>,
    /// What was picked, or nothing was.
    picked: Vec<(Pick, Result<Option<PathBuf>, String>)>,
    /// The page that was to be shown last, where there is no browser.
    page: Option<String>,
    /// The icon is there, or would be where there is a window.
    icon: bool,
    #[cfg(windows)]
    tray: Option<crate::windows::Tray>,
    /// What was chosen at it.
    chosen: Vec<Choice>,
}

impl Hands {
    /// `dir`: the box's whose workbench this program shows.
    pub(crate) fn new(seen: bool, wakes: Arc<dyn Fn() + Send + Sync>, dir: &Path) -> Self {
        Self {
            seen,
            wakes,
            did: Arc::default(),
            dir: dir.into(),
        }
    }

    fn did<R>(&self, does: impl FnOnce(&mut Did) -> R) -> R {
        does(&mut self.did.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Has the owner pick a file, unless they are already asked.
    pub(crate) fn picks(&self, what: Pick) {
        let asks = self.did(|did| {
            let asks = did.asked.is_none();
            did.asked.get_or_insert(what);
            asks
        });
        if !asks || !self.seen {
            return;
        }
        #[cfg(windows)]
        {
            let hands = self.clone();
            crate::windows::pick(what, move |picked| {
                hands.picked(picked);
            });
        }
        #[cfg(not(windows))]
        self.picked(Err("No file can be picked here yet".to_owned()));
    }

    /// That is what was picked.
    fn picked(&self, picked: Result<Option<PathBuf>, String>) -> bool {
        let asked = self.did(|did| {
            let asked = did.asked.take();
            did.picked.extend(asked.map(|what| (what, picked)));
            asked.is_some()
        });
        (self.wakes)();
        asked
    }

    /// Takes what was picked since.
    pub(crate) fn taken(&self) -> Vec<(Pick, Result<Option<PathBuf>, String>)> {
        self.did(|did| std::mem::take(&mut did.picked))
    }

    /// Shows this page of the box's in the owner's browser. Why it is not shown.
    pub(crate) fn browses(&self, page: String) -> Result<(), String> {
        match is_page(&page) {
            true => self.shows(page),
            false => Err("This app has no address that a browser opens".to_owned()),
        }
    }

    /// The same of a link that a program has written, wherever it leads.
    pub(crate) fn follows(&self, address: &str) -> Result<(), String> {
        match is_web(address) {
            true => self.shows(address.to_owned()),
            false => Err("A link that leads to no page of the web was not followed".to_owned()),
        }
    }

    fn shows(&self, page: String) -> Result<(), String> {
        if !self.seen {
            self.did(|did| did.page = Some(page));
            return Ok(());
        }
        let page = home::entry::for_a_browser(&self.dir, &page);
        #[cfg(windows)]
        return crate::windows::browse(&page);
        #[cfg(not(windows))]
        {
            let started = std::process::Command::new("xdg-open").arg(&page).spawn();
            let ended = started.map(|mut open| std::thread::spawn(move || open.wait()));
            ended
                .map(drop)
                .map_err(|e| format!("No browser was opened: {e}"))
        }
    }

    /// Has the icon there, or not.
    pub(crate) fn icon(&self, on: bool) {
        if self.did(|did| std::mem::replace(&mut did.icon, on)) == on || !self.seen {
            return;
        }
        #[cfg(windows)]
        {
            const SIDE: u32 = 32;
            let hands = self.clone();
            let shown = on.then(|| {
                let chosen = move |choice| hands.chosen(choice);
                crate::windows::Tray::show(screens::icon(SIDE), SIDE as i32, chosen)
            });
            // The one before goes when nobody waits for the lock any more.
            drop(self.did(|did| std::mem::replace(&mut did.tray, shown.flatten())));
        }
    }

    fn chosen(&self, choice: Choice) {
        self.did(|did| did.chosen.push(choice));
        (self.wakes)();
    }

    /// Takes what was chosen at the icon since.
    pub(crate) fn choices(&self) -> Vec<Choice> {
        self.did(|did| std::mem::take(&mut did.chosen))
    }

    /// The remote control's own steps here: `pick <file>`, `pick` for none, `page`, and `icon <choice>`, or `icon` for what
    /// there is to choose.
    pub(crate) fn step(&self, step: &str) -> Option<Result<String, String>> {
        let (step, rest) = step.split_once(' ').unwrap_or((step, ""));
        match step {
            "pick" if self.seen => Some(Err("the owner is asked for the file".to_owned())),
            "pick" => {
                let file = rest.trim().trim_matches('"');
                let file = (!file.is_empty()).then(|| PathBuf::from(file));
                Some(match self.picked(Ok(file)) {
                    true => Ok("picked".to_owned()),
                    false => Err("no file is asked for".to_owned()),
                })
            }
            "icon" => {
                let there = self.did(|did| did.icon);
                let words = || Choice::ALL.map(Choice::word).join(", ");
                let choice = Choice::ALL.into_iter().find(|c| c.word() == rest.trim());
                Some(match (there, choice) {
                    (false, _) => Err("no icon is there".to_owned()),
                    (true, None) if rest.is_empty() => Ok(words()),
                    (true, None) => Err(format!("there is {} at the icon", words())),
                    (true, Some(choice)) => {
                        self.chosen(choice);
                        Ok("chosen".to_owned())
                    }
                })
            }
            "page" => {
                let page = self.did(|did| did.page.clone());
                Some(page.ok_or("no page was shown".to_owned()))
            }
            _ => None,
        }
    }
}

/// Whether this is the address of a page of the web, and of nothing else that a system would open: a program chose it.
fn is_web(address: &str) -> bool {
    const LONG: usize = 2048;
    let begins = |with: &str| {
        let begin = address.get(..with.len());
        begin.is_some_and(|begin| begin.eq_ignore_ascii_case(with)) && address.len() > with.len()
    };
    let plain = |b: u8| b.is_ascii_graphic() && !matches!(b, b'"' | b'<' | b'>' | b'\\' | b'`');
    address.len() <= LONG && address.bytes().all(plain) && (begins("https://") || begins("http://"))
}

/// Whether this is the address of an app at the box's own port, and nothing a system may take for something else.
fn is_page(page: &str) -> bool {
    let Some((host, port)) = page
        .strip_prefix("http://")
        .and_then(|page| page.strip_suffix('/'))
        .and_then(|at| at.split_once(':'))
    else {
        return false;
    };
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.');
    host.ends_with(".localhost") && host.bytes().all(plain) && port.parse::<u16>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_apps_own_page_is_shown() {
        assert!(is_page("http://noticeboard.localhost:47090/"));
        for other in [
            "https://noticeboard.localhost:47090/",
            "http://example.com:80/",
            "http://a.localhost:80/x",
            "http://a b.localhost:80/",
            "http://a.localhost/",
            "file:///z:/a.exe",
        ] {
            assert!(!is_page(other), "{other}");
        }
    }

    #[test]
    fn a_link_leads_to_the_web_or_nowhere() {
        for web in [
            "https://example.com/a?b=c&d=%20#e",
            "HTTP://notes.localhost:47090/",
        ] {
            assert!(is_web(web), "{web}");
        }
        for other in [
            "file:///z:/a.exe",
            "javascript:alert(1)",
            "https://",
            "https://a/ -x",
            "https://a/\"b",
            "http:\\\\a",
            "z:\\a.exe",
            "",
        ] {
            assert!(!is_web(other), "{other}");
        }
        assert!(!is_web(&format!("https://{}", "a".repeat(3000))));
    }

    #[test]
    fn a_file_is_picked_once_for_what_asked_for_it() {
        let hands = Hands::new(false, Arc::new(|| {}), Path::new("none"));
        assert!(hands.step("pick a.key").unwrap().is_err());
        hands.picks(Pick::Key);
        hands.picks(Pick::App);
        assert!(hands.step("pick \"a b.key\"").unwrap().is_ok());
        assert_eq!(hands.taken(), [(Pick::Key, Ok(Some("a b.key".into())))]);
        assert!(hands.taken().is_empty());
        assert!(hands.step("tap 1 1").is_none());
    }
}
