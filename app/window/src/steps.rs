//! The remote control: one step is one line of words, and its answer one line of JSON. A step is done on a thread of its
//! caller's, which waits as a person does and tells the [`Stage`] the same things as a window does.

use crate::front::Part;
use crate::pace::pace;
use crate::quiet::Room;
use crate::stage::{Event, Held, RATE, Stage, Tell, Which};
use bramble_screen_host::terminal::Text;
use bramble_screen_host::{Button, Deed, Pixels, Press, Scroll, Tool};
use serde_json::{Map, Value, json};
use std::path::Path;
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// The steps there are, for who asks.
pub(crate) const HELP: &str = "\
open <file.wasm>            open a view in the place of the one there is; answers after its first picture
tap <x> <y>                 a finger, down and up; all places are in pixels of the picture
hold <x> <y> [<time>]       a finger that stays, a second if not said
drag <x> <y> <x> <y>... [<time>]   a finger along these places, 300ms if not said
click <x> <y> [second|middle]      a mouse's button; `hover <x> <y>` its pointer alone
finger <id> down|move|up <x> <y>   one part of a touch, for several fingers at once
scroll <x> <y> <down> [<right>]    a wheel, in pixels
key [Shift|Control|Alt]... <name> [<time>]   a key by its place: `KeyW`, `ArrowUp`, `Escape`
key down|up <name>          one half of that
type <text>                 write it
size <width> <height> [<scale>]    whole on|off    dark on|off    hide    show
press <name>                what is called so in the program around the view, by a mouse
tree                        all that has a name there, and where it is
window main|own             the steps after this are about the first window, or about the one the view has of its own
wait <time>                 `wait 1.5s`, `wait 200ms`
wait <n> frames             until so many more pictures are drawn
wait open                   until the view that was opened has its first picture
wait still [<time>]         until the picture has not changed for half a second, for 10s at most
wait says <text>            until the words beside the picture have this in them, for 10s at most
wait for <name>             until something in the program around the view has this in its name, for two minutes at most
text                        what stands on the screen of a terminal, and the addresses linked to there
wait text <text>            until that has this in it, for 10s at most
picture <file.png>          the picture as it is now
clipboard to|from <file>    what is on the clipboard into a file, or a file's text onto it; its answer does not say it
lines                       what the view said and what went wrong since this was asked last
sound [<file.wav>]          how long and how loud it sounded since this was asked last, and all of it as a file, ten
                            minutes at most; not of a real speaker
pace [<file.csv>]           how fast the pictures came since this was asked last, and what each took; each in the file
drop <file.wasm>            a file is let fall on the window
close [window]              end the view; or do what the window's cross does, after which the program may go on without one
quit                        end the program
";

/// How long the steps wait for a view that should do something.
const PATIENCE: Duration = Duration::from_secs(10);
/// A view that is slower than this to hear of something is busy.
const BUSY: Duration = Duration::from_secs(1);
/// What a finger or a key is down for.
const TAP: Duration = Duration::from_millis(60);
const FRAME: Duration = Duration::from_nanos(1_000_000_000 / RATE);

type Said = Result<Map<String, Value>, String>;

/// Who does steps, one at a time whoever asks.
#[derive(Clone)]
pub(crate) struct Hand {
    tell: Tell,
    /// What the made-up speaker was given, where there is no real one.
    room: Option<Arc<Room>>,
    /// The window its steps are about.
    which: Arc<Mutex<Which>>,
    one: Arc<Mutex<()>>,
}

fn said(value: Value) -> Said {
    match value {
        Value::Object(map) => Ok(map),
        _ => Ok(Map::new()),
    }
}

impl Hand {
    pub(crate) fn new(tell: Tell, room: Option<Arc<Room>>) -> Self {
        Self {
            tell,
            room,
            which: Arc::default(),
            one: Arc::default(),
        }
    }

    /// Does a step. Its answer, and whether it went well. Nothing for a line that is no step.
    pub(crate) fn step(&self, line: &str) -> Option<(Value, bool)> {
        let line = line.trim_start().trim_end_matches(['\r', '\n']);
        if line.is_empty() || line.starts_with('#') {
            return None;
        }
        let _one = self.one.lock().unwrap_or_else(PoisonError::into_inner);
        let began = Instant::now();
        let does = self.does(line);
        let ok = does.is_ok();
        let mut answer = does.unwrap_or_else(|error| {
            let mut map = Map::new();
            map.insert("error".into(), error.into());
            map
        });
        answer.insert("ok".into(), ok.into());
        answer.insert("step".into(), line.into());
        answer.insert("ms".into(), millis(began.elapsed()));
        let which = self.which();
        if let Ok(state) = self.with(move |stage| state(stage, which)) {
            answer.extend(state);
        }
        Some((answer.into(), ok))
    }

    fn which(&self) -> Which {
        *self.which.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The window its steps are about, which is there.
    fn window(&self) -> Result<Which, String> {
        let which = self.which();
        match which == Which::Main || self.with(|stage| stage.has_own())? {
            true => Ok(which),
            false => Err("the view has no window of its own; `window main`".to_owned()),
        }
    }

    fn has_front(&self) -> Result<bool, String> {
        self.with(|stage| stage.front().is_some())
    }

    /// Has the stage do this, and waits for it.
    fn with<R: Send + 'static>(
        &self,
        does: impl FnOnce(&mut Stage) -> R + Send + 'static,
    ) -> Result<R, String> {
        let (tell, told) = sync_channel(1);
        (self.tell)(Event::Do(Box::new(move |stage| {
            let _ = tell.send(does(stage));
        })));
        told.recv().map_err(|_| "the program is ending".to_owned())
    }

    fn stepped(&self) -> Result<bool, String> {
        self.with(|stage| stage.terms().stepped)
    }

    /// Waits until this is so.
    fn until(
        &self,
        what: &str,
        within: Duration,
        is: impl Fn(&mut Stage) -> bool + Send + Clone + 'static,
    ) -> Result<(), String> {
        let began = Instant::now();
        while !self.with(is.clone())? {
            if began.elapsed() > within {
                return Err(format!("waited {}ms for {what}", within.as_millis()));
            }
            sleep(Duration::from_millis(3));
        }
        Ok(())
    }

    /// The end of a step that told the view something: when it has seen to that.
    fn told(&self) -> Said {
        let seen = match self.with(|stage| stage.seen_to())? {
            Some(look) => look.recv_timeout(BUSY).is_ok(),
            None => true,
        };
        match seen {
            true => said(json!({})),
            false => said(json!({ "busy": true })),
        }
    }

    /// There is something to touch.
    fn touches(&self) -> Result<Which, String> {
        let which = self.window()?;
        if !self.has_front()? {
            self.there()?;
        }
        Ok(which)
    }

    fn there(&self) -> Result<(), String> {
        let report = self.with(|stage| stage.report())?;
        match (report.on, report.over) {
            (true, _) => Ok(()),
            (false, Some(over)) => Err(format!("the view is at its end: {}", over.how)),
            (false, None) => Err("no view is open".to_owned()),
        }
    }

    /// Lets time pass, or waits for it.
    fn pass(&self, time: Duration) -> Result<(), String> {
        if self.stepped()? {
            let frames = (time.as_secs_f64() * RATE as f64).round();
            self.frames(frames as u64)
        } else {
            sleep(time);
            Ok(())
        }
    }

    /// Waits for so many more pictures; where time is let pass, lets that of so many frames.
    fn frames(&self, count: u64) -> Result<(), String> {
        let had = self.with(move |stage| {
            let had = stage.report().frames;
            if stage.terms().stepped {
                (0..count).for_each(|_| stage.step());
            }
            had
        })?;
        let mut seen = had;
        while seen < had + count {
            self.there()?;
            self.until("another picture", PATIENCE, move |stage| {
                let report = stage.report();
                report.frames > seen || !report.on
            })?;
            seen = self.with(|stage| stage.report().frames)?;
        }
        Ok(())
    }

    fn point(&self, id: u32, tool: Tool, deed: Deed, at: (f64, f64)) -> Result<(), String> {
        let which = self.touches()?;
        self.with(move |stage| stage.point(which, id, tool, deed, at))
    }

    fn does(&self, line: &str) -> Said {
        let (what, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        // What is written has the spaces it ends with.
        let (written, rest) = (rest, rest.trim());
        let mut words: Vec<&str> = rest.split_whitespace().collect();
        match what {
            "help" => said(json!({ "steps": HELP.lines().collect::<Vec<_>>() })),
            "open" => self.open(rest.trim_matches('"')),
            "tap" => self.stroke(Tool::Finger, Button::Main, &[place(&words, what)?], TAP),
            "hold" => {
                let time = time_at_end(&mut words)?.unwrap_or(Duration::from_secs(1));
                self.stroke(Tool::Finger, Button::Main, &[place(&words, what)?], time)
            }
            "click" => {
                let button = match words.pop_if(|word| word.parse::<f64>().is_err()) {
                    None => Button::Main,
                    Some("second") => Button::Second,
                    Some("middle") => Button::Middle,
                    Some(other) => return Err(format!("{other} is no button")),
                };
                self.stroke(Tool::Mouse, button, &[place(&words, what)?], TAP)
            }
            "hover" => {
                self.point(1, Tool::Mouse, Deed::Move, place(&words, what)?)?;
                self.told()
            }
            "drag" => {
                let time = time_at_end(&mut words)?.unwrap_or(Duration::from_millis(300));
                let places = places(&words)?;
                if places.len() < 2 {
                    return Err("drag <x> <y> <x> <y>... [<time>]".to_owned());
                }
                self.stroke(Tool::Finger, Button::Main, &places, time)
            }
            "finger" => self.finger(&words),
            "scroll" => {
                let (x, y, down, right) = match numbers(&words)?[..] {
                    [x, y, down] => (x, y, down, 0.0),
                    [x, y, down, right] => (x, y, down, right),
                    _ => return Err("scroll <x> <y> <down> [<right>]".to_owned()),
                };
                let which = self.touches()?;
                self.with(move |stage| stage.scroll(which, Scroll { x, y, right, down }))?;
                self.told()
            }
            "key" => self.key(words),
            "type" => self.write(written),
            "size" => self.size(&words),
            "whole" | "dark" => {
                let on = match rest {
                    "on" => true,
                    "off" => false,
                    _ => return Err(format!("{what} on|off")),
                };
                let whole = what == "whole";
                let which = self.window()?;
                self.with(move |stage| match whole {
                    true => stage.see_whole(which, on),
                    false => stage.dark(on),
                })?;
                self.told()
            }
            "hide" | "show" => {
                let shown = what == "show";
                let which = self.window()?;
                self.with(move |stage| stage.hide(which, !shown))?;
                self.until("the window", BUSY, move |stage| {
                    stage.setting(which).shown == shown
                })?;
                self.told()
            }
            "wait" => self.wait(rest, &words),
            "press" => self.press(rest.trim_matches('"')),
            "tree" => {
                let parts = self.parts()?;
                said(json!({ "tree": parts.iter().map(part).collect::<Vec<_>>() }))
            }
            "window" => {
                let which = match rest {
                    "main" => Which::Main,
                    "own" => Which::Own,
                    _ => return Err("window main|own".to_owned()),
                };
                if which == Which::Own {
                    self.until("the view's own window", BUSY, |stage| stage.has_own())?;
                }
                *self.which.lock().unwrap_or_else(PoisonError::into_inner) = which;
                said(json!({}))
            }
            "clipboard" => {
                let (way, file) = rest.split_once(' ').unwrap_or((rest, ""));
                let file = file.trim().trim_matches('"');
                let done = match way {
                    "to" => std::fs::write(file, self.with(|stage| stage.clipboard())?),
                    "from" => match std::fs::read_to_string(file) {
                        Ok(text) => {
                            self.with(move |stage| stage.clip(text))?;
                            Ok(())
                        }
                        Err(error) => Err(error),
                    },
                    _ => return Err("clipboard to|from <file>".to_owned()),
                };
                done.map_err(|error| format!("{file}: {error}"))?;
                said(json!({}))
            }
            "picture" => self.picture(rest.trim_matches('"')),
            "text" => {
                let text = self.text()?;
                said(json!({ "text": text.rows, "links": text.links }))
            }
            "lines" => said(json!({ "lines": self.with(Stage::lines)? })),
            "sound" => {
                let room = self.room.as_ref();
                let room = room.ok_or("the speaker is a real one, and nobody listens to it")?;
                let played = room.played();
                let mut answer = json!({
                    "sounded_ms": millis(played.sounded),
                    "loudest": played.loudest,
                    "of_ms": millis(played.long()),
                });
                if played.cut {
                    answer["cut"] = true.into();
                }
                let path = rest.trim_matches('"');
                if !path.is_empty() {
                    let wav = played.wav().ok_or("no speaker was open")?;
                    answer["sound"] = write(path, &wav)?.into();
                }
                said(answer)
            }
            "pace" => {
                let (mut answer, table) = pace(&self.with(Stage::times)?)?;
                let path = rest.trim_matches('"');
                if !path.is_empty() {
                    answer["times"] = write(path, table.as_bytes())?.into();
                }
                said(answer)
            }
            "drop" => {
                let path = Path::new(rest.trim_matches('"')).to_owned();
                self.with(move |stage| stage.dropped(&path))??;
                self.told()
            }
            // Its caller ends the program if that does.
            "close" if rest == "window" && self.window()? == Which::Main => {
                let ends = self.with(Stage::crossed)?;
                said(json!({ "ends": ends }))
            }
            "close" => {
                self.with(Stage::close)?;
                self.gone()?;
                said(json!({}))
            }
            // Its caller ends the program, once this is answered.
            "quit" => said(json!({})),
            other => {
                let line = line.to_owned();
                let own =
                    self.with(move |stage| stage.front().and_then(|front| front.step(&line)))?;
                match own {
                    Some(answer) => said(json!({ "answer": answer? })),
                    None => Err(format!(
                        "there is no step `{other}`; `help` says which there are"
                    )),
                }
            }
        }
    }

    /// Waits until nothing is left of what was closed.
    fn gone(&self) -> Result<(), String> {
        self.until("the view to end", Duration::from_secs(3), Stage::rests)
    }

    fn parts(&self) -> Result<Vec<Part>, String> {
        let parts = self.with(|stage| stage.front().map(|front| front.parts()))?;
        parts.ok_or_else(|| "there is no program around the view".to_owned())
    }

    /// What can be pressed and is called so; else the only one that has this in its name.
    fn named(&self, name: &str) -> Result<Part, String> {
        let mut parts = self.parts()?;
        parts.retain(|part| part.pressed || part.text.is_some());
        let mut like = parts.iter().filter(|part| part.name.contains(name));
        let (one, more) = (like.next(), like.next());
        let one = one.filter(|_| more.is_none() && !name.is_empty());
        let is = parts.iter().find(|part| part.name == name).or(one);
        is.cloned().ok_or_else(|| {
            let names: Vec<&str> = parts.iter().map(|part| &*part.name).collect();
            format!("nothing to press is called {name:?}: there are {names:?}")
        })
    }

    /// Presses it as a person would: seen first, then by the mouse, in its middle.
    fn press(&self, name: &str) -> Said {
        if self.which() == Which::Own {
            return Err("the program's own things are in the first window; `window main`".into());
        }
        let node = self.named(name)?.node;
        self.with(move |stage| {
            if let Some(front) = stage.front() {
                front.seek(node);
            }
        })?;
        let [x, y, width, height] = self.named(name)?.at;
        let at = (x + width / 2.0, y + height / 2.0);
        self.stroke(Tool::Mouse, Button::Main, &[at], TAP)
    }

    fn open(&self, path: &str) -> Said {
        // What the one before keeps is put down first: it may be of the same place.
        self.with(Stage::close)?;
        self.gone()?;
        let path = Path::new(path).to_owned();
        self.with(move |stage| match stage.front() {
            Some(front) => front.open(&path),
            None => stage.open(&path),
        })??;
        self.opened()
    }

    /// Waits for the first picture.
    fn opened(&self) -> Said {
        let stepped = self.stepped()?;
        // It is compiled first, and a debug build of this takes its time for that.
        self.until("its first picture", 6 * PATIENCE, move |stage| {
            let report = stage.report();
            let unseen = stepped || !stage.setting(Which::Main).shown;
            report.over.is_some() || (report.on && unseen) || report.frames > 0
        })?;
        let report = self.with(|stage| stage.report())?;
        if let Some(over) = report.over {
            return Err(over.sentence);
        }
        said(json!({
            "compiled_ms": report.compiled.map(millis),
            "started_ms": report.started.map(millis),
            "of_that_the_device_ms": report.began.map(|began| millis(began.device)),
            "and_its_own_ms": report.began.map(|began| millis(began.rest)),
            "first_picture_ms": report.first.map(millis),
        }))
    }

    /// A pointer that goes down, along these places in this time, and up.
    fn stroke(&self, tool: Tool, button: Button, places: &[(f64, f64)], time: Duration) -> Said {
        let (first, last) = (places[0], places[places.len() - 1]);
        // A mouse is there before it is pressed.
        if tool == Tool::Mouse {
            self.point(1, tool, Deed::Move, first)?;
        }
        self.point(1, tool, Deed::Down(button), first)?;
        let long: f64 = places.windows(2).map(|pair| far(pair[0], pair[1])).sum();
        let moves = (time.as_secs_f64() * RATE as f64).round().max(1.0) as u32;
        for step in 1..=moves {
            self.pass(FRAME)?;
            if places.len() > 1 {
                let at = along(places, long * f64::from(step) / f64::from(moves));
                self.point(1, tool, Deed::Move, at)?;
            }
        }
        self.point(1, tool, Deed::Up(button), last)?;
        self.told()
    }

    fn finger(&self, words: &[&str]) -> Said {
        let [id, deed, x, y] = words[..] else {
            return Err("finger <id> down|move|up <x> <y>".to_owned());
        };
        let deed = match deed {
            "down" => Deed::Down(Button::Main),
            "move" => Deed::Move,
            "up" => Deed::Up(Button::Main),
            other => return Err(format!("a finger does not {other}")),
        };
        let id = id.parse().map_err(|_| format!("{id} is no number"))?;
        self.point(id, Tool::Finger, deed, (number(x)?, number(y)?))?;
        self.told()
    }

    fn key(&self, mut words: Vec<&str>) -> Said {
        let half = match words.first() {
            Some(&"down") => Some(Press::Down),
            Some(&"up") => Some(Press::Up),
            _ => None,
        };
        if half.is_some() {
            words.remove(0);
        }
        let time = time_at_end(&mut words)?.unwrap_or(TAP);
        let Some(place) = words.pop().map(str::to_owned) else {
            return Err("key [down|up] [Shift|Control|Alt]... <name> [<time>]".to_owned());
        };
        let mut held = Held::default();
        let mut beside = Vec::new();
        for word in words {
            match word {
                "Shift" => held.shift = true,
                "Control" => held.control = true,
                "Alt" => held.alt = true,
                other => return Err(format!("{other} is held beside no key")),
            }
            beside.push(format!("{word}Left"));
        }
        // What the host hears of itself needs no view.
        let hosts = ["Escape", "F11"].contains(&&*place);
        let which = match hosts {
            true => self.window()?,
            false => self.touches()?,
        };
        let text = text_of(&place, held);
        let press = |press: Press| {
            let (place, text) = (place.clone(), text.clone());
            self.with(move |stage| stage.key(which, press, &place, text.as_deref(), held))
        };
        // Those are keys too: a view may count them itself.
        let besides = |press: Press| {
            beside.iter().try_for_each(|place| {
                let place = place.clone();
                self.with(move |stage| stage.key(which, press, &place, None, held))
            })
        };
        if half != Some(Press::Up) {
            besides(Press::Down)?;
            press(Press::Down)?;
        }
        match half {
            // How long Escape is held is the person's time, whatever the view's is.
            None if hosts => sleep(time),
            None => self.pass(time)?,
            _ => {}
        }
        if half != Some(Press::Down) {
            press(Press::Up)?;
            besides(Press::Up)?;
        }
        self.told()
    }

    fn write(&self, text: &str) -> Said {
        let which = self.touches()?;
        for one in text.chars() {
            let one_text = one.to_string();
            if self.with(move |stage| stage.write(which, &one_text))? {
                continue;
            }
            // No field is open: the keys that write it.
            let place = place_of(one);
            let place = place.ok_or_else(|| format!("no field is open, and {one:?} is no key"))?;
            for press in [Press::Down, Press::Up] {
                let (place, text) = (place.clone(), one.to_string());
                self.with(move |stage| {
                    stage.key(which, press, &place, Some(&text), Held::default())
                })?;
            }
            // It may be what opens a field: the next is written there, if the view had time to say so.
            self.told()?;
        }
        self.told()
    }

    fn size(&self, words: &[&str]) -> Said {
        let (width, height, scale) = match numbers(words)?[..] {
            [width, height] => (width as u32, height as u32, None),
            [width, height, scale] => (width as u32, height as u32, Some(scale)),
            _ => return Err("size <width> <height> [<scale>]".to_owned()),
        };
        if width == 0 || height == 0 || scale.is_some_and(|scale| scale <= 0.0) {
            return Err("a size of nought".to_owned());
        }
        let which = self.window()?;
        self.with(move |stage| stage.resize(which, width, height, scale))?;
        self.until("the window to be of that size", BUSY, move |stage| {
            let is = stage.setting(which);
            (is.width, is.height) == (width, height)
        })?;
        self.told()
    }

    fn wait(&self, rest: &str, words: &[&str]) -> Said {
        match words[..] {
            [count, "frame" | "frames"] => {
                let count = count.parse().map_err(|_| format!("{count} is no number"))?;
                self.there()?;
                self.frames(count)?;
            }
            ["open"] => return self.opened(),
            ["still"] => self.still(PATIENCE)?,
            ["still", most] => self.still(time(most)?)?,
            ["says", ..] => self.says(rest["says".len()..].trim())?,
            ["text", ..] => {
                let text = rest["text".len()..].trim();
                let began = Instant::now();
                while !self.text()?.rows.contains(text) {
                    if began.elapsed() > PATIENCE {
                        return Err(format!("waited 10s for the text {text:?}"));
                    }
                    self.pass(FRAME)?;
                }
            }
            ["for", ..] => self.waits_for(rest["for".len()..].trim())?,
            [one] => self.pass(time(one)?)?,
            _ => {
                return Err(
                    "wait <time> | <n> frames | still [<time>] | says <text> | text <text> | for <name>"
                        .to_owned(),
                );
            }
        }
        said(json!({}))
    }

    fn waits_for(&self, name: &str) -> Result<(), String> {
        const LONG: Duration = Duration::from_secs(120);
        let began = Instant::now();
        while !self.parts()?.iter().any(|part| part.name.contains(name)) {
            if began.elapsed() > LONG {
                return Err(format!("waited two minutes for {name:?}"));
            }
            sleep(Duration::from_millis(100));
        }
        Ok(())
    }

    fn says(&self, text: &str) -> Result<(), String> {
        let (began, stepped) = (Instant::now(), self.stepped()?);
        let mut passed = Duration::ZERO;
        loop {
            let report = self.with(|stage| stage.report())?;
            if report.says.contains(text) {
                return Ok(());
            }
            self.there()?;
            if passed > PATIENCE {
                return Err(format!("waited 10s for the words {text:?}"));
            }
            self.pass(FRAME)?;
            passed = if stepped {
                passed + FRAME
            } else {
                began.elapsed()
            };
        }
    }

    /// Waits until the picture has been the same for half a second.
    fn still(&self, most: Duration) -> Result<(), String> {
        const LOOKS: Duration = Duration::from_millis(100);
        const SAME: u32 = 5;
        let (mut last, mut same, mut went) = (None, 0, Duration::ZERO);
        while same < SAME {
            if went > most {
                let most = most.as_millis();
                return Err(format!("the picture went on changing for {most}ms"));
            }
            self.pass(LOOKS)?;
            went += LOOKS;
            let now = Some(self.now()?);
            same = if now == last { same + 1 } else { 0 };
            last = now;
        }
        Ok(())
    }

    /// The picture with all in it that the view was told till now.
    fn now(&self) -> Result<Pixels, String> {
        if self.has_front()? {
            return self.around();
        }
        let pick = || -> Result<Option<Pixels>, String> {
            self.there()?;
            let picture = self.with(|stage| stage.picture())?;
            let picture = picture.ok_or("no view is open")?;
            let hangs = |_| "the view gives no sign of life".to_owned();
            picture.recv_timeout(BUSY).map_err(hangs)
        };
        let has = pick()?;
        let report = self.with(|stage| stage.report())?;
        if report.due && !self.stepped()? {
            // One more is on its way, unless nobody is to see it.
            let frames = report.frames;
            self.until("a picture", BUSY, move |stage| {
                stage.report().frames > frames || !stage.setting(Which::Main).shown
            })?;
            return pick()?.ok_or_else(|| "there is no picture".to_owned());
        }
        has.ok_or_else(|| "there is no picture yet; let a frame pass".to_owned())
    }

    /// The same of a window with a program around the view.
    fn around(&self) -> Result<Pixels, String> {
        let which = self.window()?;
        // The view may be on its way, or at its end.
        let stepped = self.stepped()?;
        if let Some(look) = self.with(|stage| stage.seen_to())?
            && look.recv_timeout(BUSY).is_ok()
        {
            let report = self.with(|stage| stage.report())?;
            if report.on && report.due && !stepped {
                let frames = report.frames;
                let is =
                    move |stage: &mut Stage| stage.report().frames > frames || !stage.report().on;
                let _ = self.until("a picture", BUSY, is);
            }
        }
        let picture = self.with(move |stage| stage.read(which))?;
        picture.ok_or_else(|| "there is no GPU for a picture".to_owned())
    }

    fn text(&self) -> Result<Text, String> {
        self.there()?;
        let text = self.with(|stage| stage.text())?.ok_or("no view is open")?;
        text.recv_timeout(BUSY)
            .map_err(|_| "this view says no text: it is no terminal, or busy".to_owned())
    }

    fn picture(&self, path: &str) -> Said {
        if path.is_empty() {
            return Err("picture <file.png>".to_owned());
        }
        let picture = self.now()?;
        said(json!({ "picture": write(path, &picture.png())? }))
    }
}

/// Writes a file, and its directory. Where it is.
fn write(path: &str, bytes: &[u8]) -> Result<String, String> {
    let wrong = |error| format!("{path}: {error}");
    let full = std::path::absolute(path).map_err(wrong)?;
    if let Some(dir) = full.parent() {
        std::fs::create_dir_all(dir).map_err(wrong)?;
    }
    std::fs::write(&full, bytes).map_err(wrong)?;
    Ok(full.display().to_string())
}

fn part(part: &Part) -> Value {
    let mut is = json!({ "name": part.name, "in": part.depth, "at": part.at.map(f64::round) });
    let mut put = |name: &str, value: Value| is[name] = value;
    if part.pressed {
        put("press", true.into());
    }
    if let Some(text) = &part.text {
        put("writes", text.clone().into());
    }
    if let Some(on) = part.on {
        put("on", on.into());
    }
    if !part.seen {
        put("seen", false.into());
    }
    is
}

/// What every answer says of the view and of what is around it.
fn state(stage: &mut Stage, which: Which) -> Map<String, Value> {
    let (report, setting) = (stage.report(), stage.setting(which));
    let at = stage.front().map(|front| front.at());
    let mut state = Map::new();
    let mut put = |name: &str, value: Value| state.insert(name.into(), value);
    if !report.name.is_empty() {
        put("view", report.name.into());
        let is = match (&report.over, report.on) {
            (Some(over), _) => over.how.clone(),
            (None, true) => "on".to_owned(),
            (None, false) => "starting".to_owned(),
        };
        put("is", is.into());
        put("frames", report.frames.into());
    }
    if let Some(over) = report.over.filter(|over| !over.sentence.is_empty()) {
        put("sentence", over.sentence.into());
        put("why", over.error.into());
    }
    if !report.says.is_empty() {
        put("says", report.says.into());
    }
    if let Some(writes) = report.writes {
        put("writes", writes.into());
    }
    if let Some(joins) = report.joins {
        put("joins", joins.into());
    }
    if report.hears {
        put("microphone", true.into());
    }
    put(
        "size",
        json!([setting.width, setting.height, setting.scale]),
    );
    if !setting.shown {
        put("hidden", true.into());
    }
    if stage.is_whole(which) {
        put("whole", true.into());
    }
    if let Some(at) = at {
        put("at", at.into());
    }
    if stage.has_own() {
        put("own_window", true.into());
    }
    state
}

fn millis(time: Duration) -> Value {
    (time.as_millis() as u64).into()
}

fn number(word: &str) -> Result<f64, String> {
    let number = word.trim_end_matches(',').parse::<f64>();
    let number = number.ok().filter(|number| number.is_finite());
    number.ok_or_else(|| format!("{word} is no number"))
}

fn numbers(words: &[&str]) -> Result<Vec<f64>, String> {
    words.iter().map(|word| number(word)).collect()
}

fn places(words: &[&str]) -> Result<Vec<(f64, f64)>, String> {
    let numbers = numbers(words)?;
    match numbers.as_chunks::<2>() {
        (pairs, []) => Ok(pairs.iter().map(|[x, y]| (*x, *y)).collect()),
        _ => Err("a place is two numbers".to_owned()),
    }
}

/// The one place of a step of this name.
fn place(words: &[&str], what: &str) -> Result<(f64, f64), String> {
    match places(words)?[..] {
        [place] => Ok(place),
        _ => Err(format!("{what} <x> <y>")),
    }
}

/// `250ms` or `1.5s`.
fn time(word: &str) -> Result<Duration, String> {
    let (word_, part) = match word.strip_suffix("ms") {
        Some(millis) => (Some(millis), 1000.0),
        None => (word.strip_suffix('s'), 1.0),
    };
    let word_ = word_.ok_or_else(|| format!("{word} is no time: 250ms, 1.5s"))?;
    let time = Duration::try_from_secs_f64(number(word_)? / part);
    time.map_err(|error| format!("{word}: {error}"))
}

/// The time a step ends with, if it ends with one.
fn time_at_end(words: &mut Vec<&str>) -> Result<Option<Duration>, String> {
    let is =
        |word: &mut &str| word.ends_with('s') && word.starts_with(|one: char| one.is_ascii_digit());
    words.pop_if(is).map(time).transpose()
}

fn far(a: (f64, f64), b: (f64, f64)) -> f64 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

/// The place so far along the way through these.
fn along(places: &[(f64, f64)], mut left: f64) -> (f64, f64) {
    for pair in places.windows(2) {
        let long = far(pair[0], pair[1]);
        if left <= long && long > 0.0 {
            let go = |a: f64, b: f64| a + (b - a) * left / long;
            return (go(pair[0].0, pair[1].0), go(pair[0].1, pair[1].1));
        }
        left -= long;
    }
    places[places.len() - 1]
}

/// The key that writes this on a plain keyboard, where that is no question.
fn place_of(one: char) -> Option<String> {
    Some(match one {
        'a'..='z' | 'A'..='Z' => format!("Key{}", one.to_ascii_uppercase()),
        '0'..='9' => format!("Digit{one}"),
        ' ' => "Space".to_owned(),
        _ => return None,
    })
}

/// What a key writes there.
fn text_of(place: &str, held: Held) -> Option<String> {
    if held.control || held.alt {
        return None;
    }
    if place == "Space" {
        return Some(" ".to_owned());
    }
    if let Some(letter) = place.strip_prefix("Key") {
        return Some(match held.shift {
            true => letter.to_owned(),
            false => letter.to_lowercase(),
        });
    }
    let digit = place.strip_prefix("Digit").filter(|_| !held.shift);
    digit.map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_is_gone_evenly() {
        let way = [(0.0, 0.0), (10.0, 0.0), (10.0, 0.0), (10.0, 30.0)];
        assert_eq!(along(&way, 5.0), (5.0, 0.0));
        assert_eq!(along(&way, 25.0), (10.0, 15.0));
        assert_eq!(along(&way, 40.0), (10.0, 30.0));
        assert_eq!(along(&way, 41.0), (10.0, 30.0));
    }

    #[test]
    fn times_and_places_are_read() {
        let mut words = vec!["1", "2", "250ms"];
        let quarter = Duration::from_millis(250);
        assert_eq!(time_at_end(&mut words), Ok(Some(quarter)));
        assert_eq!(places(&words), Ok(vec![(1.0, 2.0)]));
        assert_eq!(time("1.5s"), Ok(6 * quarter));
        assert!(time("1.5").is_err() && time("-1s").is_err() && places(&["1"]).is_err());
        assert_eq!(time_at_end(&mut vec!["KeyS"]), Ok(None));
    }
}
