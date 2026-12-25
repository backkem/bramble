//! The instance, the adapter, the device and its queue.

use crate::webgpu as w;
use crate::{absent, convert, pass, resource as r};
use std::cell::Cell;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use wgpu::custom as c;
use wgpu::wgt;

#[derive(Debug)]
pub(crate) struct Instance(Rc<w::Gpu>);

impl Instance {
    pub(crate) fn new() -> Self {
        Self(Rc::new(w::get_gpu()))
    }
}

#[allow(
    unsafe_code,
    reason = "wgpu's trait declares it; nothing unsafe is done"
)]
impl c::InstanceInterface for Instance {
    fn new(_: wgpu::InstanceDescriptor) -> Self {
        Self::new()
    }

    unsafe fn create_surface(
        &self,
        _: wgpu::SurfaceTargetUnsafe,
    ) -> Result<c::DispatchSurface, wgpu::CreateSurfaceError> {
        absent("surface; draw on the texture yours hands out, by `wgpu_wasi::texture`")
    }

    fn request_adapter(
        &self,
        options: &wgpu::RequestAdapterOptions<'_, '_>,
    ) -> Pin<Box<dyn c::RequestAdapterFuture>> {
        let gpu = Rc::clone(&self.0);
        let options = w::GpuRequestAdapterOptions {
            feature_level: None,
            power_preference: match options.power_preference {
                wgt::PowerPreference::LowPower => Some(w::GpuPowerPreference::LowPower),
                wgt::PowerPreference::HighPerformance => {
                    Some(w::GpuPowerPreference::HighPerformance)
                }
                _ => None,
            },
            force_fallback_adapter: Some(options.force_fallback_adapter),
            xr_compatible: None,
        };
        Box::pin(async move {
            match gpu.request_adapter(Some(options)).await {
                Some(adapter) => Ok(c::DispatchAdapter::custom(Adapter(Rc::new(adapter)))),
                None => Err(wgpu::RequestAdapterError::NotFound {
                    active_backends: wgt::Backends::BROWSER_WEBGPU,
                    requested_backends: wgt::Backends::BROWSER_WEBGPU,
                    supported_backends: wgt::Backends::BROWSER_WEBGPU,
                    no_fallback_backends: wgt::Backends::empty(),
                    no_adapter_backends: wgt::Backends::BROWSER_WEBGPU,
                    incompatible_surface_backends: wgt::Backends::empty(),
                }),
            }
        })
    }

    fn wgsl_language_features(&self) -> wgpu::WgslLanguageFeatures {
        use wgpu::WgslLanguageFeatures as F;
        let known = [
            (
                "readonly_and_readwrite_storage_textures",
                F::ReadOnlyAndReadWriteStorageTextures,
            ),
            (
                "packed_4x8_integer_dot_product",
                F::Packed4x8IntegerDotProduct,
            ),
            (
                "unrestricted_pointer_parameters",
                F::UnrestrictedPointerParameters,
            ),
            ("pointer_composite_access", F::PointerCompositeAccess),
            ("immediate_address_space", F::ImmediateAddressSpace),
            ("texture_and_sampler_let", F::TextureAndSamplerLet),
        ];
        let has = self.0.wgsl_language_features();
        let has = known.into_iter().filter(|(name, _)| has.has(name));
        has.fold(F::empty(), |all, (_, feature)| all | feature)
    }

    fn poll_all_devices(&self, _: bool) -> bool {
        true
    }

    fn enumerate_adapters(&self, _: wgpu::Backends) -> Pin<Box<dyn c::EnumerateAdapterFuture>> {
        let adapter = self.request_adapter(&wgpu::RequestAdapterOptions::default());
        Box::pin(async move { adapter.await.into_iter().collect() })
    }
}

#[derive(Debug)]
struct Adapter(Rc<w::GpuAdapter>);

impl c::AdapterInterface for Adapter {
    fn request_device(
        &self,
        desc: &wgpu::DeviceDescriptor<'_>,
    ) -> Pin<Box<dyn c::RequestDeviceFuture>> {
        let adapter = Rc::clone(&self.0);
        let features = convert::asked_features(desc.required_features);
        let limits = convert::asked_limits(&desc.required_limits);
        let label = convert::label(desc.label);
        Box::pin(async move {
            let features = features.map_err(|unknown| {
                wgpu::RequestDeviceError::from_message(format!(
                    "WebGPU does not know these features: {unknown:?}"
                ))
            })?;
            let device = adapter
                .request_device(Some(w::GpuDeviceDescriptor {
                    required_features: Some(features),
                    required_limits: limits,
                    default_queue: None,
                    label,
                }))
                .await
                .map_err(|error| wgpu::RequestDeviceError::from_message(error.message))?;
            let queue = c::DispatchQueue::custom(Queue(Rc::new(device.queue())));
            let device = Device {
                raw: Rc::new(device),
                scopes: Cell::new(0),
            };
            Ok((c::DispatchDevice::custom(device), queue))
        })
    }

    fn is_surface_supported(&self, _: &c::DispatchSurface) -> bool {
        false
    }

    fn features(&self) -> wgpu::Features {
        convert::features(&self.0.features())
    }

    fn limits(&self) -> wgpu::Limits {
        convert::limits(&self.0.limits())
    }

    fn downlevel_capabilities(&self) -> wgpu::DownlevelCapabilities {
        wgpu::DownlevelCapabilities::default()
    }

    fn get_info(&self) -> wgpu::AdapterInfo {
        convert::info(&self.0.info())
    }

    fn get_texture_format_features(
        &self,
        format: wgpu::TextureFormat,
    ) -> wgpu::TextureFormatFeatures {
        format.guaranteed_format_features(self.features())
    }

    fn get_presentation_timestamp(&self) -> wgpu::PresentationTimestamp {
        wgpu::PresentationTimestamp::INVALID_TIMESTAMP
    }

    fn cooperative_matrix_properties(&self) -> Vec<wgt::CooperativeMatrixProperties> {
        Vec::new()
    }

    fn ray_tracing_invocation_reorder_mode(&self) -> wgt::RayTracingInvocationReorderMode {
        wgt::RayTracingInvocationReorderMode::None
    }
}

#[derive(Debug)]
pub(crate) struct Device {
    raw: Rc<w::GpuDevice>,
    scopes: Cell<u32>,
}

impl Device {
    pub(crate) fn raw(&self) -> &w::GpuDevice {
        &self.raw
    }
}

/// The value of a pipeline-overridable constant, or `None` when there are none.
fn constants(
    options: &wgpu::PipelineCompilationOptions<'_>,
) -> Option<w::RecordGpuPipelineConstantValue> {
    (!options.constants.is_empty()).then(|| {
        let record = w::RecordGpuPipelineConstantValue::new();
        for (key, value) in options.constants {
            record.add(key, *value);
        }
        record
    })
}

fn layout<'a>(layout: Option<&'a wgpu::PipelineLayout>) -> w::GpuLayoutMode<'a> {
    match layout {
        Some(layout) => w::GpuLayoutMode::Specific(r::raw!(layout, r::PipelineLayout)),
        None => w::GpuLayoutMode::Auto,
    }
}

#[allow(
    unsafe_code,
    reason = "wgpu's trait declares it; nothing unsafe is done"
)]
impl c::DeviceInterface for Device {
    fn features(&self) -> wgpu::Features {
        convert::features(&self.raw.features())
    }

    fn limits(&self) -> wgpu::Limits {
        convert::limits(&self.raw.limits())
    }

    fn is_surface_supported(&self, _: &c::DispatchSurface) -> bool {
        false
    }

    fn adapter_info(&self) -> wgpu::AdapterInfo {
        convert::info(&self.raw.adapter_info())
    }

    fn queue(&self) -> c::DispatchQueue {
        c::DispatchQueue::custom(Queue(Rc::new(self.raw.queue())))
    }

    fn create_shader_module(
        &self,
        desc: wgpu::ShaderModuleDescriptor<'_>,
        _: wgpu::ShaderRuntimeChecks,
    ) -> c::DispatchShaderModule {
        #[allow(
            unreachable_patterns,
            reason = "wgpu's other languages are features of its own"
        )]
        let code = match desc.source {
            wgpu::ShaderSource::Wgsl(code) => code.into_owned(),
            _ => absent("shader language but WGSL"),
        };
        c::DispatchShaderModule::custom(r::ShaderModule(Rc::new(self.raw.create_shader_module(
            &w::GpuShaderModuleDescriptor {
                code,
                compilation_hints: None,
                label: convert::label(desc.label),
            },
        ))))
    }

    unsafe fn create_shader_module_passthrough(
        &self,
        _: &wgpu::ShaderModuleDescriptorPassthrough<'_>,
    ) -> c::DispatchShaderModule {
        absent("shaders passed through")
    }

    fn create_bind_group_layout(
        &self,
        desc: &wgpu::BindGroupLayoutDescriptor<'_>,
    ) -> c::DispatchBindGroupLayout {
        c::DispatchBindGroupLayout::custom(r::BindGroupLayout(self.raw.create_bind_group_layout(
            &w::GpuBindGroupLayoutDescriptor {
                entries: desc.entries.iter().map(convert::layout_entry).collect(),
                label: convert::label(desc.label),
            },
        )))
    }

    fn create_bind_group(&self, desc: &wgpu::BindGroupDescriptor<'_>) -> c::DispatchBindGroup {
        let entries = desc.entries.iter().map(|entry| w::GpuBindGroupEntry {
            binding: entry.binding,
            resource: match &entry.resource {
                wgpu::BindingResource::Buffer(binding) => {
                    w::GpuBindingResource::GpuBufferBinding(w::GpuBufferBinding {
                        buffer: r::raw!(binding.buffer, r::Buffer),
                        offset: Some(binding.offset),
                        size: binding.size.map(|size| size.get()),
                    })
                }
                wgpu::BindingResource::Sampler(sampler) => {
                    w::GpuBindingResource::GpuSampler(r::raw!(sampler, r::Sampler))
                }
                wgpu::BindingResource::TextureView(view) => {
                    w::GpuBindingResource::GpuTextureView(r::raw!(view, r::TextureView))
                }
                _ => absent("such binding"),
            },
        });
        c::DispatchBindGroup::custom(r::BindGroup(self.raw.create_bind_group(
            &w::GpuBindGroupDescriptor {
                layout: r::raw!(desc.layout, r::BindGroupLayout),
                entries: entries.collect(),
                label: convert::label(desc.label),
            },
        )))
    }

    fn create_pipeline_layout(
        &self,
        desc: &wgpu::PipelineLayoutDescriptor<'_>,
    ) -> c::DispatchPipelineLayout {
        let layouts = desc.bind_group_layouts.iter();
        c::DispatchPipelineLayout::custom(r::PipelineLayout(
            self.raw
                .create_pipeline_layout(&w::GpuPipelineLayoutDescriptor {
                    bind_group_layouts: layouts
                        .map(|layout| layout.map(|layout| r::raw!(layout, r::BindGroupLayout)))
                        .collect(),
                    immediate_size: (desc.immediate_size != 0).then_some(desc.immediate_size),
                    label: convert::label(desc.label),
                }),
        ))
    }

    fn create_render_pipeline(
        &self,
        desc: &wgpu::RenderPipelineDescriptor<'_>,
    ) -> c::DispatchRenderPipeline {
        if desc.multiview_mask.is_some() {
            absent("multiview");
        }
        let buffers = desc.vertex.buffers.iter().map(|layout| {
            layout.as_ref().map(|layout| w::GpuVertexBufferLayout {
                array_stride: layout.array_stride,
                step_mode: Some(match layout.step_mode {
                    wgt::VertexStepMode::Vertex => w::GpuVertexStepMode::Vertex,
                    wgt::VertexStepMode::Instance => w::GpuVertexStepMode::Instance,
                }),
                attributes: layout
                    .attributes
                    .iter()
                    .map(|attribute| w::GpuVertexAttribute {
                        format: convert::vertex_format(attribute.format),
                        offset: attribute.offset,
                        shader_location: attribute.shader_location,
                    })
                    .collect(),
            })
        });
        let fragment = desc.fragment.as_ref().map(|state| w::GpuFragmentState {
            targets: state
                .targets
                .iter()
                .map(|target| target.as_ref().map(convert::color_target))
                .collect(),
            module: r::raw!(state.module, r::ShaderModule),
            entry_point: state.entry_point.map(str::to_owned),
            constants: constants(&state.compilation_options),
        });
        c::DispatchRenderPipeline::custom(r::RenderPipeline(self.raw.create_render_pipeline(
            w::GpuRenderPipelineDescriptor {
                vertex: w::GpuVertexState {
                    buffers: Some(buffers.collect()),
                    module: r::raw!(desc.vertex.module, r::ShaderModule),
                    entry_point: desc.vertex.entry_point.map(str::to_owned),
                    constants: constants(&desc.vertex.compilation_options),
                },
                primitive: Some(convert::primitive(&desc.primitive)),
                depth_stencil: desc.depth_stencil.as_ref().map(convert::depth_stencil),
                multisample: Some(convert::multisample(&desc.multisample)),
                fragment,
                layout: layout(desc.layout),
                label: convert::label(desc.label),
            },
        )))
    }

    fn create_mesh_pipeline(
        &self,
        _: &wgpu::MeshPipelineDescriptor<'_>,
    ) -> c::DispatchRenderPipeline {
        absent("mesh shaders")
    }

    fn create_compute_pipeline(
        &self,
        desc: &wgpu::ComputePipelineDescriptor<'_>,
    ) -> c::DispatchComputePipeline {
        c::DispatchComputePipeline::custom(r::ComputePipeline(self.raw.create_compute_pipeline(
            w::GpuComputePipelineDescriptor {
                compute: w::GpuProgrammableStage {
                    module: r::raw!(desc.module, r::ShaderModule),
                    entry_point: desc.entry_point.map(str::to_owned),
                    constants: constants(&desc.compilation_options),
                },
                layout: layout(desc.layout),
                label: convert::label(desc.label),
            },
        )))
    }

    fn create_ray_tracing_pipeline(
        &self,
        _: &wgpu::RayTracingPipelineDescriptor<'_>,
    ) -> c::DispatchRayTracingPipeline {
        absent("ray tracing")
    }

    unsafe fn create_pipeline_cache(
        &self,
        _: &wgpu::PipelineCacheDescriptor<'_>,
    ) -> c::DispatchPipelineCache {
        absent("pipeline cache")
    }

    fn create_buffer(&self, desc: &wgpu::BufferDescriptor<'_>) -> c::DispatchBuffer {
        let buffer = self.raw.create_buffer(&w::GpuBufferDescriptor {
            size: desc.size,
            usage: convert::buffer_usage(desc.usage),
            mapped_at_creation: Some(desc.mapped_at_creation),
            label: convert::label(desc.label),
        });
        c::DispatchBuffer::custom(r::Buffer(Rc::new(buffer), desc.size, desc.usage))
    }

    fn create_texture(&self, desc: &wgpu::TextureDescriptor<'_>) -> c::DispatchTexture {
        c::DispatchTexture::custom(r::Texture(
            self.raw.create_texture(&w::GpuTextureDescriptor {
                size: convert::extent(desc.size),
                mip_level_count: Some(desc.mip_level_count),
                sample_count: Some(desc.sample_count),
                dimension: Some(convert::dimension(desc.dimension)),
                format: convert::texture_format(desc.format),
                usage: convert::texture_usage(desc.usage),
                view_formats: convert::texture_formats(desc.view_formats),
                texture_binding_view_dimension: desc
                    .texture_binding_view_dimension
                    .map(convert::view_dimension),
                label: convert::label(desc.label),
            }),
        ))
    }

    fn create_external_texture(
        &self,
        _: &wgpu::ExternalTextureDescriptor<'_>,
        _: &[&wgpu::TextureView],
    ) -> c::DispatchExternalTexture {
        absent("external textures")
    }

    fn create_blas(
        &self,
        _: &wgpu::CreateBlasDescriptor<'_>,
        _: wgpu::BlasGeometrySizeDescriptors,
    ) -> (Option<u64>, c::DispatchBlas) {
        absent("ray tracing")
    }

    fn create_tlas(&self, _: &wgpu::CreateTlasDescriptor<'_>) -> c::DispatchTlas {
        absent("ray tracing")
    }

    fn create_sampler(&self, desc: &wgpu::SamplerDescriptor<'_>) -> c::DispatchSampler {
        let sampler = self.raw.create_sampler(Some(&convert::sampler(desc)));
        c::DispatchSampler::custom(r::Sampler(sampler))
    }

    fn create_query_set(&self, desc: &wgpu::QuerySetDescriptor<'_>) -> c::DispatchQuerySet {
        let kind = match desc.ty {
            wgt::QueryType::Occlusion => w::GpuQueryType::Occlusion,
            wgt::QueryType::Timestamp => w::GpuQueryType::Timestamp,
            _ => absent("such query"),
        };
        let set = self.raw.create_query_set(&w::GpuQuerySetDescriptor {
            type_: kind,
            count: desc.count,
            label: convert::label(desc.label),
        });
        match set {
            Ok(set) => c::DispatchQuerySet::custom(r::QuerySet(set)),
            Err(error) => panic!("no query set: {}", error.message),
        }
    }

    fn create_command_encoder(
        &self,
        desc: &wgpu::CommandEncoderDescriptor<'_>,
    ) -> c::DispatchCommandEncoder {
        let label = convert::label(desc.label);
        let desc = label.map(|label| w::GpuCommandEncoderDescriptor { label: Some(label) });
        let encoder = self.raw.create_command_encoder(desc.as_ref());
        c::DispatchCommandEncoder::custom(pass::CommandEncoder(encoder))
    }

    fn create_render_bundle_encoder(
        &self,
        desc: &wgpu::RenderBundleEncoderDescriptor<'_>,
    ) -> c::DispatchRenderBundleEncoder {
        if desc.multiview.is_some() {
            absent("multiview");
        }
        let formats = desc.color_formats.iter();
        let depth = desc.depth_stencil;
        let encoder = self
            .raw
            .create_render_bundle_encoder(&w::GpuRenderBundleEncoderDescriptor {
                depth_read_only: depth.map(|depth| depth.depth_read_only),
                stencil_read_only: depth.map(|depth| depth.stencil_read_only),
                color_formats: formats
                    .map(|format| format.map(convert::texture_format))
                    .collect(),
                depth_stencil_format: depth.map(|depth| convert::texture_format(depth.format)),
                sample_count: Some(desc.sample_count),
                label: convert::label(desc.label),
            });
        c::DispatchRenderBundleEncoder::custom(pass::RenderBundleEncoder(encoder))
    }

    fn set_device_lost_callback(&self, callback: c::BoxDeviceLostCallback) {
        let lost = self.raw.lost();
        wit_bindgen::spawn_local(async move {
            let info = lost.await;
            let reason = match info.reason() {
                w::GpuDeviceLostReason::Unknown => wgpu::DeviceLostReason::Unknown,
                w::GpuDeviceLostReason::Destroyed => wgpu::DeviceLostReason::Destroyed,
            };
            callback(reason, info.message());
        });
    }

    fn on_uncaptured_error(&self, handler: Arc<dyn wgpu::UncapturedErrorHandler>) {
        let mut errors = self.raw.on_uncaptured_error();
        wit_bindgen::spawn_local(async move {
            while let Some(error) = errors.next().await {
                handler(convert::error(&error));
            }
        });
    }

    fn push_error_scope(&self, filter: wgpu::ErrorFilter) -> u32 {
        self.raw.push_error_scope(match filter {
            wgpu::ErrorFilter::OutOfMemory => w::GpuErrorFilter::OutOfMemory,
            wgpu::ErrorFilter::Validation => w::GpuErrorFilter::Validation,
            wgpu::ErrorFilter::Internal => w::GpuErrorFilter::Internal,
        });
        let index = self.scopes.get();
        self.scopes.set(index + 1);
        index
    }

    fn pop_error_scope(&self, index: u32) -> Pin<Box<dyn c::PopErrorScopeFuture>> {
        let open = self.scopes.get();
        assert!(
            open == index + 1,
            "error scopes are popped in the reverse order of their pushing"
        );
        self.scopes.set(index);
        let device = Rc::clone(&self.raw);
        Box::pin(async move {
            match device.pop_error_scope().await {
                Ok(error) => error.as_ref().map(convert::error),
                Err(error) => panic!("no error scope: {}", error.message),
            }
        })
    }

    unsafe fn start_graphics_debugger_capture(&self) {}

    unsafe fn stop_graphics_debugger_capture(&self) {}

    fn poll(&self, kind: wgt::PollType<u64>) -> Result<wgpu::PollStatus, wgpu::PollError> {
        match kind {
            wgt::PollType::Poll => Ok(wgpu::PollStatus::Poll),
            wgt::PollType::Wait { .. } => Err(wgpu::PollError::CantWait),
        }
    }

    fn get_internal_counters(&self) -> wgpu::InternalCounters {
        wgpu::InternalCounters::default()
    }

    fn generate_allocator_report(&self) -> Option<wgpu::AllocatorReport> {
        None
    }

    fn destroy(&self) {
        self.raw.destroy();
    }
}

#[derive(Debug)]
struct Queue(Rc<w::GpuQueue>);

impl c::QueueInterface for Queue {
    fn write_buffer(&self, buffer: &c::DispatchBuffer, offset: u64, data: &[u8]) {
        let buffer = r::raw!(buffer, r::Buffer);
        if let Err(error) = self
            .0
            .write_buffer_with_copy(buffer, offset, data, None, None)
        {
            panic!("a buffer not written: {}", error.message);
        }
    }

    fn create_staging_buffer(&self, size: wgpu::BufferSize) -> Option<c::DispatchQueueWriteBuffer> {
        let size = usize::try_from(size.get()).ok()?;
        Some(c::DispatchQueueWriteBuffer::custom(r::Staging(vec![
            0;
            size
        ])))
    }

    fn validate_write_buffer(
        &self,
        buffer: &c::DispatchBuffer,
        offset: u64,
        size: wgpu::BufferSize,
    ) -> Option<()> {
        use c::BufferInterface as _;
        let buffer = buffer.as_custom::<r::Buffer>()?;
        let end = offset.checked_add(size.get())?;
        let fits = end <= buffer.size() && offset.is_multiple_of(4) && size.get().is_multiple_of(4);
        (fits && buffer.usage().contains(wgpu::BufferUsages::COPY_DST)).then_some(())
    }

    fn write_staging_buffer(
        &self,
        buffer: &c::DispatchBuffer,
        offset: u64,
        staging: c::DispatchQueueWriteBuffer,
    ) {
        if let Some(staging) = staging.as_custom::<r::Staging>() {
            self.write_buffer(buffer, offset, &staging.0);
        }
    }

    fn write_texture(
        &self,
        texture: wgpu::TexelCopyTextureInfo<'_>,
        data: &[u8],
        layout: wgpu::TexelCopyBufferLayout,
        size: wgpu::Extent3d,
    ) {
        self.0.write_texture_with_copy(
            &r::texture_info(&texture),
            data,
            w::GpuTexelCopyBufferLayout {
                offset: Some(layout.offset),
                bytes_per_row: layout.bytes_per_row,
                rows_per_image: layout.rows_per_image,
            },
            convert::extent(size),
        );
    }

    fn submit(&self, buffers: &mut dyn Iterator<Item = c::DispatchCommandBuffer>) -> Option<u64> {
        let buffers: Vec<_> = buffers.collect();
        let raw: Vec<_> = buffers
            .iter()
            .map(|buffer| r::raw!(buffer, pass::CommandBuffer))
            .collect();
        self.0.submit(&raw);
        None
    }

    fn get_timestamp_period(&self) -> f32 {
        1.0
    }

    fn on_submitted_work_done(&self, callback: c::BoxSubmittedWorkDoneCallback) {
        let queue = Rc::clone(&self.0);
        wit_bindgen::spawn_local(async move {
            queue.on_submitted_work_done().await;
            callback();
        });
    }

    fn compact_blas(&self, _: &c::DispatchBlas) -> (Option<u64>, c::DispatchBlas) {
        absent("ray tracing")
    }

    fn present(&self, _: &c::DispatchSurfaceOutputDetail) {
        absent("surface")
    }
}
