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

use bindings::bramble::screen::host;
use bindings::bramble::screen::types::{Input, Keys, Press, Setting, Uses};
use bindings::exports::bramble::screen::view::Guest;
use bindings::wasi::webgpu::webgpu as gpu;
use std::cell::{Cell, RefCell};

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

/// Takes a new brush and tells the host its device; answers when that device is lost.
fn take_up(brush: Brush) -> impl Future<Output = ()> {
    let lost = brush.device.lost();
    host::draw_with(&brush.device);
    BRUSH.set(Some(brush));
    async move {
        lost.await;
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
            "KeyL" => BRUSH.with_borrow(|brush| {
                if let Some(brush) = brush {
                    brush.device.destroy();
                }
            }),
            "KeyH" => loop {
                std::hint::spin_loop();
            },
            "KeyX" => unreachable!("asked to"),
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
