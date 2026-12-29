//! A window on a PC that runs a view of Bramble's (`wit/screen/screen.wit`), and a remote control for it.
//!
//! ```text
//! bramble-window [<view.wasm>] [options]        a window, until it is closed
//! bramble-window [<view.wasm>] --unseen         the same with no window, no speaker and no microphone
//! bramble-window do [--name <name>] [--home <directory>] <step>    has the one that runs do a step, and prints its answer
//! bramble-window do [...] --file <steps>        many, a line each, from a file or `-`
//! bramble-window play <steps> [options]         does them by itself with no window, and ends
//! ```
//!
//! Its options:
//!
//! ```text
//! --size <width>x<height>   1000x700 if not said, or what the program has; with no window in the picture's pixels, else in the screen's lengths
//! --scale <factor>          how large things are in the picture; in a window, beside what the system has
//! --dark                    with no window: the surroundings are dark
//! --stepped                 time passes by the steps alone, a sixtieth of a second for each picture
//! --seed <number>           what the view's randomness is made of
//! --home <directory>    its own directory, with the way to it for `do` and what views keep; else the one the system has for it
//! --keeps <directory>|none  where views keep what they keep, if not there
//! --away                it begins with nobody seeing it, where something is around the view that brings it back
//! --steered             it does what `do` asks; without it a window takes `show` alone. One with no window does so by itself
//! --mute                    a window with neither a speaker nor a microphone
//! --name <name>             which of several this is to `do`; `main` if not said
//! ```
//!
//! `bramble-window do help` says the steps.
//!
//! Another program is the same with something around the view ([`Program`], [`Front`]): Bramble itself for a computer.

mod control;
mod editor;
mod front;
mod home;
mod keeps;
mod pace;
mod quiet;
mod seen;
#[cfg(windows)]
mod speaker;
mod stage;
mod steps;
mod unseen;
mod wav;

pub use bramble_screen_host::terminal::{Program as Reached, Said};
pub use bramble_screen_host::{
    Button, Deed, Glass, NoView, Press, Scroll, Spot, Tool, about, begins,
};
pub use front::{Ask, Front, Part, Place, Where};
pub use stage::{Held, Over, Report, directory};

use bramble_screen_host::{Host, config};
use keeps::Keeps;
use quiet::{Quiet, Room};
use stage::{Around, Event, Stage, Tell, Terms, setting};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use steps::Hand;

/// What a program around the view starts with.
pub struct Start {
    /// The words that are no options of the window's.
    pub words: Vec<String>,
    /// There is a window, and a person who may be before it.
    pub seen: bool,
    /// The program's own directory, if there is any to be had.
    pub home: Option<PathBuf>,
    /// Has [`Front::woken`] called; on any thread.
    pub wakes: Arc<dyn Fn() + Send + Sync>,
}

/// What makes what is around the view, on the thread of the windows.
pub type Fronts = Box<dyn FnOnce(Start) -> Result<Box<dyn Front>, String>>;

/// A program: its name, and what it has around the view.
pub struct Program {
    /// What it is started by, and has its own directory by.
    pub name: &'static str,
    /// How large its window is at first, in lengths for the eye, where nobody says.
    pub size: (f64, f64),
    /// What is around the view, if anything is.
    pub front: Option<Fronts>,
}

impl Program {
    /// Nothing around the view.
    pub fn plain() -> Self {
        Self {
            name: "bramble-window",
            size: (1000.0, 700.0),
            front: None,
        }
    }
}

/// What the program was told.
struct Told {
    /// What is no option.
    words: Vec<String>,
    unseen: bool,
    mute: bool,
    away: bool,
    steered: bool,
    dark: bool,
    size: Option<(f64, f64)>,
    scale: f64,
    terms: Terms,
    /// Where views keep; not said, and nowhere.
    keeps: Option<Option<PathBuf>>,
    home: Option<PathBuf>,
    name: String,
    file: Option<String>,
}

/// Does what the command line says, until the window is closed or the steps are done.
pub fn run(program: Program) -> ExitCode {
    let name = program.name;
    match does(program) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{name}: {error}");
            ExitCode::from(2)
        }
    }
}

fn does(program: Program) -> Result<bool, String> {
    let mut words: Vec<String> = std::env::args().skip(1).collect();
    let first = words.first().map(String::as_str);
    match first {
        Some("--help" | "-h" | "help") => {
            let name = program.name;
            println!("{name} [<view.wasm>] | do <step> | play <steps>\n\nThe steps:");
            print!("{}", steps::HELP);
            Ok(true)
        }
        Some("do") => {
            words.remove(0);
            sends(program.name, words)
        }
        Some("play") => {
            words.remove(0);
            let mut told = told(words, program.front.is_some())?;
            told.unseen = true;
            let first =
                !told.words.is_empty() && (told.words.len() == 1 || program.front.is_some());
            let steps = first.then(|| told.words.remove(0));
            let steps = lines(&steps.ok_or("play <steps>")?)?;
            shows(program, told, Some(steps))
        }
        _ => {
            let told = told(words, program.front.is_some())?;
            if told.words.len() > 1 && program.front.is_none() {
                return Err("one view at a time".to_owned());
            }
            shows(program, told, None)
        }
    }
}

/// Reads the options. Those it does not know are the program's around the view, if there is one.
fn told(words: Vec<String>, front: bool) -> Result<Told, String> {
    let mut told = Told {
        words: Vec::new(),
        unseen: false,
        mute: false,
        away: false,
        steered: false,
        dark: false,
        size: None,
        scale: 1.0,
        terms: Terms {
            stepped: false,
            seed: None,
        },
        keeps: None,
        home: None,
        name: "main".to_owned(),
        file: None,
    };
    let mut words = words.into_iter();
    while let Some(word) = words.next() {
        let mut value = || words.next().ok_or_else(|| format!("{word} wants a value"));
        let wrong = |value: &str| format!("{word}: {value}");
        match word.as_str() {
            "--unseen" => told.unseen = true,
            "--mute" => told.mute = true,
            "--away" if front => told.away = true,
            "--steered" => told.steered = true,
            "--dark" => told.dark = true,
            "--stepped" => told.terms.stepped = true,
            "--size" => {
                let value = value()?;
                let sizes = value.split_once('x').and_then(|(width, height)| {
                    Some((width.parse::<u32>().ok()?, height.parse::<u32>().ok()?))
                });
                let sizes = sizes.filter(|(width, height)| *width > 0 && *height > 0);
                let (width, height) = sizes.ok_or_else(|| wrong(&value))?;
                told.size = Some((width.into(), height.into()));
            }
            "--scale" => {
                let value = value()?;
                let scale = value.parse::<f64>().ok();
                let scale = scale.filter(|scale| scale.is_finite() && *scale > 0.0);
                told.scale = scale.ok_or_else(|| wrong(&value))?;
            }
            "--seed" => {
                let value = value()?;
                told.terms.seed = Some(value.parse().map_err(|_| wrong(&value))?);
            }
            "--keeps" => {
                let value = value()?;
                told.keeps = Some((value != "none").then(|| value.into()));
            }
            "--home" => told.home = Some(value()?.into()),
            "--name" => told.name = value()?,
            "--file" => told.file = Some(value()?),
            other if other.starts_with("--") && !front => {
                return Err(format!("{other} is no option"));
            }
            _ => told.words.push(word),
        }
    }
    Ok(told)
}

/// The lines of a file, or of what comes in.
fn lines(file: &str) -> Result<Vec<String>, String> {
    let all = match file {
        "-" => std::io::read_to_string(std::io::stdin()),
        file => std::fs::read_to_string(file),
    };
    let all = all.map_err(|error| format!("{file}: {error}"))?;
    Ok(all.lines().map(str::to_owned).collect())
}

/// `do`: its own options first, then the step as it stands.
fn sends(program: &str, mut words: Vec<String>) -> Result<bool, String> {
    let (mut name, mut home) = ("main".to_owned(), directory(program));
    while words.len() > 1 {
        match &*words[0] {
            "--name" => name = words.remove(1),
            "--home" => home = Some(words.remove(1).into()),
            _ => break,
        }
        words.remove(0);
    }
    // What is typed may be anything.
    let is = |word: &&String| word.strip_prefix("--").is_some_and(|word| !word.is_empty());
    let late = words.iter().skip(1).find(is);
    if let Some(late) = late.filter(|_| words[0] != "type") {
        return Err(format!(
            "{late} stands after the step: an option comes before it, as in `do {late} ... {}`",
            words[0]
        ));
    }
    let home = home.ok_or("this person has no directory")?;
    let steps = match &words[..] {
        [] => return Err("do <step>, or do --file <steps>".to_owned()),
        [option, file] if option == "--file" => lines(file)?,
        _ => vec![words.join(" ")],
    };
    control::send(&home, &name, steps.into_iter())
}

/// Shows a view, in a window or not; does `steps` and ends, or stays and can be reached.
fn shows(program: Program, told: Told, steps: Option<Vec<String>>) -> Result<bool, String> {
    let room = (told.unseen || told.mute).then(Arc::<Room>::default);
    let host = Host::new(&config()).map_err(|error| format!("{error:?}"))?;
    let host = Arc::new(match &room {
        Some(room) => host.with_audio(Quiet(Arc::clone(room))),
        #[cfg(windows)]
        None => host.with_audio(speaker::Speaker),
        #[cfg(not(windows))]
        None => host,
    });
    // One who looks is to find it as they left it; a check, as if for the first time, unless it says where.
    let for_good = !told.unseen || told.home.is_some();
    let home = told.home.or_else(|| directory(program.name));
    let keeps = match told.keeps {
        Some(keeps) => keeps,
        None => home
            .as_ref()
            .filter(|_| for_good)
            .map(|dir| dir.join("keeps")),
    };
    let (send, events) = channel::<Option<Event>>();
    let windows = if told.unseen {
        None
    } else {
        Some(seen::events()?)
    };
    let wakes = windows.as_ref().map(|(_, wakes)| wakes.clone());
    let say = move |event: Option<Event>| {
        let _ = send.send(event);
        if let Some(wakes) = &wakes {
            let _ = wakes.send_event(seen::Woken);
        }
    };
    let quit = {
        let say = say.clone();
        move || say(None)
    };
    let tell: Tell = Arc::new(move |event| say(Some(event)));
    let hand = Hand::new(Arc::clone(&tell), room);
    let Program { name, size, front } = program;
    // Before anything is begun: of one name there is one.
    let dir = home.as_deref().ok_or("this person has no directory");
    if let (Ok(dir), true) = (dir, for_good) {
        home::make(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
        if home::is_open(dir) {
            let dir = dir.display();
            eprintln!(
                "{name}: others at this computer may be able to read {dir}, and what is private is in it"
            );
        }
    }
    let control = match &steps {
        Some(_) => None,
        // Who starts it again looks for the one there is.
        None if front.is_some() && !told.unseen && control::runs(dir?, &told.name) => {
            // The system does, with the computer, and looks for none.
            let step = (!told.away).then(|| "show".to_owned());
            return control::send(dir?, &told.name, step.into_iter());
        }
        None => {
            let steered = told.steered || told.unseen;
            let quit = quit.clone();
            Some(control::open(
                dir?,
                &told.name,
                hand.clone(),
                steered,
                quit,
            )?)
        }
    };
    let size = told.size.unwrap_or(size);
    let mut words = told.words;
    let view = match front {
        Some(_) => None,
        None => words.pop(),
    };
    let start = Start {
        words,
        seen: !told.unseen,
        home,
        wakes: {
            let tell = Arc::clone(&tell);
            Arc::new(move || tell(Event::Woken))
        },
    };
    let front = front.map(|front| front(start)).transpose()?;
    let make = move |around: Box<dyn Around>, (width, height), scale, dark| {
        let setting = setting(width, height, scale, dark);
        let keeps = Keeps::new(keeps);
        let mut stage = Stage::new(host, tell, around, told.terms, keeps, setting, front);
        if let Some(view) = view
            && let Err(error) = stage.open(view.as_ref())
        {
            eprintln!("{name}: {error}");
        }
        stage
    };

    // Steps of its own are done on a thread, as those from afar are.
    let does = steps.map(|steps| {
        std::thread::spawn(move || {
            let well = steps.iter().filter_map(|step| {
                let (answer, ok) = hand.step(step)?;
                println!("{answer}");
                Some(ok)
            });
            let well = well.take_while(|ok| *ok).count() == steps_of(&steps);
            quit();
            well
        })
    });
    let ended = |mut stage: Stage, events: &Receiver<Option<Event>>| {
        unseen::end(&mut stage, events);
        stage.ends();
    };
    match windows {
        None => {
            let (width, height) = size;
            let size = (width as u32, height as u32);
            let mut stage = make(
                Box::<unseen::Nowhere>::default(),
                size,
                told.scale,
                told.dark,
            );
            if told.away {
                stage.goes_away();
            }
            unseen::live(&mut stage, &events);
            ended(stage, &events);
        }
        Some((windows, _)) => {
            let make =
                move |around: Box<dyn Around>, size: winit::dpi::PhysicalSize<u32>, scale, dark| {
                    make(around, (size.width.max(1), size.height.max(1)), scale, dark)
                };
            let stage = seen::live(
                windows,
                &events,
                size,
                told.scale,
                told.away,
                Box::new(make),
            )?;
            ended(stage, &events);
        }
    }
    // Whoever still waits for the stage hears that the program ends.
    drop(events);
    drop(control);
    Ok(does.is_none_or(|does| does.join().unwrap_or(false)))
}

/// How many of these lines are steps.
fn steps_of(lines: &[String]) -> usize {
    let is = |line: &&String| !line.trim().is_empty() && !line.trim_start().starts_with('#');
    lines.iter().filter(is).count()
}
