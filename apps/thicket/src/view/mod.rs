//! The component's face: a view as `bramble:screen` says. `picture` says what is seen, as a list of
//! shapes; `paint` draws such a list with `wgpu`, and knows nothing of the game.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

mod colour;
mod paint;
mod picture;

mod bindings {
    #![allow(missing_docs, unreachable_pub)]
    wit_bindgen::generate!({
        world: "graphical",
        path: "../../wit/screen",
        generate_all,
        with: { "wasi:webgpu/webgpu@0.3.0-rc.2": wgpu_wasi::webgpu },
    });
    use super::Thicket;
    export!(Thicket);
}

use crate::{Canvas, Play, Point, Pointer as Hand, Touch};
use bindings::bramble::screen::host;
use bindings::bramble::screen::types::{
    Deed, Input, Key, Keys, Pointer, Press, Setting, Tool, Uses,
};
use bindings::exports::bramble::screen::view::Guest;
use colour::{DARK, LIGHT, Palette};
use paint::{Painter, Shapes};
use std::cell::RefCell;
use wgpu_wasi::webgpu::GpuTexture;

struct Thicket;

/// The keys the game steers and begins by.
const KEYS: [&str; 10] = [
    "ArrowLeft",
    "ArrowRight",
    "ArrowUp",
    "ArrowDown",
    "KeyA",
    "KeyD",
    "KeyW",
    "KeyS",
    "Enter",
    "Space",
];

/// The view once it is started.
struct View {
    play: Play,
    palette: &'static Palette,
    calm: bool,
    painter: Painter,
    shapes: Shapes,
    said: String,
}

thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
}

/// Does something with the view; before `start` there is none, and nothing to do.
fn with_view(job: impl FnOnce(&mut View)) {
    VIEW.with_borrow_mut(|view| view.as_mut().map(job));
}

fn palette(setting: &Setting) -> &'static Palette {
    if setting.dark { &DARK } else { &LIGHT }
}

fn canvas(setting: &Setting) -> Canvas {
    let covered = setting.covered;
    let covered = [covered.left, covered.top, covered.right, covered.bottom];
    Canvas {
        width: setting.width as f32,
        height: setting.height as f32,
        scale: setting.scale as f32,
        covered: covered.map(|edge| edge as f32),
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
        host::use_input(&Uses {
            keys: Keys::These(KEYS.map(str::to_owned).into()),
            scroll: false,
        });
        let canvas = canvas(setting);
        let painter = Painter::new(device, queue, wgpu_wasi::preferred_format());
        painter.resize(canvas.width, canvas.height);
        Ok(Self {
            play: Play::new(canvas, wasip3::random::random::get_random_u64()),
            palette: palette(setting),
            calm: setting.calm,
            painter,
            shapes: Shapes::default(),
            said: String::new(),
        })
    }

    fn frame(&mut self, now: u64, picture: GpuTexture) {
        self.play.advance(now as f64 / 1e9);
        picture::draw(&self.play, self.palette, self.calm, &mut self.shapes);
        let texture = wgpu_wasi::texture(picture);
        self.painter
            .paint(&texture, &self.shapes, self.palette.ground);
        let words = self.play.words();
        if words != self.said {
            host::say(&words);
            self.said = words;
        }
        self.go_on();
    }

    /// Asks for the next frame, if the picture will be another by then.
    fn go_on(&self) {
        if !self.play.still() {
            host::ask_frame();
        }
    }

    fn point(&mut self, pointer: Pointer) {
        self.play.pointer(Hand {
            id: pointer.id,
            finger: pointer.tool != Tool::Mouse,
            touch: match pointer.deed {
                Deed::Down(_) => Touch::Down,
                Deed::Move => Touch::Move,
                Deed::Up(_) => Touch::Up,
                Deed::Gone => Touch::Gone,
            },
            at: Point::new(pointer.x as f32, pointer.y as f32),
        });
    }

    fn key(&mut self, key: &Key) {
        if key.press != Press::Again {
            self.play.key(&key.place, key.press == Press::Down);
        }
    }
}

impl Guest for Thicket {
    async fn start(setting: Setting) -> Result<(), String> {
        let view = View::start(&setting).await?;
        VIEW.set(Some(view));
        Ok(())
    }

    fn change(setting: Setting) {
        with_view(|view| {
            let canvas = canvas(&setting);
            if canvas != view.play.canvas() {
                view.play.resize(canvas);
                view.painter.resize(canvas.width, canvas.height);
            }
            if !setting.focused {
                view.play.release();
            }
            if !setting.shown {
                view.play.hide();
            }
            view.palette = palette(&setting);
            view.calm = setting.calm;
            host::ask_frame();
        });
    }

    fn take(input: Input) {
        with_view(|view| {
            match input {
                Input::Pointer(pointer) => view.point(pointer),
                Input::Key(key) => view.key(&key),
                Input::Scroll(_) => {}
            }
            view.go_on();
        });
    }

    fn frame(now: u64, picture: GpuTexture) {
        with_view(|view| view.frame(now, picture));
    }

    fn back() -> bool {
        false
    }

    async fn close() {}
}
