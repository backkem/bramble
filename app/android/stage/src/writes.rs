//! A view's text: what it says of its field goes to a field of Android's, and what a keyboard does there to the view.

use std::mem;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::Instant;

use bramble_screen_host::text::{Enter as Enters, Field, Mode, Range, Writing, Written};
use bramble_screen_host::{View, Word};
use framework::android::app::Activity;
use jrt::{Env, Error};
use oxidroid_activity::{Priority, log};
use oxidroid_typing::{self as typing, Enter, Heard, Kind, Stands, Typing};
use oxidroid_xilem::{Phone, changed};

use crate::press::Press;

/// What the clipboard calls what was copied.
const LABEL: &str = "Bramble";

/// Where one view writes. All that touches Android's field is done on the main thread, in the order it was asked for.
pub(crate) struct Writes {
    phone: Phone,
    view: OnceLock<Weak<View>>,
    /// The view's picture begins here in the window.
    corner: Mutex<(u32, u32)>,
    is: Mutex<Is>,
    typing: Mutex<Option<Typing>>,
    /// How much of the window the keyboard covers, from below.
    covers: AtomicU32,
    /// It is opened, and is left.
    on: AtomicBool,
    over: AtomicBool,
}

#[derive(Default)]
struct Is {
    writing: Option<Writing>,
    /// The person left the field of this number. The view may not have heard of it yet, so what it says of it brings no
    /// keyboard until they do something again.
    left: Option<u32>,
    /// Where a view writes that nobody has opened yet.
    early: Option<Field>,
    /// The last finger that came down in the view: where it writes, a long press has Android's bubble come.
    press: Press,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Writes {
    pub(crate) fn new(phone: &Phone) -> Arc<Self> {
        Arc::new(Self {
            phone: *phone,
            view: OnceLock::new(),
            corner: Mutex::default(),
            is: Mutex::default(),
            typing: Mutex::new(None),
            covers: AtomicU32::new(0),
            on: AtomicBool::new(false),
            over: AtomicBool::new(false),
        })
    }

    /// Whose text it is.
    pub(crate) fn of(&self, view: &Arc<View>) {
        let _ = self.view.set(Arc::downgrade(view));
    }

    /// It is opened: where it writes already the keyboard comes.
    pub(crate) fn opened(self: &Arc<Self>) {
        self.on.store(true, Ordering::Release);
        let early = lock(&self.is).early.take();
        if let Some(field) = early {
            self.hears(Word::Write(field));
        }
    }

    /// Its picture lies here now. Android's field goes there with it, for what it shows beside the text.
    pub(crate) fn lies(self: &Arc<Self>, left: u32, top: u32) {
        let was = mem::replace(&mut *lock(&self.corner), (left, top));
        let writing = lock(&self.is)
            .writing
            .as_ref()
            .map(|its| its.field().clone());
        if let Some(field) = writing.filter(|_| was != (left, top)) {
            self.hears(Word::Write(field));
        }
    }

    pub(crate) fn covers(&self) -> u32 {
        self.covers.load(Ordering::Acquire)
    }

    /// A finger came down in the view, at `at` in its picture. Android's bubble goes, and may come again under this one.
    pub(crate) fn touched(self: &Arc<Self>, alone: bool, at: (f64, f64)) {
        let mut is = lock(&self.is);
        is.left = None;
        is.press.down(alone, at, Instant::now());
        if is.writing.is_none() {
            return;
        }
        drop(is);
        let its = self.clone();
        self.phone
            .on_main("a finger where a view writes", move |env, _| {
                let typing = lock(&its.typing);
                let Some(typing) = &*typing else {
                    return Ok(());
                };
                typing.withdraw(env)?;
                its.pressed(env, typing)
            });
    }

    /// That finger is there now, and may be `far` from where it came down.
    pub(crate) fn moved(&self, to: (f64, f64), far: f64) {
        lock(&self.is).press.moves(to, far);
    }

    /// It is gone.
    pub(crate) fn lifted(&self) {
        lock(&self.is).press.ends();
    }

    /// Has the bubble come if the finger that is there stays, and came down on the text: where the view says that its field
    /// is drawn. One beside it, as on a game that has a field open, is the view's alone.
    fn pressed<'l>(self: &Arc<Self>, env: &mut Env<'l>, typing: &Typing) -> Result<(), Error<'l>> {
        let mut its = lock(&self.is);
        let is = &mut *its;
        let Some(place) = is.writing.as_ref().map(|writing| writing.field().place) else {
            return Ok(());
        };
        let on = |(x, y): (f64, f64)| {
            (place.x..place.x + place.width).contains(&x)
                && (place.y..place.y + place.height).contains(&y)
        };
        let Some((number, since)) = is.press.told(on) else {
            return Ok(());
        };
        drop(its);
        let its = Arc::downgrade(self);
        let still = move || {
            its.upgrade()
                .is_some_and(|its| lock(&its.is).press.is(number))
        };
        typing.pressed(env, since, still)
    }

    /// What the view says of its text, on any thread.
    pub(crate) fn hears(self: &Arc<Self>, word: Word) {
        if !self.on.load(Ordering::Acquire) {
            lock(&self.is).early = match word {
                Word::Write(field) => Some(field),
                _ => None,
            };
            return;
        }
        let its = self.clone();
        match word {
            Word::Write(field) => {
                let what = "the field a view writes in";
                self.phone
                    .on_main(what, move |env, activity| its.writes(env, activity, &field));
            }
            Word::Leave => self.leaves(),
            Word::Copy(text) => self.phone.on_main("a view copies", move |env, activity| {
                typing::copy(env, activity, LABEL, &text)
            }),
            Word::Paste => self.phone.on_main("a view pastes", move |env, activity| {
                let typing = lock(&its.typing);
                typing
                    .as_ref()
                    .map_or(Ok(()), |typing| typing.paste(env, activity))
            }),
            _ => {}
        }
    }

    /// The view is left.
    pub(crate) fn close(self: &Arc<Self>) {
        self.over.store(true, Ordering::Release);
        self.leaves();
    }

    fn leaves(self: &Arc<Self>) {
        let its = self.clone();
        self.phone
            .on_main("the field a view leaves", move |env, activity| {
                lock(&its.is).writing = None;
                let typing = lock(&its.typing).take();
                typing.map_or(Ok(()), |typing| typing.close(env, activity))
            });
    }

    fn writes<'l>(
        self: &Arc<Self>,
        env: &mut Env<'l>,
        activity: &Activity,
        field: &Field,
    ) -> Result<(), Error<'l>> {
        if self.over.load(Ordering::Acquire) || lock(&self.is).left == Some(field.id) {
            return Ok(());
        }
        let mut typing = lock(&self.typing);
        let typing = match &mut *typing {
            Some(typing) => {
                // What was done and not told yet comes before what the view says now.
                let stands = typing.stands(env)?;
                self.stands(&stands);
                typing
            }
            none => {
                let its = Arc::downgrade(self);
                let hears = move |heard| {
                    if let Some(its) = its.upgrade() {
                        its.heard(heard);
                    }
                };
                none.insert(Typing::new(env, activity, hears)?)
            }
        };
        let (text, selected, other) = {
            let mut is = lock(&self.is);
            let (writing, other) = match is.writing.take() {
                Some(mut writing) if writing.field().id == field.id => {
                    writing.write(field.clone());
                    (writing, false)
                }
                _ => (Writing::new(field.clone()), true),
            };
            let (text, selected) = is.writing.insert(writing).stands();
            (text, selected, other)
        };
        if other {
            typing.withdraw(env)?;
        }
        let its = said(field, *lock(&self.corner));
        typing.write(env, activity, &its, &text, selected.start..selected.end)?;
        // The view may write here only since the finger that is there came down.
        self.pressed(env, typing)
    }

    /// What Android says of the field, on the main thread.
    fn heard(&self, heard: Heard) {
        match heard {
            Heard::Stands(stands) => self.stands(&stands),
            Heard::Entered => self.tells(Written::Entered),
            Heard::Left => {
                self.tells(Written::Left);
                let mut is = lock(&self.is);
                is.left = is.writing.take().map(|writing| writing.field().id);
            }
            Heard::Covers(covers) => {
                log(
                    Priority::Info,
                    &format!("the keyboard covers {covers} pixels"),
                );
                self.covers.store(covers, Ordering::Release);
                changed();
            }
        }
    }

    fn stands(&self, stands: &Stands) {
        let range = |of: &std::ops::Range<u32>| Range {
            start: of.start,
            end: of.end,
        };
        let composing = stands.composing.as_ref().map(range);
        let mut is = lock(&self.is);
        let Some(writing) = &mut is.writing else {
            return;
        };
        let edit = writing.holds(&stands.text, range(&stands.selected), composing);
        drop(is);
        if let Some(edit) = edit {
            self.tells(Written::Edit(edit));
        }
    }

    fn tells(&self, word: Written) {
        let id = lock(&self.is)
            .writing
            .as_ref()
            .map(|writing| writing.field().id);
        if let (Some(id), Some(view)) = (id, self.view.get().and_then(Weak::upgrade)) {
            view.hear(id, word);
        }
    }
}

/// The view's field in Android's words.
fn said(field: &Field, corner: (u32, u32)) -> typing::Field {
    let caret = &field.caret;
    let across = |x: f64| corner.0 as i32 + x as i32;
    let down = |y: f64| corner.1 as i32 + y as i32;
    typing::Field {
        label: field.label.clone(),
        caret: [
            across(caret.x),
            down(caret.y),
            across(caret.x + caret.width),
            down(caret.y + caret.height),
        ],
        kind: match field.mode {
            Mode::Text | Mode::Search => Kind::Text,
            Mode::Decimal => Kind::Decimal,
            Mode::Numeric => Kind::Digits,
            Mode::Tel => Kind::Phone,
            Mode::Email => Kind::Email,
            Mode::Url => Kind::Url,
        },
        enter: match field.enter {
            Enters::Enter => Enter::Plain,
            Enters::Done => Enter::Done,
            Enters::Go => Enter::Go,
            Enters::Next => Enter::Next,
            Enters::Previous => Enter::Previous,
            Enters::Search => Enter::Search,
            Enters::Send => Enter::Send,
        },
        lines: field.lines,
        secret: field.secret,
        corrected: field.corrected,
    }
}
