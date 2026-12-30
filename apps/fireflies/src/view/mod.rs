//! The component's face: a view as `bramble:screen` says. `landscape` says what stands still, and `paint`
//! draws it and the lights with `wgpu`.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

mod colour;
mod landscape;
mod paint;

mod bindings {
    #![allow(missing_docs, unreachable_pub)]
    wit_bindgen::generate!({
        world: "graphical",
        path: "../../wit/screen",
        generate_all,
        with: { "wasi:webgpu/webgpu@0.3.0-rc.2": wgpu_wasi::webgpu },
    });
    use super::Fireflies;
    export!(Fireflies);
}

use crate::{Canvas, Hand, Meadow, Point, Touch, Way};
use bindings::bramble::screen::host;
use bindings::bramble::screen::types::{
    Deed, Input, Key, Keys, Pointer, Press, Setting, Tool, Uses,
};
use bindings::exports::bramble::screen::view::Guest;
use paint::Painter;
use std::cell::RefCell;
use wgpu_wasi::webgpu::GpuTexture;

struct Fireflies;

const KEYS: [&str; 5] = ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Space"];

/// What stands beside the picture.
const WORDS: &str =
    "Fireflies over a lake at dusk. Move or hold to draw them near, tap to scatter them.";

/// The view once it is started.
struct View {
    meadow: Meadow,
    painter: Painter,
    shown: bool,
}

thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
}

/// Does something with the view; before `start` there is none, and nothing to do.
fn with_view(job: impl FnOnce(&mut View)) {
    VIEW.with_borrow_mut(|view| view.as_mut().map(job));
}

fn canvas(setting: &Setting) -> Canvas {
    Canvas {
        width: setting.width as f32,
        height: setting.height as f32,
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
        host::say(WORDS);
        let seed = wasip3::random::random::get_random_u64();
        let mut meadow = Meadow::new(canvas(setting), seed);
        meadow.calm(setting.calm);
        Ok(Self {
            meadow,
            painter: Painter::new(device, queue, wgpu_wasi::preferred_format()),
            shown: setting.shown,
        })
    }

    fn frame(&mut self, now: u64, picture: GpuTexture) {
        self.meadow.advance(now as f64 / 1e9);
        self.painter
            .paint(&wgpu_wasi::texture(picture), &self.meadow);
        // The lights never rest; only nobody looking stops them.
        if self.shown {
            host::ask_frame();
        }
    }

    fn change(&mut self, setting: &Setting) {
        let canvas = canvas(setting);
        if canvas != self.meadow.canvas() {
            self.meadow.resize(canvas);
        }
        if !setting.focused {
            self.meadow.release_keys();
        }
        if !setting.shown {
            self.meadow.release();
        }
        self.meadow.calm(setting.calm);
        self.shown = setting.shown;
        if self.shown {
            host::ask_frame();
        }
    }

    fn point(&mut self, pointer: Pointer) {
        self.meadow.hand(Hand {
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
        let way = match key.place.as_str() {
            "ArrowLeft" => Way::Left,
            "ArrowRight" => Way::Right,
            "ArrowUp" => Way::Up,
            "ArrowDown" => Way::Down,
            _ => {
                if key.press == Press::Down {
                    self.meadow.startle();
                }
                return;
            }
        };
        if key.press != Press::Again {
            self.meadow.arrow(way, key.press == Press::Down);
        }
    }
}

impl Guest for Fireflies {
    async fn start(setting: Setting) -> Result<(), String> {
        let view = View::start(&setting).await?;
        VIEW.set(Some(view));
        Ok(())
    }

    fn change(setting: Setting) {
        with_view(|view| view.change(&setting));
    }

    fn take(input: Input) {
        with_view(|view| match input {
            Input::Pointer(pointer) => view.point(pointer),
            Input::Key(key) => view.key(&key),
            Input::Scroll(_) => {}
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
