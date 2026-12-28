//! Draws a list of lines with round ends, all in one call: each is one instance of one quad.

use super::colour::{Colour, Tone};
use wgpu::VertexFormat::{Float32, Float32x4, Unorm8x4};

/// The bytes of one shape.
const SHAPE: u64 = 32;

/// Shapes in the order they are drawn, in the canvas's pixels.
#[derive(Debug, Default)]
pub(crate) struct Shapes(Vec<u8>);

impl Shapes {
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    /// A line lit from above.
    pub(crate) fn round(&mut self, from: (f32, f32), to: (f32, f32), radius: f32, tone: Tone) {
        for number in [from.0, from.1, to.0, to.1, radius] {
            self.0.extend_from_slice(&number.to_le_bytes());
        }
        let byte = |part: f32| (part.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        for Colour([red, green, blue]) in [tone.base, tone.light, tone.shade] {
            self.0
                .extend_from_slice(&[byte(red), byte(green), byte(blue), 255]);
        }
    }

    /// A line in one colour.
    pub(crate) fn flat(&mut self, from: (f32, f32), to: (f32, f32), radius: f32, colour: Colour) {
        self.round(from, to, radius, Tone::one(colour));
    }

    fn count(&self) -> u32 {
        u32::try_from(self.0.len() as u64 / SHAPE).unwrap_or(u32::MAX)
    }
}

/// What it takes to draw shapes on a device.
#[derive(Debug)]
pub(crate) struct Painter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    canvas: wgpu::Buffer,
    canvas_group: wgpu::BindGroup,
    shapes: wgpu::Buffer,
}

fn shape_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("shapes"),
        size,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl Painter {
    pub(crate) fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shapes"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shapes.wgsl").into()),
        });
        let attribute = |format, offset, shader_location| wgpu::VertexAttribute {
            format,
            offset,
            shader_location,
        };
        let attributes = [
            attribute(Float32x4, 0, 0),
            attribute(Float32, 16, 1),
            attribute(Unorm8x4, 20, 2),
            attribute(Unorm8x4, 24, 3),
            attribute(Unorm8x4, 28, 4),
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shapes"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: SHAPE,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &attributes,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let canvas = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("canvas"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let canvas_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("canvas"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: canvas.as_entire_binding(),
            }],
        });
        let shapes = shape_buffer(&device, SHAPE * 1024);
        Self {
            device,
            queue,
            pipeline,
            canvas,
            canvas_group,
            shapes,
        }
    }

    /// The canvas has this size, in pixels.
    pub(crate) fn resize(&self, width: f32, height: f32) {
        let mut bytes = [0; 16];
        bytes[..4].copy_from_slice(&width.to_le_bytes());
        bytes[4..8].copy_from_slice(&height.to_le_bytes());
        self.queue.write_buffer(&self.canvas, 0, &bytes);
    }

    /// Draws `shapes` on `texture`, over `ground`.
    pub(crate) fn paint(&mut self, texture: &wgpu::Texture, shapes: &Shapes, ground: Colour) {
        let needed = shapes.0.len() as u64;
        if needed > self.shapes.size() {
            self.shapes = shape_buffer(&self.device, needed * 2);
        }
        self.queue.write_buffer(&self.shapes, 0, &shapes.0);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let [r, g, b] = ground.0.map(f64::from);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.canvas_group, &[]);
        pass.set_vertex_buffer(0, self.shapes.slice(..needed));
        pass.draw(0..4, 0..shapes.count());
        drop(pass);
        self.queue.submit([encoder.finish()]);
    }
}
