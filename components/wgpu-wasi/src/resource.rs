//! What a device makes: buffers, textures and what binds them.

use crate::webgpu as w;
use crate::{absent, convert};
use std::cell::Cell;
use std::ops::Range;
use std::pin::Pin;
use std::rc::Rc;
use wgpu::custom as c;

/// The host's handle under a `wgpu` object of this crate's.
macro_rules! raw {
    ($object:expr, $type:ty) => {
        &$object
            .as_custom::<$type>()
            .expect("an object of another backend's device")
            .0
    };
}
pub(crate) use raw;

/// The objects that are a handle and no more.
macro_rules! handles {
    ($($name:ident($raw:ident): $trait:ident;)*) => {$(
        #[derive(Debug)]
        pub(crate) struct $name(pub(crate) w::$raw);
        impl c::$trait for $name {}
    )*};
}

handles! {
    BindGroupLayout(GpuBindGroupLayout): BindGroupLayoutInterface;
    BindGroup(GpuBindGroup): BindGroupInterface;
    PipelineLayout(GpuPipelineLayout): PipelineLayoutInterface;
    TextureView(GpuTextureView): TextureViewInterface;
    Sampler(GpuSampler): SamplerInterface;
}

#[derive(Debug)]
pub(crate) struct ShaderModule(pub(crate) Rc<w::GpuShaderModule>);

impl c::ShaderModuleInterface for ShaderModule {
    fn get_compilation_info(&self) -> Pin<Box<dyn c::ShaderCompilationInfoFuture>> {
        let module = Rc::clone(&self.0);
        Box::pin(async move {
            let messages = module.get_compilation_info().await.messages();
            let small = |number: u64| u32::try_from(number).unwrap_or(u32::MAX);
            let messages = messages.iter().map(|message| wgpu::CompilationMessage {
                message: message.message(),
                message_type: match message.type_() {
                    w::GpuCompilationMessageType::Error => wgpu::CompilationMessageType::Error,
                    w::GpuCompilationMessageType::Warning => wgpu::CompilationMessageType::Warning,
                    w::GpuCompilationMessageType::Info => wgpu::CompilationMessageType::Info,
                },
                // WebGPU counts UTF-16 units, `wgpu` bytes: the same for a shader in ASCII.
                location: (message.line_num() != 0).then(|| wgpu::SourceLocation {
                    line_number: small(message.line_num()),
                    line_position: small(message.line_pos()),
                    offset: small(message.offset()),
                    length: small(message.length()),
                }),
            });
            wgpu::CompilationInfo {
                messages: messages.collect(),
            }
        })
    }
}

#[derive(Debug)]
pub(crate) struct RenderPipeline(pub(crate) w::GpuRenderPipeline);

impl c::RenderPipelineInterface for RenderPipeline {
    fn get_bind_group_layout(&self, index: u32) -> c::DispatchBindGroupLayout {
        c::DispatchBindGroupLayout::custom(BindGroupLayout(self.0.get_bind_group_layout(index)))
    }
}

#[derive(Debug)]
pub(crate) struct ComputePipeline(pub(crate) w::GpuComputePipeline);

impl c::ComputePipelineInterface for ComputePipeline {
    fn get_bind_group_layout(&self, index: u32) -> c::DispatchBindGroupLayout {
        c::DispatchBindGroupLayout::custom(BindGroupLayout(self.0.get_bind_group_layout(index)))
    }

    fn get_subgroup_size(&self) -> Option<u32> {
        None
    }
}

#[derive(Debug)]
pub(crate) struct QuerySet(pub(crate) w::GpuQuerySet);

impl c::QuerySetInterface for QuerySet {
    fn destroy(&self) {
        self.0.destroy();
    }

    fn ty(&self) -> wgpu::QueryType {
        match self.0.type_() {
            w::GpuQueryType::Occlusion => wgpu::QueryType::Occlusion,
            w::GpuQueryType::Timestamp => wgpu::QueryType::Timestamp,
        }
    }

    fn count(&self) -> u32 {
        self.0.count()
    }
}

#[derive(Debug)]
pub(crate) struct Texture(pub(crate) w::GpuTexture);

impl c::TextureInterface for Texture {
    fn create_view(&self, desc: &wgpu::TextureViewDescriptor<'_>) -> c::DispatchTextureView {
        if desc.swizzle != wgpu::TextureComponentSwizzle::default() {
            absent("swizzle this crate passes on");
        }
        // Most views are of the whole texture, which is what no description means.
        let whole = wgpu::TextureViewDescriptor {
            label: desc.label,
            ..Default::default()
        };
        let desc = (*desc != whole || desc.label.is_some()).then(|| w::GpuTextureViewDescriptor {
            format: desc.format.map(convert::texture_format),
            dimension: desc.dimension.map(convert::view_dimension),
            usage: desc.usage.map(convert::texture_usage),
            aspect: Some(convert::aspect(desc.aspect)),
            base_mip_level: Some(desc.base_mip_level),
            mip_level_count: desc.mip_level_count,
            base_array_layer: Some(desc.base_array_layer),
            array_layer_count: desc.array_layer_count,
            swizzle: None,
            label: convert::label(desc.label),
        });
        c::DispatchTextureView::custom(TextureView(self.0.create_view(desc.as_ref())))
    }

    fn destroy(&self) {
        self.0.destroy();
    }

    fn size(&self) -> wgpu::Extent3d {
        wgpu::Extent3d {
            width: self.0.width(),
            height: self.0.height(),
            depth_or_array_layers: self.0.depth_or_array_layers(),
        }
    }

    fn mip_level_count(&self) -> u32 {
        self.0.mip_level_count()
    }

    fn sample_count(&self) -> u32 {
        self.0.sample_count()
    }

    fn dimension(&self) -> wgpu::TextureDimension {
        convert::from_dimension(self.0.dimension())
    }

    fn format(&self) -> wgpu::TextureFormat {
        convert::from_texture_format(self.0.format())
    }

    fn usage(&self) -> wgpu::TextureUsages {
        convert::from_texture_usage(self.0.usage())
    }

    fn texture_binding_view_dimension(&self) -> Option<wgpu::TextureViewDimension> {
        self.0
            .texture_binding_view_dimension()
            .map(convert::from_view_dimension)
    }
}

pub(crate) fn texture_info<'a>(
    info: &wgpu::TexelCopyTextureInfo<'a>,
) -> w::GpuTexelCopyTextureInfo<'a> {
    w::GpuTexelCopyTextureInfo {
        texture: raw!(info.texture, Texture),
        mip_level: Some(info.mip_level),
        origin: Some(w::GpuOrigin3D {
            x: Some(info.origin.x),
            y: Some(info.origin.y),
            z: Some(info.origin.z),
        }),
        aspect: Some(convert::aspect(info.aspect)),
    }
}

pub(crate) fn buffer_info<'a>(
    info: &wgpu::TexelCopyBufferInfo<'a>,
) -> w::GpuTexelCopyBufferInfo<'a> {
    w::GpuTexelCopyBufferInfo {
        buffer: raw!(info.buffer, Buffer),
        offset: Some(info.layout.offset),
        bytes_per_row: info.layout.bytes_per_row,
        rows_per_image: info.layout.rows_per_image,
    }
}

/// A buffer with its size and its usage: `wgpu` asks for the size with every slice, and kept here it
/// costs no call to the host.
#[derive(Debug)]
pub(crate) struct Buffer(
    pub(crate) Rc<w::GpuBuffer>,
    pub(crate) u64,
    pub(crate) wgpu::BufferUsages,
);

impl c::BufferInterface for Buffer {
    fn map_async(&self, mode: wgpu::MapMode, range: Range<u64>, callback: c::BufferMapCallback) {
        let buffer = Rc::clone(&self.0);
        let mode = match mode {
            wgpu::MapMode::Read => w::GpuMapMode::READ,
            wgpu::MapMode::Write => w::GpuMapMode::WRITE,
        };
        wit_bindgen::spawn_local(async move {
            let size = range.end.saturating_sub(range.start);
            let mapped = buffer.map_async(mode, Some(range.start), Some(size)).await;
            callback(mapped.map_err(|_| wgpu::BufferAsyncError));
        });
    }

    fn get_mapped_range(
        &self,
        range: Range<u64>,
    ) -> Result<c::DispatchBufferMappedRange, wgpu::MapRangeError> {
        let size = range.end.saturating_sub(range.start);
        let read = self
            .0
            .get_mapped_range_get_with_copy(Some(range.start), Some(size));
        match read {
            Ok(bytes) => Ok(c::DispatchBufferMappedRange::custom(Mapped {
                buffer: Rc::clone(&self.0),
                start: range.start,
                bytes,
                written: Cell::new(false),
            })),
            // `wgpu`'s own error has no way to be made outside it.
            Err(error) => panic!("no mapped range: {}", error.message),
        }
    }

    fn unmap(&self) {
        if let Err(error) = self.0.unmap() {
            panic!("a buffer not unmapped: {}", error.message);
        }
    }

    fn destroy(&self) {
        self.0.destroy();
    }

    fn size(&self) -> u64 {
        self.1
    }

    fn usage(&self) -> wgpu::BufferUsages {
        self.2
    }
}

/// A copy of a mapped range, given back to the host when it is dropped if it was written.
#[derive(Debug)]
struct Mapped {
    buffer: Rc<w::GpuBuffer>,
    start: u64,
    bytes: Vec<u8>,
    written: Cell<bool>,
}

#[allow(
    unsafe_code,
    reason = "wgpu's trait declares it; nothing unsafe is done"
)]
impl c::BufferMappedRangeInterface for Mapped {
    unsafe fn read_slice(&self) -> &[u8] {
        &self.bytes
    }

    unsafe fn write_slice(&mut self) -> wgpu::WriteOnly<'_, [u8]> {
        self.written.set(true);
        wgpu::WriteOnly::from_mut(&mut self.bytes)
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        if self.written.get() {
            let size = self.bytes.len() as u64;
            let written = self.buffer.get_mapped_range_set_with_copy(
                &self.bytes,
                Some(self.start),
                Some(size),
            );
            if let Err(error) = written {
                panic!("a mapped range not written: {}", error.message);
            }
        }
    }
}

/// What a queue is about to write.
#[derive(Debug)]
pub(crate) struct Staging(pub(crate) Vec<u8>);

#[allow(
    unsafe_code,
    reason = "wgpu's trait declares it; nothing unsafe is done"
)]
impl c::QueueWriteBufferInterface for Staging {
    fn len(&self) -> usize {
        self.0.len()
    }

    unsafe fn write_slice(&mut self) -> wgpu::WriteOnly<'_, [u8]> {
        wgpu::WriteOnly::from_mut(&mut self.0)
    }
}
