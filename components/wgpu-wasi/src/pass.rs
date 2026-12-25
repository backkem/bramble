//! Command encoders, passes and bundles.

use crate::webgpu as w;
use crate::{absent, convert, resource as r};
use std::ops::Range;
use wgpu::custom as c;
use wgpu::wgt;

#[derive(Debug)]
pub(crate) struct CommandBuffer(pub(crate) w::GpuCommandBuffer);

impl c::CommandBufferInterface for CommandBuffer {}

#[derive(Debug)]
pub(crate) struct CommandEncoder(pub(crate) w::GpuCommandEncoder);

/// How an attachment is loaded: the operation, and the value it is cleared to.
fn load<V>(op: wgpu::LoadOp<V>, usual: V) -> (w::GpuLoadOp, Option<V>) {
    match op {
        wgpu::LoadOp::Clear(value) => (w::GpuLoadOp::Clear, Some(value)),
        wgpu::LoadOp::Load => (w::GpuLoadOp::Load, None),
        // WebGPU has no "whatever is there": clearing is the cheapest it has.
        wgpu::LoadOp::DontCare(_) => (w::GpuLoadOp::Clear, Some(usual)),
    }
}

fn store(op: wgpu::StoreOp) -> w::GpuStoreOp {
    match op {
        wgpu::StoreOp::Store => w::GpuStoreOp::Store,
        wgpu::StoreOp::Discard => w::GpuStoreOp::Discard,
    }
}

fn color(color: wgpu::Color) -> w::GpuColor {
    w::GpuColor {
        r: color.r,
        g: color.g,
        b: color.b,
        a: color.a,
    }
}

fn color_attachment<'a>(
    attachment: &wgpu::RenderPassColorAttachment<'a>,
) -> w::GpuRenderPassColorAttachment<'a> {
    let (load_op, clear) = load(attachment.ops.load, wgpu::Color::BLACK);
    w::GpuRenderPassColorAttachment {
        view: r::raw!(attachment.view, r::TextureView),
        depth_slice: attachment.depth_slice,
        resolve_target: attachment
            .resolve_target
            .map(|view| r::raw!(view, r::TextureView)),
        clear_value: clear.map(color),
        load_op,
        store_op: store(attachment.ops.store),
    }
}

fn depth_attachment<'a>(
    attachment: &wgpu::RenderPassDepthStencilAttachment<'a>,
) -> w::GpuRenderPassDepthStencilAttachment<'a> {
    let depth = attachment.depth_ops.map(|ops| (load(ops.load, 1.0), ops));
    let stencil = attachment.stencil_ops.map(|ops| (load(ops.load, 0), ops));
    w::GpuRenderPassDepthStencilAttachment {
        view: r::raw!(attachment.view, r::TextureView),
        depth_clear_value: depth.and_then(|((_, clear), _)| clear),
        depth_load_op: depth.map(|((load, _), _)| load),
        depth_store_op: depth.map(|(_, ops)| store(ops.store)),
        depth_read_only: Some(depth.is_none()),
        stencil_clear_value: stencil.and_then(|((_, clear), _)| clear),
        stencil_load_op: stencil.map(|((load, _), _)| load),
        stencil_store_op: stencil.map(|(_, ops)| store(ops.store)),
        stencil_read_only: Some(stencil.is_none()),
    }
}

impl c::CommandEncoderInterface for CommandEncoder {
    fn copy_buffer_to_buffer(
        &self,
        source: &c::DispatchBuffer,
        source_offset: u64,
        destination: &c::DispatchBuffer,
        destination_offset: u64,
        size: Option<u64>,
    ) {
        self.0.copy_buffer_to_buffer(
            r::raw!(source, r::Buffer),
            Some(source_offset),
            r::raw!(destination, r::Buffer),
            Some(destination_offset),
            size,
        );
    }

    fn copy_buffer_to_texture(
        &self,
        source: wgpu::TexelCopyBufferInfo<'_>,
        destination: wgpu::TexelCopyTextureInfo<'_>,
        size: wgpu::Extent3d,
    ) {
        self.0.copy_buffer_to_texture(
            &r::buffer_info(&source),
            &r::texture_info(&destination),
            convert::extent(size),
        );
    }

    fn copy_texture_to_buffer(
        &self,
        source: wgpu::TexelCopyTextureInfo<'_>,
        destination: wgpu::TexelCopyBufferInfo<'_>,
        size: wgpu::Extent3d,
    ) {
        self.0.copy_texture_to_buffer(
            &r::texture_info(&source),
            &r::buffer_info(&destination),
            convert::extent(size),
        );
    }

    fn copy_texture_to_texture(
        &self,
        source: wgpu::TexelCopyTextureInfo<'_>,
        destination: wgpu::TexelCopyTextureInfo<'_>,
        size: wgpu::Extent3d,
    ) {
        self.0.copy_texture_to_texture(
            &r::texture_info(&source),
            &r::texture_info(&destination),
            convert::extent(size),
        );
    }

    fn begin_compute_pass(&self, desc: &wgpu::ComputePassDescriptor<'_>) -> c::DispatchComputePass {
        let writes = desc.timestamp_writes.as_ref();
        let pass = self
            .0
            .begin_compute_pass(Some(&w::GpuComputePassDescriptor {
                timestamp_writes: writes.map(|writes| w::GpuComputePassTimestampWrites {
                    query_set: r::raw!(writes.query_set, r::QuerySet),
                    beginning_of_pass_write_index: writes.beginning_of_pass_write_index,
                    end_of_pass_write_index: writes.end_of_pass_write_index,
                }),
                label: convert::label(desc.label),
            }));
        c::DispatchComputePass::custom(ComputePass(pass))
    }

    fn begin_render_pass(&self, desc: &wgpu::RenderPassDescriptor<'_>) -> c::DispatchRenderPass {
        if desc.multiview_mask.is_some() {
            absent("multiview");
        }
        let attachments = desc.color_attachments.iter();
        let writes = desc.timestamp_writes.as_ref();
        let pass = self.0.begin_render_pass(&w::GpuRenderPassDescriptor {
            color_attachments: attachments
                .map(|attachment| attachment.as_ref().map(color_attachment))
                .collect(),
            depth_stencil_attachment: desc.depth_stencil_attachment.as_ref().map(depth_attachment),
            occlusion_query_set: desc
                .occlusion_query_set
                .map(|set| r::raw!(set, r::QuerySet)),
            timestamp_writes: writes.map(|writes| w::GpuRenderPassTimestampWrites {
                query_set: r::raw!(writes.query_set, r::QuerySet),
                beginning_of_pass_write_index: writes.beginning_of_pass_write_index,
                end_of_pass_write_index: writes.end_of_pass_write_index,
            }),
            max_draw_count: None,
            label: convert::label(desc.label),
        });
        c::DispatchRenderPass::custom(RenderPass(pass))
    }

    fn begin_ray_tracing_pass(
        &self,
        _: &wgpu::RayTracingPassDescriptor<'_>,
    ) -> c::DispatchRayTracingPass {
        absent("ray tracing")
    }

    fn finish(&mut self) -> c::DispatchCommandBuffer {
        c::DispatchCommandBuffer::custom(CommandBuffer(self.0.finish(None)))
    }

    fn clear_texture(&self, _: &c::DispatchTexture, _: &wgpu::ImageSubresourceRange) {
        absent("clearing of a texture outside a pass")
    }

    fn clear_buffer(&self, buffer: &c::DispatchBuffer, offset: u64, size: Option<u64>) {
        self.0
            .clear_buffer(r::raw!(buffer, r::Buffer), Some(offset), size);
    }

    fn insert_debug_marker(&self, label: &str) {
        self.0.insert_debug_marker(label);
    }

    fn push_debug_group(&self, label: &str) {
        self.0.push_debug_group(label);
    }

    fn pop_debug_group(&self) {
        self.0.pop_debug_group();
    }

    fn write_timestamp(&self, _: &c::DispatchQuerySet, _: u32) {
        absent("timestamps inside an encoder")
    }

    fn resolve_query_set(
        &self,
        set: &c::DispatchQuerySet,
        first: u32,
        count: u32,
        destination: &c::DispatchBuffer,
        offset: u64,
    ) {
        self.0.resolve_query_set(
            r::raw!(set, r::QuerySet),
            first,
            count,
            r::raw!(destination, r::Buffer),
            offset,
        );
    }

    fn mark_acceleration_structures_built<'a>(
        &self,
        _: &mut dyn Iterator<Item = &'a wgpu::Blas>,
        _: &mut dyn Iterator<Item = &'a wgpu::Tlas>,
    ) {
        absent("ray tracing")
    }

    fn build_acceleration_structures<'a>(
        &self,
        _: &mut dyn Iterator<Item = &'a wgpu::BlasBuildEntry<'a>>,
        _: &mut dyn Iterator<Item = &'a wgpu::Tlas>,
    ) {
        absent("ray tracing")
    }

    // The host follows what each resource is used for.
    fn transition_resources<'a>(
        &mut self,
        _: &mut dyn Iterator<Item = wgt::BufferTransition<&'a c::DispatchBuffer>>,
        _: &mut dyn Iterator<Item = wgt::TextureTransition<&'a c::DispatchTexture>>,
    ) {
    }
}

/// What a compute pass, a render pass and a bundle have alike.
macro_rules! binding_calls {
    () => {
        fn set_bind_group(
            &mut self,
            index: u32,
            group: Option<&c::DispatchBindGroup>,
            offsets: &[u32],
        ) {
            let group = group.map(|group| r::raw!(group, r::BindGroup));
            let offsets = (!offsets.is_empty()).then_some(offsets);
            if let Err(error) = self.0.set_bind_group(index, group, offsets, None, None) {
                panic!("a bind group not set: {}", error.message);
            }
        }

        fn set_immediates(&mut self, offset: u32, data: &[u8]) {
            self.0.set_immediates(offset, data, None, None);
        }

        fn insert_debug_marker(&mut self, label: &str) {
            self.0.insert_debug_marker(label);
        }

        fn push_debug_group(&mut self, label: &str) {
            self.0.push_debug_group(label);
        }

        fn pop_debug_group(&mut self) {
            self.0.pop_debug_group();
        }
    };
}

/// What a render pass and a bundle have alike.
macro_rules! drawing_calls {
    () => {
        fn set_pipeline(&mut self, pipeline: &c::DispatchRenderPipeline) {
            self.0.set_pipeline(r::raw!(pipeline, r::RenderPipeline));
        }

        fn set_index_buffer(
            &mut self,
            buffer: &c::DispatchBuffer,
            format: wgpu::IndexFormat,
            offset: u64,
            size: Option<u64>,
        ) {
            self.0.set_index_buffer(
                r::raw!(buffer, r::Buffer),
                convert::index_format(format),
                Some(offset),
                size,
            );
        }

        fn set_vertex_buffer(
            &mut self,
            slot: u32,
            buffer: Option<&c::DispatchBuffer>,
            offset: u64,
            size: Option<u64>,
        ) {
            let buffer = buffer.map(|buffer| &**r::raw!(buffer, r::Buffer));
            self.0.set_vertex_buffer(slot, buffer, Some(offset), size);
        }

        fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
            self.0.draw(
                vertices.end - vertices.start,
                Some(instances.end - instances.start),
                Some(vertices.start),
                Some(instances.start),
            );
        }

        fn draw_indexed(&mut self, indices: Range<u32>, base: i32, instances: Range<u32>) {
            self.0.draw_indexed(
                indices.end - indices.start,
                Some(instances.end - instances.start),
                Some(indices.start),
                Some(base),
                Some(instances.start),
            );
        }

        fn draw_indirect(&mut self, buffer: &c::DispatchBuffer, offset: u64) {
            self.0.draw_indirect(r::raw!(buffer, r::Buffer), offset);
        }

        fn draw_indexed_indirect(&mut self, buffer: &c::DispatchBuffer, offset: u64) {
            self.0
                .draw_indexed_indirect(r::raw!(buffer, r::Buffer), offset);
        }
    };
}

/// What neither pass has in WebGPU.
macro_rules! absent_queries {
    () => {
        fn write_timestamp(&mut self, _: &c::DispatchQuerySet, _: u32) {
            absent("timestamps inside a pass")
        }

        fn begin_pipeline_statistics_query(&mut self, _: &c::DispatchQuerySet, _: u32) {
            absent("pipeline statistics")
        }

        fn end_pipeline_statistics_query(&mut self) {
            absent("pipeline statistics")
        }
    };
}

#[derive(Debug)]
struct ComputePass(w::GpuComputePassEncoder);

impl Drop for ComputePass {
    fn drop(&mut self) {
        self.0.end();
    }
}

impl c::ComputePassInterface for ComputePass {
    binding_calls!();
    absent_queries!();

    fn set_pipeline(&mut self, pipeline: &c::DispatchComputePipeline) {
        self.0.set_pipeline(r::raw!(pipeline, r::ComputePipeline));
    }

    fn dispatch_workgroups(&mut self, x: u32, y: u32, z: u32) {
        self.0.dispatch_workgroups(x, Some(y), Some(z));
    }

    fn dispatch_workgroups_indirect(&mut self, buffer: &c::DispatchBuffer, offset: u64) {
        self.0
            .dispatch_workgroups_indirect(r::raw!(buffer, r::Buffer), offset);
    }

    fn transition_resources<'a>(
        &mut self,
        _: &mut dyn Iterator<Item = wgt::BufferTransition<&'a c::DispatchBuffer>>,
        _: &mut dyn Iterator<Item = wgt::TextureTransition<&'a c::DispatchTextureView>>,
    ) {
    }
}

#[derive(Debug)]
struct RenderPass(w::GpuRenderPassEncoder);

impl Drop for RenderPass {
    fn drop(&mut self) {
        self.0.end();
    }
}

impl c::RenderPassInterface for RenderPass {
    binding_calls!();
    drawing_calls!();
    absent_queries!();

    fn set_blend_constant(&mut self, value: wgpu::Color) {
        self.0.set_blend_constant(color(value));
    }

    fn set_scissor_rect(&mut self, x: u32, y: u32, width: u32, height: u32) {
        self.0.set_scissor_rect(x, y, width, height);
    }

    fn set_viewport(&mut self, x: f32, y: f32, width: f32, height: f32, min: f32, max: f32) {
        self.0.set_viewport(x, y, width, height, min, max);
    }

    fn set_stencil_reference(&mut self, reference: u32) {
        self.0.set_stencil_reference(reference);
    }

    fn draw_mesh_tasks(&mut self, _: u32, _: u32, _: u32) {
        absent("mesh shaders")
    }

    fn draw_mesh_tasks_indirect(&mut self, _: &c::DispatchBuffer, _: u64) {
        absent("mesh shaders")
    }

    fn multi_draw_indirect(&mut self, buffer: &c::DispatchBuffer, offset: u64, count: u32) {
        for index in 0..u64::from(count) {
            self.draw_indirect(buffer, offset + index * 16);
        }
    }

    fn multi_draw_indexed_indirect(&mut self, buffer: &c::DispatchBuffer, offset: u64, count: u32) {
        for index in 0..u64::from(count) {
            self.draw_indexed_indirect(buffer, offset + index * 20);
        }
    }

    fn multi_draw_indirect_count(
        &mut self,
        _: &c::DispatchBuffer,
        _: u64,
        _: &c::DispatchBuffer,
        _: u64,
        _: u32,
    ) {
        absent("counted draws")
    }

    fn multi_draw_mesh_tasks_indirect(&mut self, _: &c::DispatchBuffer, _: u64, _: u32) {
        absent("mesh shaders")
    }

    fn multi_draw_indexed_indirect_count(
        &mut self,
        _: &c::DispatchBuffer,
        _: u64,
        _: &c::DispatchBuffer,
        _: u64,
        _: u32,
    ) {
        absent("counted draws")
    }

    fn multi_draw_mesh_tasks_indirect_count(
        &mut self,
        _: &c::DispatchBuffer,
        _: u64,
        _: &c::DispatchBuffer,
        _: u64,
        _: u32,
    ) {
        absent("mesh shaders")
    }

    fn begin_occlusion_query(&mut self, index: u32) {
        self.0.begin_occlusion_query(index);
    }

    fn end_occlusion_query(&mut self) {
        self.0.end_occlusion_query();
    }

    fn execute_bundles(&mut self, bundles: &mut dyn Iterator<Item = &c::DispatchRenderBundle>) {
        let bundles: Vec<_> = bundles
            .map(|bundle| r::raw!(bundle, RenderBundle))
            .collect();
        self.0.execute_bundles(&bundles);
    }
}

#[derive(Debug)]
pub(crate) struct RenderBundle(pub(crate) w::GpuRenderBundle);

impl c::RenderBundleInterface for RenderBundle {}

#[derive(Debug)]
pub(crate) struct RenderBundleEncoder(pub(crate) w::GpuRenderBundleEncoder);

impl c::RenderBundleEncoderInterface for RenderBundleEncoder {
    binding_calls!();
    drawing_calls!();

    fn finish(self, desc: &wgpu::RenderBundleDescriptor<'_>) -> c::DispatchRenderBundle {
        let desc = w::GpuRenderBundleDescriptor {
            label: convert::label(desc.label),
        };
        c::DispatchRenderBundle::custom(RenderBundle(self.0.finish(Some(&desc))))
    }

    fn finish_boxed(
        self: Box<Self>,
        desc: &wgpu::RenderBundleDescriptor<'_>,
    ) -> c::DispatchRenderBundle {
        (*self).finish(desc)
    }
}
