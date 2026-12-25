//! `wgpu`'s descriptions as the interface's.

use crate::webgpu as w;
use wgpu::wgt;

/// `match` by name between two enums whose variants are spelled alike, but for those said.
macro_rules! same {
    (@ $to:ident $name:ident) => { w::$to::$name };
    (@ $to:ident $name:ident $other:ident) => { w::$to::$other };
    ($value:expr, $from:ident => $to:ident { $($name:ident $(=> $other:ident)?),* $(,)? } $($rest:tt)*) => {
        match $value {
            $(wgt::$from::$name => same!(@ $to $name $($other)?),)*
            $($rest)*
        }
    };
}

/// The flags that are set, one by one: the interface's are laid out by the component model.
macro_rules! flags {
    ($value:expr, $from:ty => $to:ty { $($name:ident),* $(,)? }) => {{
        let (value, mut to) = ($value, <$to>::empty());
        $(if value.contains(<$from>::$name) { to |= <$to>::$name; })*
        to
    }};
}

pub(crate) fn label(label: wgpu::Label<'_>) -> Option<String> {
    label.map(str::to_owned)
}

pub(crate) fn buffer_usage(usage: wgt::BufferUsages) -> w::GpuBufferUsage {
    flags!(usage, wgt::BufferUsages => w::GpuBufferUsage {
        MAP_READ, MAP_WRITE, COPY_SRC, COPY_DST, INDEX, VERTEX, UNIFORM, STORAGE, INDIRECT, QUERY_RESOLVE,
    })
}

pub(crate) fn texture_usage(usage: wgt::TextureUsages) -> w::GpuTextureUsage {
    flags!(usage, wgt::TextureUsages => w::GpuTextureUsage {
        COPY_SRC, COPY_DST, TEXTURE_BINDING, STORAGE_BINDING, RENDER_ATTACHMENT, TRANSIENT_ATTACHMENT,
    })
}

pub(crate) fn from_texture_usage(usage: w::GpuTextureUsage) -> wgt::TextureUsages {
    flags!(usage, w::GpuTextureUsage => wgt::TextureUsages {
        COPY_SRC, COPY_DST, TEXTURE_BINDING, STORAGE_BINDING, RENDER_ATTACHMENT, TRANSIENT_ATTACHMENT,
    })
}

pub(crate) fn extent(size: wgt::Extent3d) -> w::GpuExtent3D {
    w::GpuExtent3D {
        width: size.width,
        height: Some(size.height),
        depth_or_array_layers: Some(size.depth_or_array_layers),
    }
}

pub(crate) fn dimension(dimension: wgt::TextureDimension) -> w::GpuTextureDimension {
    same!(dimension, TextureDimension => GpuTextureDimension { D1, D2, D3 })
}

pub(crate) fn from_dimension(dimension: w::GpuTextureDimension) -> wgt::TextureDimension {
    match dimension {
        w::GpuTextureDimension::D1 => wgt::TextureDimension::D1,
        w::GpuTextureDimension::D2 => wgt::TextureDimension::D2,
        w::GpuTextureDimension::D3 => wgt::TextureDimension::D3,
    }
}

pub(crate) fn view_dimension(dimension: wgt::TextureViewDimension) -> w::GpuTextureViewDimension {
    same!(dimension, TextureViewDimension => GpuTextureViewDimension { D1, D2, D2Array, Cube, CubeArray, D3 })
}

pub(crate) fn from_view_dimension(
    dimension: w::GpuTextureViewDimension,
) -> wgt::TextureViewDimension {
    use w::GpuTextureViewDimension as V;
    match dimension {
        V::D1 => wgt::TextureViewDimension::D1,
        V::D2 => wgt::TextureViewDimension::D2,
        V::D2Array => wgt::TextureViewDimension::D2Array,
        V::Cube => wgt::TextureViewDimension::Cube,
        V::CubeArray => wgt::TextureViewDimension::CubeArray,
        V::D3 => wgt::TextureViewDimension::D3,
    }
}

pub(crate) fn aspect(aspect: wgt::TextureAspect) -> w::GpuTextureAspect {
    same!(aspect, TextureAspect => GpuTextureAspect { All, StencilOnly, DepthOnly }
        _ => crate::absent("planes of a texture"))
}

/// The formats both have, in pairs.
macro_rules! formats {
    ($($name:ident = $other:ident),* ; $($block:ident = $plain:ident, $srgb:ident),* $(,)?) => {
        const FORMATS: &[(wgt::TextureFormat, w::GpuTextureFormat)] = &[
            $((wgt::TextureFormat::$name, w::GpuTextureFormat::$other),)*
            $((wgt::TextureFormat::Astc { block: wgt::AstcBlock::$block, channel: wgt::AstcChannel::Unorm },
               w::GpuTextureFormat::$plain),
              (wgt::TextureFormat::Astc { block: wgt::AstcBlock::$block, channel: wgt::AstcChannel::UnormSrgb },
               w::GpuTextureFormat::$srgb),)*
        ];
    };
}

formats! {
    R8Unorm = R8unorm, R8Snorm = R8snorm, R8Uint = R8uint, R8Sint = R8sint,
    R16Unorm = R16unorm, R16Snorm = R16snorm, R16Uint = R16uint, R16Sint = R16sint, R16Float = R16float,
    Rg8Unorm = Rg8unorm, Rg8Snorm = Rg8snorm, Rg8Uint = Rg8uint, Rg8Sint = Rg8sint,
    R32Uint = R32uint, R32Sint = R32sint, R32Float = R32float,
    Rg16Unorm = Rg16unorm, Rg16Snorm = Rg16snorm, Rg16Uint = Rg16uint, Rg16Sint = Rg16sint,
    Rg16Float = Rg16float,
    Rgba8Unorm = Rgba8unorm, Rgba8UnormSrgb = Rgba8unormSrgb, Rgba8Snorm = Rgba8snorm,
    Rgba8Uint = Rgba8uint, Rgba8Sint = Rgba8sint,
    Bgra8Unorm = Bgra8unorm, Bgra8UnormSrgb = Bgra8unormSrgb,
    Rgb9e5Ufloat = Rgb9e5ufloat, Rgb10a2Uint = Rgb10a2uint, Rgb10a2Unorm = Rgb10a2unorm,
    Rg11b10Ufloat = Rg11b10ufloat,
    Rg32Uint = Rg32uint, Rg32Sint = Rg32sint, Rg32Float = Rg32float,
    Rgba16Unorm = Rgba16unorm, Rgba16Snorm = Rgba16snorm, Rgba16Uint = Rgba16uint,
    Rgba16Sint = Rgba16sint, Rgba16Float = Rgba16float,
    Rgba32Uint = Rgba32uint, Rgba32Sint = Rgba32sint, Rgba32Float = Rgba32float,
    Stencil8 = Stencil8, Depth16Unorm = Depth16unorm, Depth24Plus = Depth24plus,
    Depth24PlusStencil8 = Depth24plusStencil8, Depth32Float = Depth32float,
    Depth32FloatStencil8 = Depth32floatStencil8,
    Bc1RgbaUnorm = Bc1RgbaUnorm, Bc1RgbaUnormSrgb = Bc1RgbaUnormSrgb,
    Bc2RgbaUnorm = Bc2RgbaUnorm, Bc2RgbaUnormSrgb = Bc2RgbaUnormSrgb,
    Bc3RgbaUnorm = Bc3RgbaUnorm, Bc3RgbaUnormSrgb = Bc3RgbaUnormSrgb,
    Bc4RUnorm = Bc4RUnorm, Bc4RSnorm = Bc4RSnorm, Bc5RgUnorm = Bc5RgUnorm, Bc5RgSnorm = Bc5RgSnorm,
    Bc6hRgbUfloat = Bc6hRgbUfloat, Bc6hRgbFloat = Bc6hRgbFloat,
    Bc7RgbaUnorm = Bc7RgbaUnorm, Bc7RgbaUnormSrgb = Bc7RgbaUnormSrgb,
    Etc2Rgb8Unorm = Etc2Rgb8unorm, Etc2Rgb8UnormSrgb = Etc2Rgb8unormSrgb,
    Etc2Rgb8A1Unorm = Etc2Rgb8a1unorm, Etc2Rgb8A1UnormSrgb = Etc2Rgb8a1unormSrgb,
    Etc2Rgba8Unorm = Etc2Rgba8unorm, Etc2Rgba8UnormSrgb = Etc2Rgba8unormSrgb,
    EacR11Unorm = EacR11unorm, EacR11Snorm = EacR11snorm,
    EacRg11Unorm = EacRg11unorm, EacRg11Snorm = EacRg11snorm;
    B4x4 = Astc4x4Unorm, Astc4x4UnormSrgb, B5x4 = Astc5x4Unorm, Astc5x4UnormSrgb,
    B5x5 = Astc5x5Unorm, Astc5x5UnormSrgb, B6x5 = Astc6x5Unorm, Astc6x5UnormSrgb,
    B6x6 = Astc6x6Unorm, Astc6x6UnormSrgb, B8x5 = Astc8x5Unorm, Astc8x5UnormSrgb,
    B8x6 = Astc8x6Unorm, Astc8x6UnormSrgb, B8x8 = Astc8x8Unorm, Astc8x8UnormSrgb,
    B10x5 = Astc10x5Unorm, Astc10x5UnormSrgb, B10x6 = Astc10x6Unorm, Astc10x6UnormSrgb,
    B10x8 = Astc10x8Unorm, Astc10x8UnormSrgb, B10x10 = Astc10x10Unorm, Astc10x10UnormSrgb,
    B12x10 = Astc12x10Unorm, Astc12x10UnormSrgb, B12x12 = Astc12x12Unorm, Astc12x12UnormSrgb,
}

#[track_caller]
pub(crate) fn texture_format(format: wgt::TextureFormat) -> w::GpuTextureFormat {
    match FORMATS.iter().find(|pair| pair.0 == format) {
        Some(pair) => pair.1,
        None => crate::absent("such texture format"),
    }
}

pub(crate) fn from_texture_format(format: w::GpuTextureFormat) -> wgt::TextureFormat {
    match FORMATS.iter().find(|pair| pair.1 == format) {
        Some(pair) => pair.0,
        None => unreachable!("the table holds every format of the interface"),
    }
}

pub(crate) fn texture_formats(formats: &[wgt::TextureFormat]) -> Option<Vec<w::GpuTextureFormat>> {
    (!formats.is_empty()).then(|| formats.iter().copied().map(texture_format).collect())
}

pub(crate) fn vertex_format(format: wgt::VertexFormat) -> w::GpuVertexFormat {
    same!(format, VertexFormat => GpuVertexFormat {
        Uint8, Uint8x2, Uint8x4, Sint8, Sint8x2, Sint8x4, Unorm8, Unorm8x2, Unorm8x4, Snorm8, Snorm8x2,
        Snorm8x4, Uint16, Uint16x2, Uint16x4, Sint16, Sint16x2, Sint16x4, Unorm16, Unorm16x2, Unorm16x4,
        Snorm16, Snorm16x2, Snorm16x4, Float16, Float16x2, Float16x4, Float32, Float32x2, Float32x3,
        Float32x4, Uint32, Uint32x2, Uint32x3, Uint32x4, Sint32, Sint32x2, Sint32x3, Sint32x4,
        Unorm10_10_10_2 => Unorm1010102, Unorm8x4Bgra,
    } _ => crate::absent("vertices of 64-bit floats"))
}

pub(crate) fn compare(function: wgt::CompareFunction) -> w::GpuCompareFunction {
    same!(function, CompareFunction => GpuCompareFunction {
        Never, Less, Equal, LessEqual, Greater, NotEqual, GreaterEqual, Always,
    })
}

fn blend_component(component: wgt::BlendComponent) -> w::GpuBlendComponent {
    let factor = |factor| {
        same!(factor, BlendFactor => GpuBlendFactor {
            Zero, One, Src, OneMinusSrc, SrcAlpha, OneMinusSrcAlpha, Dst, OneMinusDst, DstAlpha,
            OneMinusDstAlpha, SrcAlphaSaturated, Constant, OneMinusConstant, Src1, OneMinusSrc1,
            Src1Alpha, OneMinusSrc1Alpha,
        })
    };
    w::GpuBlendComponent {
        operation: Some(
            same!(component.operation, BlendOperation => GpuBlendOperation {
                Add, Subtract, ReverseSubtract, Min, Max,
            }),
        ),
        src_factor: Some(factor(component.src_factor)),
        dst_factor: Some(factor(component.dst_factor)),
    }
}

pub(crate) fn color_target(target: &wgt::ColorTargetState) -> w::GpuColorTargetState {
    w::GpuColorTargetState {
        format: texture_format(target.format),
        blend: target.blend.map(|blend| w::GpuBlendState {
            color: blend_component(blend.color),
            alpha: blend_component(blend.alpha),
        }),
        write_mask: Some(
            flags!(target.write_mask, wgt::ColorWrites => w::GpuColorWrite {
                RED, GREEN, BLUE, ALPHA,
            }),
        ),
    }
}

pub(crate) fn index_format(format: wgt::IndexFormat) -> w::GpuIndexFormat {
    same!(format, IndexFormat => GpuIndexFormat { Uint16, Uint32 })
}

pub(crate) fn primitive(state: &wgt::PrimitiveState) -> w::GpuPrimitiveState {
    if state.polygon_mode != wgt::PolygonMode::Fill || state.conservative {
        crate::absent("polygon modes or conservative rasterisation");
    }
    w::GpuPrimitiveState {
        topology: Some(
            same!(state.topology, PrimitiveTopology => GpuPrimitiveTopology {
                PointList, LineList, LineStrip, TriangleList, TriangleStrip,
            }),
        ),
        strip_index_format: state.strip_index_format.map(index_format),
        front_face: Some(same!(state.front_face, FrontFace => GpuFrontFace { Ccw, Cw })),
        cull_mode: state
            .cull_mode
            .map(|face| same!(face, Face => GpuCullMode { Front, Back })),
        unclipped_depth: Some(state.unclipped_depth),
    }
}

pub(crate) fn depth_stencil(state: &wgt::DepthStencilState) -> w::GpuDepthStencilState {
    let operation = |operation| {
        same!(operation, StencilOperation => GpuStencilOperation {
            Keep, Zero, Replace, Invert, IncrementClamp, DecrementClamp, IncrementWrap, DecrementWrap,
        })
    };
    let face = |face: wgt::StencilFaceState| w::GpuStencilFaceState {
        compare: Some(compare(face.compare)),
        fail_op: Some(operation(face.fail_op)),
        depth_fail_op: Some(operation(face.depth_fail_op)),
        pass_op: Some(operation(face.pass_op)),
    };
    w::GpuDepthStencilState {
        format: texture_format(state.format),
        depth_write_enabled: state.depth_write_enabled,
        depth_compare: state.depth_compare.map(compare),
        stencil_front: Some(face(state.stencil.front)),
        stencil_back: Some(face(state.stencil.back)),
        stencil_read_mask: Some(state.stencil.read_mask),
        stencil_write_mask: Some(state.stencil.write_mask),
        depth_bias: Some(state.bias.constant),
        depth_bias_slope_scale: Some(state.bias.slope_scale),
        depth_bias_clamp: Some(state.bias.clamp),
    }
}

pub(crate) fn multisample(state: &wgt::MultisampleState) -> w::GpuMultisampleState {
    w::GpuMultisampleState {
        count: Some(state.count),
        // WebGPU's mask is 32 bits wide; the upper half is for sample counts it does not have.
        mask: Some((state.mask & u64::from(u32::MAX)) as u32),
        alpha_to_coverage_enabled: Some(state.alpha_to_coverage_enabled),
    }
}

pub(crate) fn sampler(desc: &wgpu::SamplerDescriptor<'_>) -> w::GpuSamplerDescriptor {
    let address = |mode| {
        Some(
            same!(mode, AddressMode => GpuAddressMode { ClampToEdge, Repeat, MirrorRepeat }
            _ => crate::absent("clamping to a border")),
        )
    };
    let filter = |mode| Some(same!(mode, FilterMode => GpuFilterMode { Nearest, Linear }));
    w::GpuSamplerDescriptor {
        address_mode_u: address(desc.address_mode_u),
        address_mode_v: address(desc.address_mode_v),
        address_mode_w: address(desc.address_mode_w),
        mag_filter: filter(desc.mag_filter),
        min_filter: filter(desc.min_filter),
        mipmap_filter: Some(
            same!(desc.mipmap_filter, MipmapFilterMode => GpuMipmapFilterMode { Nearest, Linear }),
        ),
        lod_min_clamp: Some(desc.lod_min_clamp),
        lod_max_clamp: Some(desc.lod_max_clamp),
        compare: desc.compare.map(compare),
        max_anisotropy: Some(desc.anisotropy_clamp),
        label: label(desc.label),
    }
}

pub(crate) fn layout_entry(entry: &wgt::BindGroupLayoutEntry) -> w::GpuBindGroupLayoutEntry {
    if entry.count.is_some() {
        crate::absent("arrays of bindings");
    }
    let mut to = w::GpuBindGroupLayoutEntry {
        binding: entry.binding,
        visibility: flags!(entry.visibility, wgt::ShaderStages => w::GpuShaderStage {
            VERTEX, FRAGMENT, COMPUTE,
        }),
        buffer: None,
        sampler: None,
        texture: None,
        storage_texture: None,
    };
    match entry.ty {
        wgt::BindingType::Buffer {
            ty,
            has_dynamic_offset,
            min_binding_size,
        } => {
            use w::GpuBufferBindingType as B;
            to.buffer = Some(w::GpuBufferBindingLayout {
                type_: Some(match ty {
                    wgt::BufferBindingType::Uniform => B::Uniform,
                    wgt::BufferBindingType::Storage { read_only: false } => B::Storage,
                    wgt::BufferBindingType::Storage { read_only: true } => B::ReadOnlyStorage,
                }),
                has_dynamic_offset: Some(has_dynamic_offset),
                min_binding_size: min_binding_size.map(|size| size.get()),
            });
        }
        wgt::BindingType::Sampler(ty) => {
            to.sampler = Some(w::GpuSamplerBindingLayout {
                type_: Some(same!(ty, SamplerBindingType => GpuSamplerBindingType {
                    Filtering, NonFiltering, Comparison,
                })),
            });
        }
        wgt::BindingType::Texture {
            sample_type,
            view_dimension: dimension,
            multisampled,
        } => {
            use w::GpuTextureSampleType as S;
            to.texture = Some(w::GpuTextureBindingLayout {
                sample_type: Some(match sample_type {
                    wgt::TextureSampleType::Float { filterable: true } => S::Float,
                    wgt::TextureSampleType::Float { filterable: false } => S::UnfilterableFloat,
                    wgt::TextureSampleType::Depth => S::Depth,
                    wgt::TextureSampleType::Sint => S::Sint,
                    wgt::TextureSampleType::Uint => S::Uint,
                }),
                view_dimension: Some(view_dimension(dimension)),
                multisampled: Some(multisampled),
            });
        }
        wgt::BindingType::StorageTexture {
            access,
            format,
            view_dimension: dimension,
        } => {
            to.storage_texture = Some(w::GpuStorageTextureBindingLayout {
                access: Some(
                    same!(access, StorageTextureAccess => GpuStorageTextureAccess {
                        WriteOnly, ReadOnly, ReadWrite,
                    } _ => crate::absent("atomic storage textures")),
                ),
                format: texture_format(format),
                view_dimension: Some(view_dimension(dimension)),
            });
        }
        _ => crate::absent("such binding"),
    }
    to
}

/// The interface names a feature as WebGPU does, in an enum when it is asked for.
macro_rules! features {
    ($($flag:ident = $name:literal, $asked:ident;)*) => {
        /// The features `has` says yes to.
        pub(crate) fn features(has: &w::GpuSupportedFeatures) -> wgpu::Features {
            let mut to = wgpu::Features::empty();
            $(if has.has($name) { to |= wgpu::Features::$flag; })*
            to
        }

        /// The features to ask a device for; `Err` is those WebGPU does not know.
        pub(crate) fn asked_features(features: wgpu::Features) -> Result<Vec<w::GpuFeatureName>, wgpu::Features> {
            let (mut asked, mut left) = (Vec::new(), features);
            $(if left.contains(wgpu::Features::$flag) {
                asked.push(w::GpuFeatureName::$asked);
                left.remove(wgpu::Features::$flag);
            })*
            if left.is_empty() { Ok(asked) } else { Err(left) }
        }
    };
}

features! {
    DEPTH_CLIP_CONTROL = "depth-clip-control", DepthClipControl;
    DEPTH32FLOAT_STENCIL8 = "depth32float-stencil8", Depth32floatStencil8;
    TEXTURE_COMPRESSION_BC = "texture-compression-bc", TextureCompressionBc;
    TEXTURE_COMPRESSION_BC_SLICED_3D = "texture-compression-bc-sliced-3d", TextureCompressionBcSliced3d;
    TEXTURE_COMPRESSION_ETC2 = "texture-compression-etc2", TextureCompressionEtc2;
    TEXTURE_COMPRESSION_ASTC = "texture-compression-astc", TextureCompressionAstc;
    TEXTURE_COMPRESSION_ASTC_SLICED_3D = "texture-compression-astc-sliced-3d", TextureCompressionAstcSliced3d;
    TIMESTAMP_QUERY = "timestamp-query", TimestampQuery;
    INDIRECT_FIRST_INSTANCE = "indirect-first-instance", IndirectFirstInstance;
    SHADER_F16 = "shader-f16", ShaderF16;
    RG11B10UFLOAT_RENDERABLE = "rg11b10ufloat-renderable", Rg11b10ufloatRenderable;
    BGRA8UNORM_STORAGE = "bgra8unorm-storage", Bgra8unormStorage;
    FLOAT32_FILTERABLE = "float32-filterable", Float32Filterable;
    FLOAT32_BLENDABLE = "float32-blendable", Float32Blendable;
    CLIP_DISTANCES = "clip-distances", ClipDistances;
    DUAL_SOURCE_BLENDING = "dual-source-blending", DualSourceBlending;
    SUBGROUP = "subgroups", Subgroups;
    PRIMITIVE_INDEX = "primitive-index", PrimitiveIndex;
}

/// The limits, each with the name of its method where it is spelled otherwise. The interface asks for a
/// limit by that name too, in its own spelling.
macro_rules! limits {
    ($($field:ident $(, $method:ident)?;)*) => {
        /// What the host allows.
        pub(crate) fn limits(from: &w::GpuSupportedLimits) -> wgpu::Limits {
            // The fields WebGPU does not have stay at `wgpu`'s own values.
            wgpu::Limits {
                $($field: limits!(@ from $field $($method)?),)*
                ..wgpu::Limits::default()
            }
        }

        /// The limits to ask a device for: those that differ from WebGPU's defaults. A host that is
        /// older than a limit gives its default and refuses its name.
        pub(crate) fn asked_limits(limits: &wgpu::Limits) -> Option<w::RecordOptionGpuSize64> {
            let usual = wgpu::Limits::default();
            let asked = w::RecordOptionGpuSize64::new();
            let mut any = false;
            $(if limits.$field != usual.$field {
                asked.add(&limits!(# $field $($method)?).replace('_', "-"), Some(u64::from(limits.$field)));
                any = true;
            })*
            any.then_some(asked)
        }
    };
    (# $field:ident) => { stringify!($field) };
    (# $field:ident $method:ident) => { stringify!($method) };
    (@ $from:ident $field:ident) => { $from.$field() };
    (@ $from:ident $field:ident $method:ident) => { $from.$method() };
}

limits! {
    max_texture_dimension_1d, max_texture_dimension1_d;
    max_texture_dimension_2d, max_texture_dimension2_d;
    max_texture_dimension_3d, max_texture_dimension3_d;
    max_texture_array_layers;
    max_bind_groups;
    max_bind_groups_plus_vertex_buffers;
    max_immediate_size;
    max_bindings_per_bind_group;
    max_dynamic_uniform_buffers_per_pipeline_layout;
    max_dynamic_storage_buffers_per_pipeline_layout;
    max_sampled_textures_per_shader_stage;
    max_samplers_per_shader_stage;
    max_storage_buffers_per_shader_stage;
    max_storage_buffers_in_vertex_stage;
    max_storage_buffers_in_fragment_stage;
    max_storage_textures_per_shader_stage;
    max_storage_textures_in_vertex_stage;
    max_storage_textures_in_fragment_stage;
    max_uniform_buffers_per_shader_stage;
    max_uniform_buffer_binding_size;
    max_storage_buffer_binding_size;
    min_uniform_buffer_offset_alignment;
    min_storage_buffer_offset_alignment;
    max_vertex_buffers;
    max_buffer_size;
    max_vertex_attributes;
    max_vertex_buffer_array_stride;
    max_inter_stage_shader_variables;
    max_color_attachments;
    max_color_attachment_bytes_per_sample;
    max_compute_workgroup_storage_size;
    max_compute_invocations_per_workgroup;
    max_compute_workgroup_size_x;
    max_compute_workgroup_size_y;
    max_compute_workgroup_size_z;
    max_compute_workgroups_per_dimension;
}

pub(crate) fn info(from: &w::GpuAdapterInfo) -> wgpu::AdapterInfo {
    wgpu::AdapterInfo {
        name: from.description(),
        vendor: 0,
        device: 0,
        device_type: if from.is_fallback_adapter() {
            wgpu::DeviceType::Cpu
        } else {
            wgpu::DeviceType::Other
        },
        device_pci_bus_id: String::new(),
        driver: from.vendor(),
        driver_info: from.architecture(),
        backend: wgpu::Backend::BrowserWebGpu,
        subgroup_min_size: from.subgroup_min_size(),
        subgroup_max_size: from.subgroup_max_size(),
        transient_saves_memory: None,
        limit_bucket: None,
    }
}

pub(crate) fn error(error: &w::GpuError) -> wgpu::Error {
    let description = error.message();
    let source = description.clone().into();
    match error.kind() {
        w::GpuErrorKind::ValidationError => wgpu::Error::Validation {
            source,
            description,
        },
        w::GpuErrorKind::OutOfMemoryError => wgpu::Error::OutOfMemory { source },
        w::GpuErrorKind::InternalError => wgpu::Error::Internal {
            source,
            description,
        },
    }
}
