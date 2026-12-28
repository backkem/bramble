//! The GPU: what a [`Board`] tells it, and the one draw. Nothing else in this crate knows `wasi:webgpu`.

use super::bindings::bramble::screen::host;
use super::bindings::wasi::webgpu::webgpu as w;
use super::measure;
use super::plate::Plate;
use crate::{Glass, SETTING, SLOTS, TILES};
use bramble_glyphs::Pen;
use bramble_vt::Styles;
use wit_bindgen::rt::async_support::FutureReader;

/// A device and the pipeline, for as long as the device lasts.
pub(super) struct Gpu {
    device: w::GpuDevice,
    queue: w::GpuQueue,
    pipeline: w::GpuRenderPipeline,
    lost: Option<FutureReader<w::GpuDeviceLostInfo>>,
}

/// What a terminal of one size, in letters of one size, needs of it.
pub(super) struct Held {
    queue: w::GpuQueue,
    setting: w::GpuBuffer,
    cells: w::GpuBuffer,
    looks: w::GpuBuffer,
    slots: w::GpuBuffer,
    pictures: w::GpuTexture,
    group: w::GpuBindGroup,
    /// A tile's size.
    tile: (u32, u32),
}

impl Gpu {
    pub(super) async fn open() -> Result<Self, String> {
        let gpu = w::get_gpu();
        let adapter = gpu.request_adapter(None).await;
        let adapter = adapter.ok_or("This host has no GPU for a view.")?;
        let device = adapter.request_device(None).await;
        let device = device.map_err(|e| format!("The GPU gave no device: {}.", e.message))?;
        host::draw_with(&device);
        device.push_error_scope(w::GpuErrorFilter::Validation);
        let shader = device.create_shader_module(&w::GpuShaderModuleDescriptor {
            code: include_str!("paint.wgsl").to_owned(),
            compilation_hints: None,
            label: None,
        });
        let pipeline = device.create_render_pipeline(w::GpuRenderPipelineDescriptor {
            vertex: w::GpuVertexState {
                buffers: None,
                module: &shader,
                entry_point: Some("whole".to_owned()),
                constants: None,
            },
            primitive: None,
            depth_stencil: None,
            multisample: None,
            fragment: Some(w::GpuFragmentState {
                targets: vec![Some(w::GpuColorTargetState {
                    format: gpu.get_preferred_canvas_format(),
                    blend: None,
                    write_mask: None,
                })],
                module: &shader,
                entry_point: Some("paint".to_owned()),
                constants: None,
            }),
            layout: w::GpuLayoutMode::Auto,
            label: None,
        });
        if let Ok(Some(error)) = device.pop_error_scope().await {
            return Err(format!("The GPU refused the terminal: {}", error.message()));
        }
        Ok(Self {
            queue: device.queue(),
            lost: Some(device.lost()),
            pipeline,
            device,
        })
    }

    /// What becomes ready when the device is lost.
    pub(super) fn lost(&mut self) -> Option<FutureReader<w::GpuDeviceLostInfo>> {
        self.lost.take()
    }

    /// Room for a terminal of so many cells in all, and for so many tiles.
    pub(super) fn hold(&self, cells: usize, pen: &Pen, tiles: u16) -> Held {
        use w::GpuBufferUsage as U;
        let buffer = |size: usize, usage| {
            self.device.create_buffer(&w::GpuBufferDescriptor {
                size: size as u64,
                usage: usage | U::COPY_DST,
                mapped_at_creation: None,
                label: None,
            })
        };
        let setting = buffer(SETTING, U::UNIFORM);
        let cells = buffer(4 * cells, U::STORAGE);
        let looks = buffer(16 * usize::from(Styles::MOST), U::STORAGE);
        let slots = buffer(2 * SLOTS, U::STORAGE);
        let tile = (u32::from(pen.width()), u32::from(pen.height()));
        let pictures = self.device.create_texture(&w::GpuTextureDescriptor {
            size: w::GpuExtent3D {
                width: tile.0 * u32::from(TILES),
                height: Some(tile.1 * u32::from(tiles.div_ceil(TILES))),
                depth_or_array_layers: Some(1),
            },
            mip_level_count: None,
            sample_count: None,
            dimension: None,
            format: w::GpuTextureFormat::R8unorm,
            usage: w::GpuTextureUsage::TEXTURE_BINDING | w::GpuTextureUsage::COPY_DST,
            view_formats: None,
            texture_binding_view_dimension: None,
            label: None,
        });
        let view = pictures.create_view(None);
        let bound = |buffer| {
            w::GpuBindingResource::GpuBufferBinding(w::GpuBufferBinding {
                buffer,
                offset: None,
                size: None,
            })
        };
        let resources = [
            bound(&setting),
            bound(&cells),
            bound(&looks),
            bound(&slots),
            w::GpuBindingResource::GpuTextureView(&view),
        ];
        let entries = (0..).zip(resources);
        let group = self.device.create_bind_group(&w::GpuBindGroupDescriptor {
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: entries
                .map(|(binding, resource)| w::GpuBindGroupEntry { binding, resource })
                .collect(),
            label: None,
        });
        Held {
            queue: self.device.queue(),
            setting,
            cells,
            looks,
            slots,
            pictures,
            group,
            tile,
        }
    }

    /// Its queue, to be asked when it has done what it was given.
    #[cfg(feature = "paces")]
    pub(super) fn queue(&self) -> w::GpuQueue {
        self.device.queue()
    }

    /// Draws what `held` holds, and what lies over it.
    pub(super) fn draw(&self, held: &Held, over: [Option<&Plate>; 2], picture: &w::GpuTexture) {
        let view = picture.create_view(None);
        let encoder = self.device.create_command_encoder(None);
        let pass = encoder.begin_render_pass(&w::GpuRenderPassDescriptor {
            color_attachments: vec![Some(w::GpuRenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                clear_value: None,
                // All of it is drawn over.
                load_op: w::GpuLoadOp::Clear,
                store_op: w::GpuStoreOp::Store,
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
            max_draw_count: None,
            label: None,
        });
        pass.set_pipeline(&self.pipeline);
        // Fails for offsets alone, and there are none.
        let _ = pass.set_bind_group(0, Some(&held.group), None, None, None);
        pass.draw(3, None, None, None);
        for plate in over.into_iter().flatten() {
            let [left, top, width, height] = plate.part;
            pass.set_scissor_rect(left, top, width, height);
            let _ = pass.set_bind_group(0, Some(&plate.held.group), None, None, None);
            pass.draw(3, None, None, None);
            measure::out(3, 0);
        }
        pass.end();
        self.queue.submit(&[&encoder.finish(None)]);
        // Nine calls, and four that let go of what they gave.
        measure::out(13, 0);
    }
}

impl Held {
    fn write(&self, buffer: &w::GpuBuffer, at: usize, bytes: &[u8]) {
        // Fails where it is no place in the buffer, which these all are.
        let _ = self
            .queue
            .write_buffer_with_copy(buffer, at as u64, bytes, None, None);
        measure::out(1, bytes.len());
    }
}

impl Glass for Held {
    fn cells(&mut self, at: usize, cells: &[u8]) {
        self.write(&self.cells, 4 * at, cells);
    }

    fn looks(&mut self, at: u16, looks: &[u8]) {
        self.write(&self.looks, 16 * usize::from(at), looks);
    }

    fn slots(&mut self, at: usize, tiles: [u8; 4]) {
        self.write(&self.slots, 2 * at, &tiles);
    }

    fn tile(&mut self, tile: u16, coverage: &[u8]) {
        let (width, height) = self.tile;
        let (tile, tiles) = (u32::from(tile), u32::from(TILES));
        self.queue.write_texture_with_copy(
            &w::GpuTexelCopyTextureInfo {
                texture: &self.pictures,
                mip_level: None,
                origin: Some(w::GpuOrigin3D {
                    x: Some(tile % tiles * width),
                    y: Some(tile / tiles * height),
                    z: None,
                }),
                aspect: None,
            },
            coverage,
            w::GpuTexelCopyBufferLayout {
                offset: None,
                bytes_per_row: Some(width),
                rows_per_image: Some(height),
            },
            w::GpuExtent3D {
                width,
                height: Some(height),
                depth_or_array_layers: Some(1),
            },
        );
        measure::out(1, coverage.len());
    }

    fn setting(&mut self, setting: &[u8; SETTING]) {
        self.write(&self.setting, 0, setting);
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // At once, not when a browser finds the time: they are large.
        for buffer in [&self.setting, &self.cells, &self.looks, &self.slots] {
            buffer.destroy();
        }
        self.pictures.destroy();
    }
}
