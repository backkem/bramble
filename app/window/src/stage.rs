//! The one screen of this program and the view on it, whoever shows it and whoever touches it: a window of the system's
//! or none, a person or the remote control. A program around the view ([`Front`]) has the window, and may give the view
//! one of its own. All of it is on one thread, which waits for nothing: what others have to say
//! comes to it as [`Event`]s.

use crate::editor::{Editor, Typed};
use crate::front::{Ask, Front, Place};
use crate::keeps::Keeps;
use bramble_screen_host::terminal::{Said, Text};
use bramble_screen_host::text::Written;
use bramble_screen_host::{
    Began, Component, Deed, Drawn, Edges, Glass, Host, Input, Key, Keys, Look, Pixels, Pointer,
    Press, Scroll, Setting, Spot, Tool, Trial, Uses, View, Window, Word, about,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

/// Escape held for this long leads out, whatever the view does. The page's host has the same.
const HOLD: Duration = Duration::from_millis(800);
/// A view that drew this lately draws again soon, and what is around it is seen with its next picture.
const SOON: Duration = Duration::from_millis(100);
/// Frames of a time that is let pass come at this rate.
pub(crate) const RATE: u64 = 60;
/// So many lines are kept for who reads them.
const LINES: usize = 1000;
/// And the times of so many pictures.
const TIMES: usize = 100_000;

/// What the stage hears of.
pub(crate) enum Event {
    /// A word of the view that was opened as this one.
    Word(u64, Word),
    /// Whether that view went a step back by itself.
    Back(u64, bool),
    /// The file that was to be opened as this one is compiled.
    Made(u64, bramble_screen_host::Result<Component>),
    /// The program around the view has something to see to.
    Woken,
    /// The remote control does something.
    Do(Box<dyn FnOnce(&mut Stage) + Send>),
}

/// How anybody tells the stage of something, on any thread.
pub(crate) type Tell = Arc<dyn Fn(Event) + Send + Sync>;

/// What is around the screen.
pub(crate) trait Around {
    /// What pictures are shown on.
    fn window(&self) -> Option<Arc<dyn Window>>;
    /// Asks for this size. Where it is so at once, true; else the stage hears of it by [`Stage::sized`].
    fn resize(&self, width: u32, height: u32) -> bool;
    /// The same for the whole screen, or back from it, and for being out of sight.
    fn whole(&self, on: bool);
    fn hide(&self, on: bool) -> bool;
    /// Nobody is to see it, nor that it is there; [`Around::hide`] brings it back.
    fn away(&self, on: bool);
    /// What stands beside the picture.
    fn title(&self, title: &str);
    /// Somebody writes about here (from the left, the top, how wide and high), or nobody does.
    fn writes(&self, at: Option<[f64; 4]>);
    /// The mouse is to look so, by the name CSS has for it.
    fn cursor(&self, name: &str);
    fn copy(&self, text: String);
    fn paste(&self) -> String;
    /// The least time from one picture to the next.
    fn period(&self) -> Duration;
}

/// The keys that are held beside another.
#[derive(Clone, Copy, Debug, Default)]
pub struct Held {
    /// Shift.
    pub shift: bool,
    /// Control.
    pub control: bool,
    /// Alt.
    pub alt: bool,
    /// The Windows key.
    pub command: bool,
}

/// Which of the program's windows something happens in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Which {
    /// The first, which ends the program.
    #[default]
    Main,
    /// The view's own.
    Own,
}

/// A window, or what stands for one.
struct Screen {
    around: Box<dyn Around>,
    setting: Setting,
    /// What shows the pictures.
    glass: Glass,
    whole: bool,
}

impl Screen {
    fn new(host: &Host, around: Box<dyn Around>, setting: Setting) -> Self {
        let glass = host.glass(around.window());
        glass.sized(setting.width, setting.height);
        Self {
            around,
            setting,
            glass,
            whole: false,
        }
    }

    fn all(&self) -> Spot {
        Spot {
            width: self.setting.width,
            height: self.setting.height,
            ..Spot::default()
        }
    }

    fn see_whole(&mut self, on: bool) {
        if self.whole != on {
            self.whole = on;
            self.around.whole(on);
        }
    }
}

/// How the program was started.
#[derive(Clone, Debug)]
pub(crate) struct Terms {
    /// Time passes only when the remote control lets it, a frame at a time.
    pub(crate) stepped: bool,
    /// What every view's randomness is made of, if not of the system's.
    pub(crate) seed: Option<u64>,
}

/// A view that is on the screen, or was.
struct Open {
    number: u64,
    view: View,
    uses: Uses,
    editor: Option<Editor>,
    /// The keys that it knows to be down.
    keys: BTreeSet<String>,
    /// It asked for a frame, at this moment, and was given none.
    asked: Option<Instant>,
    /// When the last frame was given.
    drew: Option<Instant>,
}

/// How a view came to its end.
#[derive(Clone, Debug)]
pub struct Over {
    /// In one word: `closed`, `hung`, `stopped`, `unfit`.
    pub how: String,
    /// For the person; empty for one that was closed.
    pub sentence: String,
    /// For who mends it.
    pub error: String,
}

/// What there is to say of the view that was opened last.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Its name, as its file has it.
    pub name: String,
    /// It has started, and is not at its end.
    pub on: bool,
    pub(crate) compiled: Option<Duration>,
    pub(crate) started: Option<Duration>,
    /// Where the time of its start went.
    pub(crate) began: Option<Began>,
    pub(crate) first: Option<Duration>,
    /// How many pictures there were.
    pub(crate) frames: u64,
    /// The words beside the picture.
    pub says: String,
    /// It asked for a picture that is not there yet.
    pub(crate) due: bool,
    /// The microphone is open.
    pub hears: bool,
    /// The text it takes, if it takes any.
    pub(crate) writes: Option<String>,
    /// Of a terminal: why it is not joined to its program, or nothing if it is.
    pub(crate) joins: Option<String>,
    /// It is at its end.
    pub over: Option<Over>,
}

/// The screen.
pub(crate) struct Stage {
    host: Arc<Host>,
    tell: Tell,
    main: Screen,
    /// The view's own window, while it has one.
    own: Option<Screen>,
    front: Option<Box<dyn Front>>,
    /// Keys in the first window are the view's, not the program's around it.
    keys: bool,
    /// The pointers that are down there, and whether they are the view's.
    down: BTreeMap<u32, bool>,
    /// The mouse was over the view.
    over_view: bool,
    /// Where the view was when that was settled last.
    was: Option<(Which, Spot)>,
    /// The program around it had it on the whole screen.
    was_whole: bool,
    /// The program goes on without its window.
    away: bool,
    /// The program around the view wants the end.
    ended: bool,
    /// What the view was told last of its screen.
    told: Option<Setting>,
    /// When the program around it drew last.
    drew: Instant,
    /// What it drew is not seen yet: it is at this moment, or after so many pictures of the view.
    owes: Option<(Instant, u8)>,
    terms: Terms,
    keeps: Keeps,
    /// The clock of the frames.
    since: Instant,
    /// How many frames were let pass.
    passed: u64,
    count: u64,
    open: Option<Open>,
    /// Compiled, or being so, and not on the screen yet: its number, its place, and whose view it is to be.
    next: Option<(u64, String, Arc<Host>)>,
    /// Those that were closed and are not at their end.
    leaving: Vec<Open>,
    /// The places that a view still may keep something for.
    places: BTreeMap<u64, String>,
    escape: Option<Instant>,
    opened: Instant,
    report: Report,
    lines: VecDeque<String>,
    /// When each picture came that nobody asked about yet, and where its time went.
    times: VecDeque<(Instant, Drawn)>,
}

impl Stage {
    pub(crate) fn new(
        host: Arc<Host>,
        tell: Tell,
        around: Box<dyn Around>,
        terms: Terms,
        keeps: Keeps,
        setting: Setting,
        front: Option<Box<dyn Front>>,
    ) -> Self {
        let main = Screen::new(&host, around, setting);
        if front.is_some() {
            main.glass.warm();
        }
        let mut stage = Self {
            host,
            tell,
            main,
            own: None,
            front,
            keys: false,
            down: BTreeMap::new(),
            over_view: false,
            was: None,
            was_whole: false,
            away: false,
            ended: false,
            told: None,
            drew: Instant::now(),
            owes: None,
            terms,
            keeps,
            since: Instant::now(),
            passed: 0,
            count: 0,
            open: None,
            next: None,
            leaving: Vec::new(),
            places: BTreeMap::new(),
            escape: None,
            opened: Instant::now(),
            report: Report::default(),
            lines: VecDeque::new(),
            times: VecDeque::new(),
        };
        if let Some(front) = &mut stage.front {
            front.sized(setting.width, setting.height, setting.scale);
            front.dark(setting.dark);
        }
        stage.titled();
        stage.settle();
        stage
    }

    pub(crate) fn terms(&self) -> &Terms {
        &self.terms
    }

    fn screen(&self, which: Which) -> &Screen {
        match which {
            Which::Own => self.own.as_ref().unwrap_or(&self.main),
            Which::Main => &self.main,
        }
    }

    fn screen_mut(&mut self, which: Which) -> &mut Screen {
        match which {
            Which::Own => self.own.as_mut().unwrap_or(&mut self.main),
            Which::Main => &mut self.main,
        }
    }

    pub(crate) fn setting(&self, which: Which) -> Setting {
        self.screen(which).setting
    }

    pub(crate) fn report(&self) -> Report {
        let mut report = self.report.clone();
        if let Some(open) = &self.open {
            report.due = open.asked.is_some();
            let text = |editor: &Editor| match editor.field().secret {
                true => "*".repeat(editor.stood().chars().count()),
                false => editor.stood(),
            };
            report.writes = open.editor.as_ref().map(text);
        }
        report
    }

    /// The lines nobody has read yet.
    pub(crate) fn lines(&mut self) -> Vec<String> {
        self.lines.drain(..).collect()
    }

    /// The times of the pictures nobody has asked about yet.
    pub(crate) fn times(&mut self) -> Vec<(Instant, Drawn)> {
        self.times.drain(..).collect()
    }

    fn line(&mut self, line: String) {
        if self.lines.len() == LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }

    fn titled(&mut self) {
        let report = &self.report;
        let mut title = match report.name.as_str() {
            "" => "Bramble".to_owned(),
            name => name.to_owned(),
        };
        let said = match &report.over {
            Some(over) if over.sentence.is_empty() => "closed",
            Some(over) => &over.sentence,
            None if !report.name.is_empty() && !report.on => "starting",
            None => &report.says,
        };
        if !said.is_empty() {
            title = format!("{title}: {said}");
        }
        if report.hears {
            title += " (the microphone is open)";
        }
        match (&mut self.front, &self.own) {
            (None, _) => self.main.around.title(&title),
            (Some(front), own) => {
                front.view(report);
                if let Some(own) = own {
                    own.around.title(&title);
                }
            }
        }
    }

    // What is opened and closed.

    /// Opens the view in this file, in the place of the one there is.
    ///
    /// # Errors
    /// It is none; then the one there is stays.
    pub(crate) fn open(&mut self, path: &Path) -> Result<(), String> {
        let began = Instant::now();
        let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let about = about(&bytes).map_err(|error| error.to_string())?;
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let name = about.name.unwrap_or_else(|| stem.clone().into_owned());
        let host = Arc::clone(&self.host);
        self.opens(host, bytes.into(), name, stem.into_owned(), began);
        Ok(())
    }

    /// Opens this view, by its name and the place that what it keeps goes by.
    fn opens(
        &mut self,
        host: Arc<Host>,
        bytes: Arc<[u8]>,
        name: String,
        place: String,
        began: Instant,
    ) {
        self.close();
        self.count += 1;
        let number = self.count;
        self.opened = began;
        self.times.clear();
        self.report = Report {
            name,
            ..Report::default()
        };
        self.next = Some((number, place, Arc::clone(&host)));
        self.titled();
        let tell = Arc::clone(&self.tell);
        std::thread::spawn(move || {
            let made = host.compile(&bytes);
            let made = made.and_then(|made| host.fits(&made).map(|()| made));
            tell(Event::Made(number, made));
        });
    }

    /// A file was let fall on a window.
    ///
    /// # Errors
    /// As [`Stage::open`].
    pub(crate) fn dropped(&mut self, path: &Path) -> Result<(), String> {
        match &mut self.front {
            Some(front) => {
                front.dropped(path);
                Ok(())
            }
            None => self.open(path),
        }
    }

    fn made(&mut self, number: u64, made: bramble_screen_host::Result<Component>) {
        let Some((_, place, host)) = self.next.take_if(|next| next.0 == number) else {
            return;
        };
        let compiled = self.opened.elapsed();
        self.report.compiled = Some(compiled);
        self.passed = 0;
        self.settle();
        let setting = self.views();
        let view = made.and_then(|component| {
            let trial = Trial {
                seed: self.terms.seed,
                stepped: self.terms.stepped,
            };
            let kept = self.keeps.of(&place);
            let tell = Arc::clone(&self.tell);
            let hear = move |word| tell(Event::Word(number, word));
            let glass = Some(
                self.screen(self.at().map_or(Which::Main, |at| at.0))
                    .glass
                    .clone(),
            );
            host.try_out_on(&component, setting, trial, glass, Some(&kept), hear)
        });
        match view {
            Ok(view) => {
                self.places.insert(number, place.clone());
                self.told = Some(setting);
                self.keys = true;
                self.open = Some(Open {
                    number,

                    view,
                    uses: Uses {
                        keys: Keys::None,
                        scroll: false,
                    },
                    editor: None,
                    keys: BTreeSet::new(),
                    asked: None,
                    drew: None,
                });
            }
            Err(error) => self.over(Over {
                how: "unfit".to_owned(),
                sentence: "It is not made for this host.".to_owned(),
                error: format!("{error:?}"),
            }),
        }
    }

    /// Ends the view, after a moment for its things.
    /// What is on the clipboard.
    pub(crate) fn clipboard(&self) -> String {
        self.main.around.paste()
    }

    /// This is on it now.
    pub(crate) fn clip(&self, text: String) {
        self.main.around.copy(text);
    }

    /// The program around the view sees to its end; its window is out of sight.
    pub(crate) fn ends(&mut self) {
        if let Some(front) = &mut self.front {
            front.ends();
        }
    }

    pub(crate) fn close(&mut self) {
        self.next = None;
        self.escape = None;
        if let Some(open) = self.open.take() {
            open.view.close();
            self.leaving.push(open);
            self.told = None;
            self.main.around.writes(None);
        }
    }

    /// Whether every view that was closed is at its end, and all that it kept was put down.
    pub(crate) fn rests(&mut self) -> bool {
        self.leaving.retain(|open| !open.view.is_gone());
        self.leaving.is_empty()
    }

    // What the view says.

    /// Takes what happened.
    pub(crate) fn hear(&mut self, event: Event) {
        match event {
            Event::Do(does) => does(self),
            Event::Woken => {
                if let Some(front) = &mut self.front {
                    front.woken();
                }
            }
            Event::Made(number, made) => self.made(number, made),
            Event::Back(number, stays) => {
                if self.is(number) && !stays {
                    let which = self.at().map_or(Which::Main, |at| at.0);
                    self.see_whole(which, false);
                }
            }
            Event::Word(number, word) => self.word(number, word),
        }
        self.settle();
    }

    fn is(&self, number: u64) -> bool {
        self.open.as_ref().is_some_and(|open| open.number == number)
    }

    fn word(&mut self, number: u64, word: Word) {
        // One that is closed may keep something to the last.
        if let Word::Kept(bytes) = &word {
            if let Some(place) = self.places.get(&number)
                && let Err(error) = self.keeps.keep(place, bytes)
            {
                self.line(format!(
                    "error: what {place} keeps was not written: {error}"
                ));
            }
            return;
        }
        if let Word::Ended(end) = word {
            self.places.remove(&number);
            // The report is of the view that was opened last.
            if number == self.count {
                self.over(Over {
                    how: format!("{:?}", end.how).to_lowercase(),
                    sentence: end.sentence,
                    error: end.error,
                });
            }
            if self.is(number) {
                self.escape = None;
                self.told = None;
                self.main.around.writes(None);
                self.leaving.extend(self.open.take());
            }
            return;
        }
        if number == self.count {
            self.told(&word);
        }
        let Some(open) = self.open.as_mut().filter(|open| open.number == number) else {
            return;
        };
        match word {
            Word::Frame => open.asked = Some(Instant::now()),
            Word::Uses(uses) => open.uses = uses,
            Word::Write(field) => {
                match &mut open.editor {
                    Some(editor) => editor.write(field),
                    none => *none = Some(Editor::new(field)),
                }
                self.writes();
            }
            Word::Leave => {
                open.editor = None;
                self.writes();
            }
            Word::Copy(text) => self.main.around.copy(text),
            Word::Paste => self.paste(),
            Word::Program(said) => {
                if let Some(front) = &mut self.front {
                    front.said(&said);
                }
            }
            _ => {}
        }
    }

    fn over(&mut self, over: Over) {
        self.line(format!("{}: {} ({})", over.how, over.sentence, over.error));
        self.report.on = false;
        self.report.hears = false;
        self.report.over = Some(over);
        self.titled();
    }

    /// What of it is for the report.
    fn told(&mut self, word: &Word) {
        let report = &mut self.report;
        match word {
            Word::On(began) => {
                report.began = Some(*began);
                report.on = true;
                report.started = Some(self.opened.elapsed());
                self.titled();
            }
            Word::Drawn(drawn) => {
                self.owes = match self.owes.take() {
                    Some((_, 0)) => None,
                    owes => owes.map(|(due, more)| (due, more - 1)),
                };
                if self.times.len() == TIMES {
                    self.times.pop_front();
                }
                self.times.push_back((Instant::now(), *drawn));
                report.frames += 1;
                report.first.get_or_insert_with(|| self.opened.elapsed());
            }
            Word::Say(line) => {
                report.says.clone_from(line);
                let line = format!("says: {line}");
                self.line(line);
                self.titled();
            }
            Word::Hears(on) => {
                report.hears = *on;
                self.titled();
            }
            Word::Program(said) => {
                let line = match said {
                    Said::Joins(why) => {
                        report.joins = Some(why.clone());
                        format!("joins: {why}")
                    }
                    Said::Joined => {
                        report.joins = None;
                        "joined".to_owned()
                    }
                    Said::Told((number, text)) => format!("told: {number} {text}"),
                    Said::Follow(address) => format!("follow: {address}"),
                    Said::Hears(words) => format!("can hear: {words}"),
                };
                self.line(line);
            }
            _ => {}
        }
    }

    // Time.

    /// When there is something to do by itself.
    pub(crate) fn due(&self) -> Option<Instant> {
        let period = |which| self.screen(which).around.period();
        let frame = self.open.as_ref().and_then(|open| {
            let which = self.at().map_or(Which::Main, |at| at.0);
            let soonest = open.drew.map(|drew| drew + period(which));
            open.asked.map(|asked| soonest.unwrap_or(asked).max(asked))
        });
        let out = self.escape.map(|since| since + HOLD);
        let owes = self.owes.map(|(due, _)| due);
        (frame.into_iter().chain(out))
            .chain(owes)
            .chain(self.front_due())
            .min()
    }

    /// When the program around the view draws next.
    fn front_due(&self) -> Option<Instant> {
        // What nobody sees is drawn when somebody does.
        let front = self.front.as_ref().filter(|_| self.main.setting.shown)?;
        let due = front.due()?;
        Some(due.max(self.drew + self.main.around.period()))
    }

    /// Does what is due.
    pub(crate) fn turn(&mut self) {
        let now = Instant::now();
        if self.escape.is_some_and(|since| since + HOLD <= now) {
            self.line("left: Escape was held".to_owned());
            let which = self.at().map_or(Which::Main, |at| at.0);
            self.see_whole(which, false);
            self.close();
        }
        if self.front_due().is_some_and(|due| due <= now) {
            self.draw(now);
        }
        if self.owes.is_some_and(|(due, _)| due <= now) {
            self.owes = None;
            self.show();
        }
        let soonest = |open: &Open| {
            let which = self.at().map_or(Which::Main, |at| at.0);
            open.drew
                .is_none_or(|drew| drew + self.screen(which).around.period() <= now)
        };
        if self.open.as_ref().is_some_and(soonest)
            && let Some(open) = &mut self.open
            && open.asked.take().is_some()
        {
            open.drew = Some(now);
            open.view.frame((now - self.since).as_nanos() as u64);
        }
        self.settle();
    }

    /// Lets the time of one frame pass, where it does not by itself.
    pub(crate) fn step(&mut self) {
        if let Some(open) = &self.open {
            let now = (self.passed as f64 * 1e9 / RATE as f64).round();
            open.view.frame(now as u64);
            self.passed += 1;
        }
    }

    // The program around the view.

    pub(crate) fn front(&mut self) -> Option<&mut Box<dyn Front>> {
        self.front.as_mut()
    }

    /// Where the view is, or would be, in which window; nowhere until its own window is there.
    fn at(&self) -> Option<(Which, Spot)> {
        let Some(front) = &self.front else {
            return Some((Which::Main, self.main.all()));
        };
        match front.place()? {
            Place::In(spot) => Some((Which::Main, spot)),
            Place::Whole => Some((Which::Main, self.main.all())),
            Place::Apart => self.own.as_ref().map(|own| (Which::Own, own.all())),
        }
    }

    /// What the view's screen is like.
    fn views(&self) -> Setting {
        let at = self.at();
        let (which, spot) = at.unwrap_or((Which::Main, self.main.all()));
        let is = self.setting(which);
        let keys = which == Which::Own || self.front.is_none() || self.keys;
        Setting {
            width: spot.width.max(1),
            height: spot.height.max(1),
            shown: is.shown && at.is_some(),
            focused: is.focused && keys,
            ..is
        }
    }

    /// Does what the program around the view wants, and has the view where that says.
    fn settle(&mut self) {
        while let Some(front) = &mut self.front {
            let asks = front.asks();
            if asks.is_empty() {
                break;
            }
            asks.into_iter().for_each(|ask| self.ask(ask));
        }
        let at = self.at();
        if let Some(front) = &self.front {
            let (whole, apart) = match front.place() {
                Some(Place::Whole) => (true, false),
                place => (false, place == Some(Place::Apart)),
            };
            if whole != self.was_whole {
                self.was_whole = whole;
                self.main.see_whole(whole);
                // Whoever wanted that goes on in the view.
                self.keys = at.is_some_and(|at| at.0 == Which::Main);
                self.focuses();
            }
            if !apart {
                // Its glass goes before the view is told of another, which then lets go of it too.
                self.own = None;
            }
        }
        self.places();
        let went = |was: Option<(Which, Spot)>| was.map(|was| was.0) != at.map(|at| at.0);
        if went(self.was) {
            self.keys = at.is_some_and(|at| at.0 == Which::Main);
            self.focuses();
            if let Some((which, _)) = at {
                if let Some(open) = &self.open {
                    open.view.show_at(self.screen(which).glass.clone());
                }
                self.titled();
            }
            self.show();
        }
        self.was = at;
        let setting = self.views();
        if let Some(open) = &mut self.open
            && !self.told.is_some_and(|told| same(told, setting))
        {
            let was = self.told.replace(setting);
            if was.is_some_and(|was| was.focused) && !setting.focused {
                // Said by the setting alone: every key is let go.
                open.keys.clear();
            }
            open.view.change(setting);
            if was.is_some_and(|was| was.shown) && !setting.shown {
                open.view.left();
            }
        }
    }

    /// Has the pictures where they belong.
    fn places(&self) {
        let spot = self.at();
        let spot = spot.and_then(|(which, spot)| (which == Which::Main).then_some(spot));
        let over = self.front.as_ref().map(|front| front.over());
        self.main.glass.place(spot, &over.unwrap_or_default());
        if let Some(own) = &self.own {
            own.glass.place(Some(own.all()), &[]);
        }
    }

    fn ask(&mut self, ask: Ask) {
        match ask {
            Ask::Open { file, name, place } => match std::fs::read(&file) {
                Ok(bytes) => {
                    let host = Arc::clone(&self.host);
                    self.opens(host, bytes.into(), name, place, Instant::now());
                }
                Err(error) => {
                    self.report = Report {
                        name,
                        ..Report::default()
                    };
                    self.over(Over {
                        how: "unfit".to_owned(),
                        sentence: "Its file is not here.".to_owned(),
                        error: format!("{}: {error}", file.display()),
                    });
                }
            },
            Ask::Terminal {
                view,
                name,
                place,
                program,
            } => match self.host.reaching(move || program()) {
                Ok(host) => self.opens(Arc::new(host), view, name, place, Instant::now()),
                Err(error) => self.line(format!("error: no terminal: {error:?}")),
            },
            Ask::Deaf => {
                if let Some(open) = &self.open {
                    open.view.deaf();
                }
            }
            Ask::Close => self.close(),
            Ask::Forget(place) => {
                // One that is leaving may say something yet.
                self.places.retain(|_, of| *of != place);
                self.keeps.forget(&place);
            }
            Ask::ForgetAll(begins) => {
                self.places.retain(|_, of| !of.starts_with(&begins));
                self.keeps.forget_all(&begins);
            }
            Ask::Show => self.hide(Which::Main, false),
            Ask::End => self.ended = true,
            Ask::Copy(text) => self.main.around.copy(text),
            Ask::Paste => {
                let text = self.main.around.paste();
                if let Some(front) = &mut self.front {
                    front.pasted(text);
                }
            }
            Ask::Cursor(name) => self.main.around.cursor(name),
            Ask::Writes(at) => self.main.around.writes(at),
        }
    }

    /// The program around the view draws.
    fn draw(&mut self, now: Instant) {
        self.drew = now;
        let Some(front) = &mut self.front else { return };
        if !front.draw(&self.main.glass) {
            return;
        }
        self.places();
        let here = self.at().is_some_and(|at| at.0 == Which::Main);
        let lately = |open: &Open| open.drew.is_some_and(|drew| drew + SOON > now);
        if here && self.open.as_ref().is_some_and(lately) {
            // The next but one of the view's pictures has it for certain.
            self.owes = Some((now + SOON, 1));
        } else {
            self.show();
        }
    }

    fn show(&mut self) {
        if let Err(end) = self.main.glass.show() {
            self.line(format!("error: the window took no picture: {end:?}"));
        }
    }

    /// Whether the view is to have a window of its own.
    pub(crate) fn wants_own(&self) -> bool {
        let front = self.front.as_ref();
        front.is_some_and(|front| front.place() == Some(Place::Apart))
    }

    pub(crate) fn has_own(&self) -> bool {
        self.own.is_some()
    }

    /// The view's own window is there, or was taken away.
    pub(crate) fn owns(&mut self, own: Option<(Box<dyn Around>, Setting)>) {
        self.own = own.map(|(around, setting)| Screen::new(&self.host, around, setting));
        self.settle();
    }

    // What happens on the screen.

    /// A window is of this size now, and this is how large things are in it.
    pub(crate) fn sized(&mut self, which: Which, width: u32, height: u32, scale: f64) {
        let screen = self.screen_mut(which);
        let is = &mut screen.setting;
        if (is.width, is.height, is.scale) == (width, height, scale) {
            return;
        }
        (is.width, is.height, is.scale) = (width, height, scale);
        screen.glass.sized(width, height);
        if which == Which::Main
            && let Some(front) = &mut self.front
        {
            front.sized(width, height, scale);
            self.draw(Instant::now());
        }
        self.settle();
    }

    pub(crate) fn dark(&mut self, dark: bool) {
        self.main.setting.dark = dark;
        if let Some(own) = &mut self.own {
            own.setting.dark = dark;
        }
        if let Some(front) = &mut self.front {
            front.dark(dark);
        }
        self.settle();
    }

    /// Whether anybody can see it.
    pub(crate) fn shown(&mut self, which: Which, shown: bool) {
        self.screen_mut(which).setting.shown = shown;
        self.settle();
    }

    /// Whether keys come here.
    pub(crate) fn focused(&mut self, which: Which, focused: bool) {
        self.escape = None;
        self.screen_mut(which).setting.focused = focused;
        self.focuses();
        self.settle();
    }

    /// Tells the program around the view whether keys are its.
    fn focuses(&mut self) {
        let on = self.main.setting.focused && !self.keys;
        if let Some(front) = &mut self.front {
            front.focused(on);
        }
    }

    pub(crate) fn resize(&mut self, which: Which, width: u32, height: u32, scale: Option<f64>) {
        let screen = self.screen(which);
        if screen.around.resize(width, height) {
            let scale = scale.unwrap_or(screen.setting.scale);
            self.sized(which, width, height, scale);
        }
    }

    /// The first window's cross was pressed. Whether the program ends; else it goes on without it.
    pub(crate) fn crossed(&mut self) -> bool {
        let ends = self.front.as_mut().is_none_or(|front| front.closes());
        if !ends {
            self.goes_away();
        }
        ends
    }

    /// It goes on, and nobody sees it.
    pub(crate) fn goes_away(&mut self) {
        self.settle();
        self.away = true;
        self.main.around.away(true);
        self.shown(Which::Main, false);
        if let Some(front) = &mut self.front {
            front.away(true);
        }
    }

    /// The program around the view wants the end.
    pub(crate) fn is_ended(&self) -> bool {
        self.ended
    }

    pub(crate) fn hide(&mut self, which: Which, on: bool) {
        if which == Which::Main && !on && std::mem::take(&mut self.away) {
            self.main.around.away(false);
            self.shown(which, true);
            if let Some(front) = &mut self.front {
                front.away(false);
            }
        }
        if self.screen(which).around.hide(on) {
            self.shown(which, !on);
        }
    }

    pub(crate) fn is_whole(&self, which: Which) -> bool {
        self.screen(which).whole
    }

    pub(crate) fn see_whole(&mut self, which: Which, on: bool) {
        match (&mut self.front, which) {
            // It is the program's to say what is on the screen then.
            (Some(front), Which::Main)
                if matches!(front.place(), Some(Place::In(_) | Place::Whole)) =>
            {
                front.whole(on);
            }
            _ => self.screen_mut(which).see_whole(on),
        }
        self.settle();
    }

    pub(crate) fn point(
        &mut self,
        which: Which,
        id: u32,
        tool: Tool,
        deed: Deed,
        (x, y): (f64, f64),
    ) {
        let at = self.at().filter(|at| at.0 == which).map(|at| at.1);
        let views = |x: f64, y: f64| {
            let (left, top) = at.map_or((0.0, 0.0), |at| (at.x.into(), at.y.into()));
            Input::Pointer(Pointer {
                id,
                tool,
                deed,
                x: x - left,
                y: y - top,
            })
        };
        let Some(front) = &mut self.front.as_mut().filter(|_| which == Which::Main) else {
            return self.take(views(x, y));
        };
        let over = at.is_some_and(|at| within(at, (x, y)));
        // It is whose it was when it went down.
        let is_views = match deed {
            Deed::Down(_) => *self.down.entry(id).or_insert(over),
            Deed::Move => self.down.get(&id).copied().unwrap_or(over),
            _ => self.down.remove(&id).unwrap_or(over),
        };
        let left = tool == Tool::Mouse && std::mem::replace(&mut self.over_view, is_views);
        let gone = |x, y| match views(x, y) {
            Input::Pointer(pointer) => Input::Pointer(Pointer {
                deed: Deed::Gone,
                ..pointer
            }),
            other => other,
        };
        match is_views {
            true => {
                if tool == Tool::Mouse && !left {
                    front.point(id, tool, Deed::Gone, (x, y));
                }
                self.take(views(x, y));
            }
            false => {
                front.point(id, tool, deed, (x, y));
                if left {
                    self.take(gone(x, y));
                }
            }
        }
        if matches!(deed, Deed::Down(_)) && self.keys != is_views {
            self.keys = is_views;
            self.focuses();
        }
        self.settle();
    }

    pub(crate) fn scroll(&mut self, which: Which, scroll: Scroll) {
        let at = self.at().filter(|at| at.0 == which).map(|at| at.1);
        let over = at.filter(|at| within(*at, (scroll.x, scroll.y)));
        match (&mut self.front, over) {
            (Some(front), None) if which == Which::Main => front.scroll(scroll),
            (_, spot) => {
                let spot = spot.unwrap_or_default();
                if self.open.as_ref().is_some_and(|open| open.uses.scroll) {
                    self.take(Input::Scroll(Scroll {
                        x: scroll.x - f64::from(spot.x),
                        y: scroll.y - f64::from(spot.y),
                        ..scroll
                    }));
                }
            }
        }
    }

    fn take(&mut self, input: Input) {
        if let Some(open) = &self.open {
            open.view.take(input);
        }
    }

    /// A key, by its place on the keyboard, and what it types.
    pub(crate) fn key(
        &mut self,
        which: Which,
        press: Press,
        place: &str,
        text: Option<&str>,
        held: Held,
    ) {
        if (place, press) == ("F11", Press::Down) {
            return self.see_whole(which, !self.screen(which).whole);
        }
        if let Some(front) = &mut self.front
            && which == Which::Main
            && !(self.keys && self.open.is_some())
        {
            front.key(press, place, text, held);
            return self.settle();
        }
        if place == "Escape" {
            return self.escapes(which, press);
        }
        let Some(open) = &mut self.open else { return };
        if press == Press::Up {
            if open.keys.remove(place) {
                self.tap(press, place, None);
            }
            return;
        }
        if let Some(editor) = &mut open.editor {
            match editor.key(place, text, held) {
                Typed::NotMine => {}
                typed => return self.typed(typed),
            }
        }
        let commands = held.control || held.alt || held.command;
        let mine = match &open.uses.keys {
            Keys::None => false,
            Keys::These(these) => !commands && these.iter().any(|one| one == place),
            Keys::All => true,
        };
        if mine {
            open.keys.insert(place.to_owned());
            let text = text.filter(|text| !text.chars().any(char::is_control));
            self.tap(press, place, text);
        }
    }

    fn tap(&mut self, press: Press, place: &str, text: Option<&str>) {
        self.take(Input::Key(Key {
            press,
            place: place.to_owned(),
            text: text.map(str::to_owned),
        }));
    }

    fn escapes(&mut self, which: Which, press: Press) {
        match (press, &mut self.open) {
            (Press::Down, Some(open)) => {
                self.escape = Some(Instant::now());
                // The way back out of a text is out of the text.
                if let Some(editor) = open.editor.take() {
                    open.view.hear(editor.id(), Written::Left);
                    self.writes();
                    return;
                }
                let (tell, number) = (Arc::clone(&self.tell), open.number);
                open.view
                    .back(move |stays| tell(Event::Back(number, stays)));
            }
            // No view to ask: it leaves the whole screen at once.
            (Press::Down, None) => self.see_whole(which, false),
            (Press::Up, _) => self.escape = None,
            _ => {}
        }
    }

    // What is written.

    fn typed(&mut self, typed: Typed) {
        let word = match typed {
            Typed::Edit(edit) => Written::Edit(edit),
            Typed::Entered => Written::Entered,
            Typed::Paste => return self.paste(),
            Typed::Copy(text, cut) => {
                self.main.around.copy(text);
                match cut {
                    Some(edit) => Written::Edit(edit),
                    None => return,
                }
            }
            Typed::Nothing | Typed::NotMine => return,
        };
        if let Some(open) = &self.open
            && let Some(editor) = &open.editor
        {
            open.view.hear(editor.id(), word);
        }
    }

    fn edits(
        &mut self,
        edit: impl FnOnce(&mut Editor) -> Option<bramble_screen_host::text::Edit>,
    ) -> bool {
        let open = self.open.as_mut();
        let Some(editor) = open.and_then(|open| open.editor.as_mut()) else {
            return false;
        };
        if let Some(edit) = edit(editor) {
            self.typed(Typed::Edit(edit));
        }
        true
    }

    /// Writes this where the view takes text. Whether it takes any.
    pub(crate) fn write(&mut self, which: Which, text: &str) -> bool {
        match &mut self.front {
            Some(front) if which == Which::Main && !self.keys => front.write(text),
            _ => self.edits(|editor| editor.insert(text)),
        }
    }

    /// As [`Stage::write`], of what a keyboard may still change.
    pub(crate) fn compose(&mut self, which: Which, text: &str) {
        match &mut self.front {
            Some(front) if which == Which::Main && !self.keys => front.compose(text),
            _ => {
                self.edits(|editor| editor.compose(text));
            }
        }
    }

    /// Where the view's text is written, for what a keyboard shows beside it.
    fn writes(&self) {
        let Some((which, spot)) = self.at() else {
            return;
        };
        let editor = self.open.as_ref().and_then(|open| open.editor.as_ref());
        let at = editor.map(|editor| {
            let caret = editor.field().caret;
            let (x, y) = (f64::from(spot.x), f64::from(spot.y));
            [x + caret.x, y + caret.y, caret.width, caret.height]
        });
        self.screen(which).around.writes(at);
    }

    fn paste(&mut self) {
        let text = self.main.around.paste();
        self.edits(|editor| (!text.is_empty()).then(|| editor.insert(&text)).flatten());
    }

    // What the remote control waits for.

    /// Comes when the view has seen to all it was told till now; never, if there is none.
    pub(crate) fn seen_to(&self) -> Option<Receiver<Look>> {
        self.open.as_ref().map(|open| open.view.looked())
    }

    /// What stands on the screen of a terminal; never comes from another view, or from none.
    pub(crate) fn text(&self) -> Option<Receiver<Text>> {
        self.open.as_ref().map(|open| open.view.text())
    }

    /// The view's last picture, when it has seen to all it was told till now.
    pub(crate) fn picture(&self) -> Option<Receiver<Option<Pixels>>> {
        self.open.as_ref().map(|open| open.view.pick())
    }

    /// All of a window as it is now, with the program around the view and the view's last picture.
    pub(crate) fn read(&mut self, which: Which) -> Option<Pixels> {
        if self
            .front
            .as_ref()
            .is_some_and(|front| front.due().is_some())
        {
            self.draw(Instant::now());
        }
        self.screen(which).glass.read()
    }
}

/// The directory of the program of this name. Under `keeps` there is what views keep that are opened by their files: by the
/// file's name, which the next version has too.
pub fn directory(program: &str) -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/state")))
    };
    base.map(|base| base.join(program))
}

/// A screen of this size in the light, that somebody sees.
pub(crate) fn setting(width: u32, height: u32, scale: f64, dark: bool) -> Setting {
    let none = Edges {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    Setting {
        width,
        height,
        scale,
        covered: none,
        shown: true,
        focused: true,
        dark,
        calm: false,
    }
}

fn same(one: Setting, other: Setting) -> bool {
    let is = |of: Setting| {
        let size = (of.width, of.height, of.scale);
        let covered = [
            of.covered.left,
            of.covered.top,
            of.covered.right,
            of.covered.bottom,
        ];
        (size, covered, [of.shown, of.focused, of.dark, of.calm])
    };
    is(one) == is(other)
}

/// Whether a place in a window is in this part of it.
fn within(spot: Spot, (x, y): (f64, f64)) -> bool {
    let (x, y) = (x - f64::from(spot.x), y - f64::from(spot.y));
    x >= 0.0 && y >= 0.0 && x < spot.width.into() && y < spot.height.into()
}
