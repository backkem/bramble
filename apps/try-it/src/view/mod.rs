//! The component's face: a view as `bramble:screen` says, with text, sound and the microphone beside it.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

mod board;
mod colour;
mod paint;

mod bindings {
    #![allow(missing_docs, unreachable_pub)]
    wit_bindgen::generate!({
        world: "graphical",
        path: "../../wit/screen",
        generate_all,
        with: { "wasi:webgpu/webgpu@0.3.0-rc.2": wgpu_wasi::webgpu },
    });
    use super::TryIt;
    export!(TryIt);
}

mod senses {
    #![allow(missing_docs, unreachable_pub)]
    wit_bindgen::generate!({
        inline: "package bramble:app-try-it; world senses { include bramble:text/writes@0.1.0; include bramble:speaker/sounds@0.1.0; include bramble:microphone/hears@0.1.0; }",
        path: ["../../wit/text", "../../wit/speaker", "../../wit/microphone"],
        world: "bramble:app-try-it/senses",
        generate_all,
    });
    use super::TryIt;
    export!(TryIt);
}

use crate::Line;
use crate::bell::{RATE, bell, louden};
use bindings::bramble::screen::host;
use bindings::bramble::screen::types::{Deed, Input, Pointer, Setting};
use bindings::exports::bramble::screen::view::Guest;
use board::{Board, Place, Seen};
use colour::{DARK, LIGHT, Palette};
use paint::{Painter, Shapes};
use senses::bramble::microphone::microphone::{self, Trouble};
use senses::bramble::speaker::speaker;
use senses::bramble::text::host as text;
use senses::bramble::text::types as written;
use std::cell::RefCell;
use std::future::{Future, poll_fn};
use std::mem;
use std::pin::Pin;
use std::task::{Poll, Waker};
use wgpu_wasi::webgpu::GpuTexture;
use wit_bindgen::StreamResult;

struct TryIt;

/// What is recorded: so many parts, each of so many samples, three seconds in all.
const PARTS: usize = 60;
const PART: usize = RATE as usize * 3 / PARTS;

/// What the second button is about.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Doing {
    Nothing,
    Asks,
    Hears,
    Plays,
}

/// The view once it is started.
struct View {
    painter: Painter,
    shapes: Shapes,
    board: Board,
    palette: &'static Palette,
    line: Line,
    /// The field that is written in, and how many there were.
    writes: bool,
    fields: u32,
    /// The finger on a button, and which button.
    pressed: Option<(u32, usize)>,
    rings: u32,
    doing: Doing,
    levels: Vec<f32>,
    played: usize,
    words: &'static str,
}

thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
    /// Jobs for the task that `start` leaves running, and what wakes it: what is answered at once, as `take` is, can
    /// wait for nothing.
    static JOBS: RefCell<(Vec<Job>, Option<Waker>)> = const { RefCell::new((Vec::new(), None)) };
}

type Job = Pin<Box<dyn Future<Output = ()>>>;

fn does(job: impl Future<Output = ()> + 'static) {
    let wakes = JOBS.with_borrow_mut(|(jobs, wakes)| {
        jobs.push(Box::pin(job));
        wakes.take()
    });
    if let Some(wakes) = wakes {
        wakes.wake();
    }
}

/// Begins every job it is given, and is never done.
fn jobs() -> impl Future<Output = ()> {
    poll_fn(|cx| {
        let jobs = JOBS.with_borrow_mut(|(jobs, wakes)| {
            *wakes = Some(cx.waker().clone());
            mem::take(jobs)
        });
        jobs.into_iter().for_each(wit_bindgen::spawn_local);
        Poll::Pending
    })
}

/// Does something with the view and has it drawn; before `start` there is none, and nothing to do.
fn with_view<R>(job: impl FnOnce(&mut View) -> R) -> Option<R> {
    let done = VIEW.with_borrow_mut(|view| view.as_mut().map(job));
    host::ask_frame();
    done
}

fn lay(setting: &Setting) -> Board {
    let covered = setting.covered;
    let across = covered.left + covered.right;
    let down = covered.top + covered.bottom;
    let free = Place {
        x: covered.left as f32,
        y: covered.top as f32,
        width: setting.width.saturating_sub(across) as f32,
        height: setting.height.saturating_sub(down) as f32,
    };
    Board::new(free, setting.scale as f32)
}

fn place(place: Place) -> written::Place {
    written::Place {
        x: place.x.into(),
        y: place.y.into(),
        width: place.width.into(),
        height: place.height.into(),
    }
}

impl View {
    async fn start(setting: &Setting) -> Result<Self, String> {
        let adapter = wgpu_wasi::instance()
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await
            .map_err(|_| "This host has no GPU for a view.")?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .map_err(|error| format!("The GPU gave no device: {error}."))?;
        host::draw_with(wgpu_wasi::device(&device).ok_or("The device is not this host's.")?);
        let painter = Painter::new(device, queue, wgpu_wasi::preferred_format());
        painter.resize(setting.width as f32, setting.height as f32);
        Ok(Self {
            painter,
            shapes: Shapes::default(),
            board: lay(setting),
            palette: if setting.dark { &DARK } else { &LIGHT },
            line: Line::default(),
            writes: false,
            fields: 0,
            pressed: None,
            rings: 0,
            doing: Doing::Nothing,
            levels: Vec::new(),
            played: 0,
            words: "",
        })
    }

    /// Tells the host what stands in the line, and where.
    fn write(&self) {
        let chosen = self.line.selected();
        text::write(&written::Field {
            id: self.fields,
            label: "Write here".into(),
            text: self.line.text().into(),
            selected: written::Range {
                start: chosen.start,
                end: chosen.end,
            },
            taken: self.line.taken(),
            place: place(self.board.line),
            caret: place(self.board.caret(&self.line)),
            lines: false,
            secret: false,
            corrected: true,
            mode: written::Mode::Text,
            enter: written::Enter::Done,
        });
    }

    fn leave(&mut self) {
        if mem::take(&mut self.writes) {
            self.line.leave();
        }
    }

    fn touch(&mut self, pointer: &Pointer) {
        let (x, y) = (pointer.x as f32, pointer.y as f32);
        match pointer.deed {
            Deed::Down(_) => {
                if self.board.line.has(x, y) {
                    if !self.writes {
                        self.writes = true;
                        self.fields += 1;
                    }
                    self.line.put_caret(self.board.touched(&self.line, x));
                    self.write();
                } else if self.board.sound.has(x, y) {
                    self.pressed = Some((pointer.id, 0));
                    self.rings += 1;
                    does(rings(bell(self.rings - 1)));
                } else if self.board.record.has(x, y) {
                    self.pressed = Some((pointer.id, 1));
                    if self.doing == Doing::Nothing {
                        self.doing = Doing::Asks;
                        does(records());
                    } else if self.doing != Doing::Asks {
                        // Whoever records or plays sees it, and ends.
                        self.doing = Doing::Nothing;
                    }
                } else if self.writes {
                    text::leave();
                    self.leave();
                }
            }
            Deed::Move => {}
            Deed::Up(_) | Deed::Gone => {
                self.pressed = self.pressed.filter(|(id, _)| *id != pointer.id);
            }
        }
    }

    fn frame(&mut self, picture: GpuTexture) {
        let pressed = |button| self.pressed.is_some_and(|(_, on)| on == button);
        let seen = Seen {
            line: &self.line,
            writes: self.writes,
            pressed: [pressed(0), pressed(1)],
            records: match self.doing {
                Doing::Nothing | Doing::Asks => "Record",
                Doing::Hears | Doing::Plays => "Stop",
            },
            levels: &self.levels,
            parts: PARTS,
            played: self.played,
            words: self.words,
        };
        board::draw(&self.board, &seen, self.palette, &mut self.shapes);
        let texture = wgpu_wasi::texture(picture);
        self.painter
            .paint(&texture, &self.shapes, self.palette.paper);
    }

    /// Says what is going on, on the picture and to who cannot see it.
    fn say(&mut self, doing: Doing, words: &'static str) {
        self.doing = doing;
        self.words = words;
        host::say(words);
    }
}

/// Plays `samples`, and answers when they were heard. `written` hears how many of them are on their way, and says
/// whether to go on.
async fn plays(
    samples: Vec<f32>,
    written: impl Fn(usize) -> bool + 'static,
) -> Result<(), speaker::Trouble> {
    let (mut writer, sound) = senses::wit_stream::new::<f32>();
    wit_bindgen::spawn_local(async move {
        let mut done = 0;
        for part in samples.chunks(PART) {
            // Something is left only if nobody listens any more.
            if !writer.write_all(part.to_vec()).await.is_empty() {
                return;
            }
            done += part.len();
            if !written(done) {
                return;
            }
        }
    });
    speaker::play(RATE, 1, sound).await
}

async fn rings(bell: Vec<f32>) {
    let heard = plays(bell, |_| true).await;
    if let Err(speaker::Trouble::NotFound | speaker::Trouble::NotSupported) = heard {
        with_view(|view| {
            view.words = "There is no speaker.";
            host::say(view.words);
        });
    }
}

/// Records three seconds, or until the button is pressed once more, and plays them.
async fn records() {
    let ends = |words| {
        with_view(|view| view.say(Doing::Nothing, words));
    };
    let mut samples = match hears().await {
        Ok(samples) if !samples.is_empty() => samples,
        Ok(_) => return ends(""),
        Err(trouble) => {
            return ends(match trouble {
                Trouble::NotAllowed => "The microphone is not allowed.",
                Trouble::NotFound => "There is no microphone.",
                Trouble::NotReadable => "The microphone is in use.",
                Trouble::NotSupported => "This microphone does not fit.",
            });
        }
    };
    louden(&mut samples);
    with_view(|view| view.say(Doing::Plays, "Playing"));
    let heard = plays(samples, |done| {
        with_view(|view| {
            view.played = done.div_ceil(PART);
            view.doing == Doing::Plays
        }) == Some(true)
    });
    ends(match heard.await {
        Ok(()) | Err(speaker::Trouble::Aborted) => "",
        Err(_) => "There is no speaker.",
    });
}

async fn hears() -> Result<Vec<f32>, Trouble> {
    let mut sound = microphone::listen(RATE, true).await?;
    with_view(|view| {
        view.levels.clear();
        view.played = 0;
        view.say(Doing::Hears, "Listening");
    });
    let mut samples: Vec<f32> = Vec::with_capacity(PARTS * PART);
    while samples.len() < PARTS * PART {
        let (status, some) = sound.read(Vec::with_capacity(PART)).await;
        samples.extend(some);
        let goes_on = with_view(|view| {
            while let Some(part) = samples.as_chunks::<PART>().0.get(view.levels.len()) {
                let loud = part.iter().fold(0f32, |loud, one| loud.max(one.abs()));
                view.levels.push(loud);
            }
            view.doing == Doing::Hears
        });
        // The host ends it when the view is hidden, or the microphone is gone.
        if status == StreamResult::Dropped || goes_on != Some(true) {
            break;
        }
    }
    samples.truncate(PARTS * PART);
    Ok(samples)
}

impl senses::exports::bramble::text::typing::Guest for TryIt {
    fn hear(field: u32, word: written::Word) {
        with_view(|view| {
            if !view.writes || field != view.fields {
                return;
            }
            let range = |range: written::Range| range.start..range.end;
            match word {
                written::Word::Edit(edit) => view.line.change(
                    edit.count,
                    range(edit.replaced),
                    &edit.text,
                    range(edit.selected),
                    edit.composing.map(range),
                ),
                written::Word::Entered => {
                    text::leave();
                    view.leave();
                }
                written::Word::Left => view.leave(),
            }
        });
    }
}

impl Guest for TryIt {
    async fn start(setting: Setting) -> Result<(), String> {
        let view = View::start(&setting).await?;
        VIEW.set(Some(view));
        // Runs on when `start` has answered, for as long as the view does.
        wit_bindgen::spawn_local(jobs());
        Ok(())
    }

    fn change(setting: Setting) {
        with_view(|view| {
            view.painter
                .resize(setting.width as f32, setting.height as f32);
            view.palette = if setting.dark { &DARK } else { &LIGHT };
            let board = lay(&setting);
            if mem::replace(&mut view.board, board) != board && view.writes {
                view.write();
            }
        });
    }

    fn take(input: Input) {
        if let Input::Pointer(pointer) = input {
            with_view(|view| view.touch(&pointer));
        }
    }

    fn frame(_: u64, picture: GpuTexture) {
        VIEW.with_borrow_mut(|view| {
            if let Some(view) = view {
                view.frame(picture);
            }
        });
    }

    fn back() -> bool {
        false
    }

    async fn close() {}
}
