//! The component: compiled for wasm only.

// Generated bindings and `export!` need unsafe (raw ABI glue); our own code here does not.
#![allow(unsafe_code)]

mod bindings {
    #![allow(missing_docs, unreachable_pub)]
    wit_bindgen::generate!({
        world: "graphical",
        path: "../../wit/screen",
        generate_all,
    });
    use super::Probe;
    export!(Probe);
}

/// What a view may keep (decision 0107).
mod keeps {
    #![allow(missing_docs, unreachable_pub)]
    wit_bindgen::generate!({
        inline: "package bramble:screen-probe; world keeps { import wasi:keyvalue/store@0.2.0-draft2; }",
        path: "../../wit/deps/keyvalue",
        world: "bramble:screen-probe/keeps",
        generate_all,
    });
    pub(super) use wasi::keyvalue::store;
}

/// Text, sound and the microphone (decision 0112).
mod senses {
    #![allow(missing_docs, unreachable_pub)]
    wit_bindgen::generate!({
        inline: "package bramble:screen-probe; world senses { include bramble:text/writes@0.1.0; include bramble:speaker/sounds@0.1.0; include bramble:microphone/hears@0.1.0; }",
        path: ["../../wit/text", "../../wit/speaker", "../../wit/microphone"],
        world: "bramble:screen-probe/senses",
        generate_all,
    });
    use super::Probe;
    export!(Probe);
}

use bindings::bramble::screen::host;
use bindings::bramble::screen::types::{Input, Keys, Press, Setting, Uses};
use bindings::exports::bramble::screen::view::Guest;
use bindings::wasi::webgpu::webgpu as gpu;
use keeps::store;
use senses::bramble::microphone::microphone;
use senses::bramble::speaker::speaker;
use senses::bramble::text::host as text;
use senses::bramble::text::types::{Edit, Enter, Field, Mode, Place, Range, Word};
use std::cell::{Cell, RefCell};
use std::future::{Future, poll_fn};
use std::mem;
use std::pin::Pin;
use std::task::{Poll, Waker};
use wit_bindgen::rt::async_support::StreamWriter;

const SHADER: &str = "
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
  var corners = array<vec2f, 3>(vec2f(0.0, 1.0), vec2f(-1.0, -1.0), vec2f(1.0, -1.0));
  return vec4f(corners[i], 0.0, 1.0);
}
@fragment fn fs() -> @location(0) vec4f { return vec4f(1.0, 0.4, 0.2, 1.0); }
";
const GROUND: gpu::GpuColor = gpu::GpuColor {
    r: 0.2,
    g: 0.2,
    b: 0.4,
    a: 1.0,
};

struct Probe;

/// What a picture is drawn with: gone with its device.
struct Brush {
    device: gpu::GpuDevice,
    queue: gpu::GpuQueue,
    pipeline: gpu::GpuRenderPipeline,
}

thread_local! {
    static BRUSH: RefCell<Option<Brush>> = const { RefCell::new(None) };
    static MENU: Cell<bool> = const { Cell::new(false) };
    static FIELD: RefCell<Option<Field>> = const { RefCell::new(None) };
    /// A sound that is not at its end.
    static SOUND: RefCell<Option<StreamWriter<f32>>> = const { RefCell::new(None) };
}

impl Brush {
    async fn new() -> Result<Self, String> {
        let instance = gpu::get_gpu();
        let adapter = instance
            .request_adapter(None)
            .await
            .ok_or("This host has no GPU for a view.")?;
        let device = adapter
            .request_device(None)
            .await
            .map_err(|error| format!("The GPU gave no device: {}.", error.message))?;
        let module = device.create_shader_module(&gpu::GpuShaderModuleDescriptor {
            code: SHADER.into(),
            compilation_hints: None,
            label: None,
        });
        let pipeline = device.create_render_pipeline(gpu::GpuRenderPipelineDescriptor {
            vertex: gpu::GpuVertexState {
                buffers: None,
                module: &module,
                entry_point: Some("vs".into()),
                constants: None,
            },
            primitive: None,
            depth_stencil: None,
            multisample: None,
            fragment: Some(gpu::GpuFragmentState {
                targets: vec![Some(gpu::GpuColorTargetState {
                    format: instance.get_preferred_canvas_format(),
                    blend: None,
                    write_mask: None,
                })],
                module: &module,
                entry_point: Some("fs".into()),
                constants: None,
            }),
            layout: gpu::GpuLayoutMode::Auto,
            label: None,
        });
        Ok(Self {
            queue: device.queue(),
            device,
            pipeline,
        })
    }

    fn binds_nothing(&self) {
        let entry = gpu::GpuBindGroupLayoutEntry {
            binding: 0,
            visibility: gpu::GpuShaderStage::FRAGMENT,
            buffer: Some(gpu::GpuBufferBindingLayout {
                type_: None,
                has_dynamic_offset: None,
                min_binding_size: Some(0),
            }),
            sampler: None,
            texture: None,
            storage_texture: None,
        };
        let layout = gpu::GpuBindGroupLayoutDescriptor {
            entries: vec![entry],
            label: None,
        };
        drop(self.device.create_bind_group_layout(&layout));
        host::say("bound nothing");
    }

    fn paint(&self, picture: &gpu::GpuTexture) {
        let view = picture.create_view(None);
        let encoder = self.device.create_command_encoder(None);
        let pass = encoder.begin_render_pass(&gpu::GpuRenderPassDescriptor {
            color_attachments: vec![Some(gpu::GpuRenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                clear_value: Some(GROUND),
                load_op: gpu::GpuLoadOp::Clear,
                store_op: gpu::GpuStoreOp::Store,
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
            max_draw_count: None,
            label: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.draw(3, None, None, None);
        pass.end();
        self.queue.submit(&[&encoder.finish(None)]);
    }
}

/// Counts how often it was asked to, over all its openings.
fn count() -> Result<u8, store::Error> {
    let kept = store::open("view")?;
    let last = kept.get("count")?.and_then(|value| value.first().copied());
    let count = last.unwrap_or(0).wrapping_add(1);
    kept.set("count", &[count])?;
    Ok(count)
}

/// Asks for a store that is not its own, and to keep more than a view may.
fn too_much() -> Result<(), store::Error> {
    if let Err(error) = store::open("another") {
        host::say(&format!("another store: {error:?}"));
    }
    store::open("view")?.set("count", &[7; 1 << 16])
}

/// Takes a new brush and tells the host its device; answers when that device is lost.
fn take_up(brush: Brush) -> impl Future<Output = ()> {
    let lost = brush.device.lost();
    host::draw_with(&brush.device);
    BRUSH.set(Some(brush));
    async move {
        lost.await;
    }
}

/// Has the person write in a field: a new one, that begins with `text`.
fn writes(text: &str, lines: bool, secret: bool) {
    let end = text.encode_utf16().count() as u32;
    let id = FIELD.with_borrow(|field| field.as_ref().map_or(1, |field| field.id + 1));
    let place = Place {
        x: 10.0,
        y: 40.0,
        width: 100.0,
        height: 20.0,
    };
    let field = Field {
        id,
        label: "What the probe is told".into(),
        text: text.into(),
        selected: Range { start: end, end },
        taken: 0,
        place,
        caret: Place {
            width: 1.0,
            ..place
        },
        lines,
        secret,
        corrected: !secret,
        mode: Mode::Text,
        enter: Enter::Send,
    };
    text::write(&field);
    FIELD.set(Some(field));
}

/// Does the edit on the field's own text, as every view must.
fn edits(field: &mut Field, edit: &Edit) {
    let mut units: Vec<u16> = field.text.encode_utf16().collect();
    let end = (edit.replaced.end as usize).min(units.len());
    let start = (edit.replaced.start as usize).min(end);
    units.splice(start..end, edit.text.encode_utf16());
    let most = units.len() as u32;
    field.text = String::from_utf16_lossy(&units);
    field.selected = Range {
        start: edit.selected.start.min(most),
        end: edit.selected.end.min(most),
    };
    field.taken = edit.count;
}

/// Sounds of `RATE` samples a second whose every sample says which one it is.
const RATE: u32 = 48_000;
fn ramp(from: u32, count: u32) -> Vec<f32> {
    (from..from + count)
        .map(|n| (n + 1) as f32 / 65_536.0)
        .collect()
}

/// Jobs for the task that `start` leaves running, and what wakes it. What is called with an answer at once,
/// as `take` is, has no task of its own that could wait for anything.
type Job = Pin<Box<dyn Future<Output = ()>>>;
thread_local! {
    static JOBS: RefCell<(Vec<Job>, Option<Waker>)> = const { RefCell::new((Vec::new(), None)) };
}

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

/// Begins a sound with its first tenth of a second, and leaves it open.
fn sounds() {
    let (mut samples, sound) = senses::wit_stream::new::<f32>();
    does(async move {
        let ended = speaker::play(RATE, 1, sound).await;
        host::say(&format!("sounded: {ended:?}"));
    });
    does(async move {
        samples.write_all(ramp(0, RATE / 10)).await;
        SOUND.set(Some(samples));
        host::say("a tenth is written");
    });
}

/// Writes the second tenth and ends the sound.
fn sounds_on() {
    let Some(mut samples) = SOUND.take() else {
        return;
    };
    does(async move {
        samples.write_all(ramp(RATE / 10, RATE / 10)).await;
    });
}

/// Hears so many samples, says what they were, and closes the microphone.
async fn hears(count: usize) -> Result<String, microphone::Trouble> {
    let mut sound = microphone::listen(RATE, false).await?;
    host::say("it hears");
    let mut all = Vec::new();
    while all.len() < count {
        let (status, some) = sound.read(Vec::with_capacity(4800)).await;
        all.extend(some);
        if status == wit_bindgen::StreamResult::Dropped {
            return Ok(format!("ended after {} samples", all.len()));
        }
    }
    let loud = all.iter().fold(0f32, |loud, one| loud.max(one.abs()));
    let ups = all.windows(2).filter(|two| two[0] < 0.0 && two[1] >= 0.0);
    let (ups, lost) = (ups.count(), microphone::lost());
    Ok(format!(
        "{} samples, {ups} times up through nought, at most {loud:.2}, {lost} lost",
        all.len()
    ))
}

impl senses::exports::bramble::text::typing::Guest for Probe {
    fn hear(id: u32, word: Word) {
        host::say(&format!("{word:?}"));
        FIELD.with_borrow_mut(|field| {
            let Some(field) = field.as_mut().filter(|field| field.id == id) else {
                return;
            };
            if let Word::Edit(edit) = &word {
                edits(field, edit);
                host::say(&format!("stands: {:?}", field.text));
            }
        });
        if matches!(word, Word::Left) {
            FIELD.with_borrow_mut(|field| field.take_if(|field| field.id == id));
        }
    }
}

impl Guest for Probe {
    async fn start(_: Setting) -> Result<(), String> {
        let mut lost = take_up(Brush::new().await?);
        // Runs on when `start` has answered, for as long as the view does.
        wit_bindgen::spawn_local(async move {
            loop {
                lost.await;
                match Brush::new().await {
                    Ok(brush) => lost = take_up(brush),
                    // No other device: the host ends a view that holds a lost one.
                    Err(_) => return,
                }
                host::say("another device");
            }
        });
        wit_bindgen::spawn_local(jobs());
        host::use_input(&Uses {
            keys: Keys::All,
            scroll: true,
        });
        Ok(())
    }

    fn change(setting: Setting) {
        host::say(&format!("{setting:?}"));
    }

    fn take(input: Input) {
        host::say(&format!("{input:?}"));
        let Input::Key(key) = input else { return };
        if key.press != Press::Down {
            return;
        }
        match key.place.as_str() {
            "KeyM" => MENU.set(true),
            "KeyK" => host::say(&format!("kept: {:?}", count())),
            "KeyO" => host::say(&format!("too much: {:?}", too_much())),
            "KeyL" => BRUSH.with_borrow(|brush| {
                if let Some(brush) = brush {
                    brush.device.destroy();
                }
            }),
            "KeyH" => loop {
                std::hint::spin_loop();
            },
            "KeyX" => unreachable!("asked to"),
            "KeyT" => writes("one ", false, false),
            "KeyG" => writes("", true, false),
            "KeyJ" => writes("", false, true),
            "KeyU" => FIELD.with_borrow_mut(|field| {
                if let Some(field) = field {
                    field.text = field.text.to_uppercase();
                    text::write(field);
                }
            }),
            "KeyE" => {
                text::leave();
                FIELD.set(None);
            }
            "KeyY" => FIELD.with_borrow(|field| {
                if let Some(field) = field {
                    text::copy(&field.text);
                }
            }),
            "KeyV" => text::paste(),
            "KeyS" => sounds(),
            "KeyZ" => sounds_on(),
            "KeyR" | "KeyQ" => does(async move {
                let half = RATE as usize / 2;
                let count = if key.place == "KeyR" {
                    half
                } else {
                    usize::MAX
                };
                let heard = hears(count).await;
                host::say(&format!("heard: {heard:?}"));
            }),
            "KeyP" => BRUSH.with_borrow(|brush| {
                if let Some(brush) = brush {
                    brush.binds_nothing();
                }
            }),
            _ => {}
        }
    }

    fn frame(_: u64, picture: gpu::GpuTexture) {
        BRUSH.with_borrow(|brush| {
            if let Some(brush) = brush {
                brush.paint(&picture);
            }
        });
    }

    fn back() -> bool {
        MENU.replace(false)
    }

    async fn close() {
        host::say("closed");
    }
}
