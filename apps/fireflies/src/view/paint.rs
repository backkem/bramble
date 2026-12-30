//! What draws: the landscape once for each size, and each picture as that and the lights over it.

use super::landscape::{CORNER, HORIZON, Landscape, MOON};
use crate::{Canvas, LIGHTS, Meadow, Tint};
use wgpu::VertexFormat::{Float32, Float32x2, Float32x4, Unorm8x4};

/// The bytes of one light, and of the scene.
const LIGHT: usize = 32;
const SCENE: usize = 32;
/// Beside the lights, the faint light around what draws them.
const LURES: usize = 11;
/// The tint of that, after those of the lights.
const LURE_TINT: f32 = 4.0;
/// How smooth the landscape's edges are: samples for each of its pixels.
const SAMPLES: u32 = 4;

/// The landscape at one size, and what a picture is drawn from.
#[derive(Debug)]
struct Ground {
    canvas: Canvas,
    group: wgpu::BindGroup,
}

/// What it takes to draw on a device.
#[derive(Debug)]
pub(crate) struct Painter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    /// The landscape's: what stands on land, and the water.
    land: wgpu::RenderPipeline,
    water: wgpu::RenderPipeline,
    /// The picture's.
    ground: wgpu::RenderPipeline,
    lights: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    scene: wgpu::Buffer,
    light: wgpu::Buffer,
    /// The lights as they go to the GPU, kept so that a picture takes no memory anew.
    bytes: Vec<u8>,
    drawn: Option<Ground>,
}

/// One pipeline, all but what differs.
struct Kind<'a> {
    module: &'a wgpu::ShaderModule,
    names: [&'a str; 2],
    layout: Option<&'a wgpu::PipelineLayout>,
    corners: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    blend: Option<wgpu::BlendState>,
    samples: u32,
}

fn pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    kind: &Kind<'_>,
) -> wgpu::RenderPipeline {
    let [vertex, fragment] = kind.names;
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(vertex),
        layout: kind.layout,
        vertex: wgpu::VertexState {
            module: kind.module,
            entry_point: Some(vertex),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: kind.corners,
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState {
            count: kind.samples,
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: kind.module,
            entry_point: Some(fragment),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: kind.blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// How a colour goes over what is there: `of_it` of itself, and `of_that` of what is there.
const fn over(of_it: wgpu::BlendFactor, of_that: wgpu::BlendFactor) -> wgpu::BlendComponent {
    wgpu::BlendComponent {
        src_factor: of_it,
        dst_factor: of_that,
        operation: wgpu::BlendOperation::Add,
    }
}

fn shader(device: &wgpu::Device, label: &str, text: &'static str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(text.into()),
    })
}

fn buffer(
    device: &wgpu::Device,
    label: &str,
    size: usize,
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn attribute(
    format: wgpu::VertexFormat,
    offset: u64,
    shader_location: u32,
) -> wgpu::VertexAttribute {
    wgpu::VertexAttribute {
        format,
        offset,
        shader_location,
    }
}

impl Painter {
    pub(crate) fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        use wgpu::BlendFactor::{One, OneMinusSrc, OneMinusSrcAlpha, Zero};
        let landscape = shader(&device, "landscape", include_str!("landscape.wgsl"));
        let corner = [
            attribute(Float32x2, 0, 0),
            attribute(Float32x2, 8, 1),
            attribute(Float32, 16, 2),
            attribute(Unorm8x4, 20, 3),
        ];
        let corners = [Some(wgpu::VertexBufferLayout {
            array_stride: CORNER as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &corner,
        })];
        let color = over(One, OneMinusSrcAlpha);
        // The landscape's alpha says where there is land: water takes it away, and what is before it brings it.
        let [land, water] = [color, over(Zero, OneMinusSrcAlpha)].map(|alpha| {
            let kind = Kind {
                module: &landscape,
                names: ["vertex", "fragment"],
                layout: None,
                corners: &corners,
                blend: Some(wgpu::BlendState { color, alpha }),
                samples: SAMPLES,
            };
            pipeline(&device, format, &kind)
        });

        let picture = shader(&device, "scene", include_str!("scene.wgsl"));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let both = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let ground = Kind {
            module: &picture,
            names: ["ground", "ground_colour"],
            layout: Some(&both),
            corners: &[],
            blend: None,
            samples: 1,
        };
        let light = [attribute(Float32x4, 0, 0), attribute(Float32x4, 16, 1)];
        let lights = Kind {
            names: ["light", "light_colour"],
            corners: &[Some(wgpu::VertexBufferLayout {
                array_stride: LIGHT as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &light,
            })],
            // Light on light grows brighter, and never flat white all at once.
            blend: Some(wgpu::BlendState {
                color: over(One, OneMinusSrc),
                alpha: over(Zero, One),
            }),
            ..ground
        };
        let all = LIGHT * (LIGHTS + LURES);
        Self {
            land,
            water,
            ground: pipeline(&device, format, &ground),
            lights: pipeline(&device, format, &lights),
            layout,
            scene: buffer(&device, "scene", SCENE, wgpu::BufferUsages::UNIFORM),
            light: buffer(&device, "lights", all, wgpu::BufferUsages::VERTEX),
            bytes: Vec::with_capacity(all),
            drawn: None,
            device,
            queue,
            format,
        }
    }

    fn texture(&self, canvas: Canvas, samples: u32, more: wgpu::TextureUsages) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("landscape"),
            size: wgpu::Extent3d {
                width: canvas.width as u32,
                height: canvas.height as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | more,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }

    /// Draws the landscape for this size.
    fn landscape(&self, canvas: Canvas) -> Ground {
        let landscape = Landscape::new(canvas);
        let corners = buffer(
            &self.device,
            "landscape",
            landscape.corners.len(),
            wgpu::BufferUsages::VERTEX,
        );
        self.queue.write_buffer(&corners, 0, &landscape.corners);
        let usual = wgpu::TextureViewDescriptor::default();
        let land = self.texture(canvas, 1, wgpu::TextureUsages::TEXTURE_BINDING);
        let land = land.create_view(&usual);
        let samples = self.texture(canvas, SAMPLES, wgpu::TextureUsages::empty());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("landscape"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &samples.create_view(&usual),
                depth_slice: None,
                resolve_target: Some(&land),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            ..Default::default()
        });
        pass.set_vertex_buffer(0, corners.slice(..));
        pass.set_pipeline(&self.land);
        pass.draw(0..landscape.lake, 0..1);
        pass.set_pipeline(&self.water);
        pass.draw(landscape.lake..landscape.shore, 0..1);
        pass.set_pipeline(&self.land);
        pass.draw(landscape.shore..landscape.all, 0..1);
        drop(pass);
        self.queue.submit([encoder.finish()]);
        samples.destroy();
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.scene.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&land),
                },
            ],
        });
        Ground { canvas, group }
    }

    /// The lights as the shader takes them. How many.
    fn gather(&mut self, meadow: &Meadow) -> u32 {
        self.bytes.clear();
        let mut push = |numbers: [f32; 8]| {
            for number in numbers {
                self.bytes.extend_from_slice(&number.to_le_bytes());
            }
        };
        let unit = meadow.canvas().unit();
        for (at, pull) in meadow.lures().take(LURES) {
            let [x, y] = [at.x, at.y];
            push([x, y, x, y, 0.27 * unit, 0.42 * pull, 0.5, LURE_TINT]);
        }
        for light in meadow.lights() {
            // A fast one leaves a short trail.
            let was = light.at + light.speed * -0.02;
            let tint = match light.tint {
                Tint::Gold => 0.0,
                Tint::Amber => 1.0,
                Tint::Blue => 2.0,
                Tint::Pink => 3.0,
            };
            push([
                light.at.x,
                light.at.y,
                was.x,
                was.y,
                light.reach,
                light.bright,
                light.near,
                tint,
            ]);
        }
        u32::try_from(self.bytes.len() / LIGHT).unwrap_or(u32::MAX)
    }

    /// Draws the meadow as it is on `texture`.
    pub(crate) fn paint(&mut self, texture: &wgpu::Texture, meadow: &Meadow) {
        let canvas = meadow.canvas();
        let ground = match self.drawn.take() {
            Some(ground) if ground.canvas == canvas => ground,
            _ => self.landscape(canvas),
        };
        let count = self.gather(meadow);
        self.queue.write_buffer(&self.light, 0, &self.bytes);
        let mut scene = [0; SCENE];
        let numbers = [
            canvas.width,
            canvas.height,
            HORIZON * canvas.height,
            canvas.unit(),
            meadow.time(),
            MOON.x * canvas.width,
        ];
        for (into, number) in scene.as_chunks_mut::<4>().0.iter_mut().zip(numbers) {
            *into = number.to_le_bytes();
        }
        self.queue.write_buffer(&self.scene, 0, &scene);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("picture"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_bind_group(0, &ground.group, &[]);
        pass.set_pipeline(&self.ground);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(&self.lights);
        pass.set_vertex_buffer(0, self.light.slice(..));
        pass.draw(0..12, 0..count);
        drop(pass);
        self.queue.submit([encoder.finish()]);
        self.drawn = Some(ground);
    }
}
