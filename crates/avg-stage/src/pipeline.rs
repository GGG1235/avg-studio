//! `wgpu` 渲染管线、统一缓冲区、持久化字形图集纹理及融合后处理管线的静态装配模块。

use crate::typography::GLYPH_ATLAS_SIZE_PX;
use avg_schema::{CameraFilterParams, TransitionKind};
use bytemuck::{Pod, Zeroable};

/// 单帧允许同屏合批的最大矩形/字形/粒子实例数。
pub const MAX_STAGE_QUADS: usize = 2048;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct StageUniforms {
    pub viewport_size: [f32; 2],
    pub _padding: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct QuadInstance {
    pub rect_px: [f32; 4],
    pub uv_rect: [f32; 4],
    pub color: [f32; 4],
    pub mode: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct PostProcessUniforms {
    pub color_a: [f32; 4],
    pub color_b: [f32; 4],
    pub vfx_a: [f32; 4],
    pub vfx_b: [f32; 4],
    pub blur_a: [f32; 4],
    pub extra_a: [f32; 4],
    pub frame_info: [f32; 4],
}

impl PostProcessUniforms {
    pub fn from_stage(
        f: &CameraFilterParams,
        transition: Option<(TransitionKind, f32)>,
        width: f32,
        height: f32,
        time_sec: f32,
    ) -> Self {
        let (trans_code, trans_prog, trans_soft) = match transition {
            None => (-1.0, 1.0, 0.05),
            Some((kind, prog)) => encode_transition(kind, prog),
        };

        Self {
            color_a: [f.vignette, f.exposure, f.brightness, f.contrast],
            color_b: [f.saturation, f.temperature, f.lut_intensity, f.sepia],
            vfx_a: [f.bloom, f.godray, f.chromatic_aberration, f.film_grain],
            vfx_b: [f.shockwave, f.glitch, f.crt_scanlines, f.pixelate],
            blur_a: [f.sharpen, f.radial_blur, f.motion_blur, f.zoom_blur],
            extra_a: [f.dof_blur, f.invert, trans_prog, trans_soft],
            frame_info: [width, height, time_sec, trans_code],
        }
    }
}

fn encode_transition(kind: TransitionKind, progress: f32) -> (f32, f32, f32) {
    let code = match kind {
        TransitionKind::Dissolve => 0.0,
        TransitionKind::WipeLeft => 1.0,
        TransitionKind::WipeRight => 2.0,
        TransitionKind::WipeUp => 3.0,
        TransitionKind::WipeDown => 4.0,
        TransitionKind::BlindsHorizontal { .. } => 5.0,
        TransitionKind::BlindsVertical { .. } => 6.0,
        TransitionKind::IrisCircle => 7.0,
        TransitionKind::ClockSweep => 8.0,
        TransitionKind::DiamondGrid => 9.0,
        TransitionKind::InkSlash | TransitionKind::PageCurl => 10.0,
        TransitionKind::SmokeReveal
        | TransitionKind::GlitchCut
        | TransitionKind::Mosaic
        | TransitionKind::ZoomBlur => 11.0,
        TransitionKind::RuleMask {
            mask_index,
            softness,
        } => {
            return (
                100.0 + f32::from(mask_index.min(39)),
                progress,
                softness.max(0.01),
            );
        }
    };
    (code, progress, 0.06)
}

pub(crate) struct PostProcessTarget {
    pub view: wgpu::TextureView,
    pub bind_group: wgpu::BindGroup,
    pub width: u32,
    pub height: u32,
}

pub(crate) struct StageGpuResources {
    pub pipeline: wgpu::RenderPipeline,
    pub stage_bgl: wgpu::BindGroupLayout,
    pub stage_sampler: wgpu::Sampler,
    pub uniform_buffer: wgpu::Buffer,
    pub instance_buffer: wgpu::Buffer,
    pub atlas_texture: wgpu::Texture,
    pub bind_group: wgpu::BindGroup,
    pub post_pipeline: wgpu::RenderPipeline,
    pub post_bgl: wgpu::BindGroupLayout,
    pub post_uniform_buffer: wgpu::Buffer,
    pub post_sampler: wgpu::Sampler,
    pub post_target: PostProcessTarget,
}

/// 一次性分配持久化舞台管线、1024x1024 字形图集与融合后处理 Ping-Pong 渲染目标。
pub(crate) fn create_stage_gpu_resources(
    device: &wgpu::Device,
    target_format: wgpu::TextureFormat,
    width: u32,
    height: u32,
) -> StageGpuResources {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("avg-stage-wgsl"),
        source: wgpu::ShaderSource::Wgsl(include_str!("stage.wgsl").into()),
    });

    let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("avg-stage-uniforms"),
        size: std::mem::size_of::<StageUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("avg-stage-quad-instances"),
        size: (MAX_STAGE_QUADS * std::mem::size_of::<QuadInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let atlas_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("avg-stage-glyph-atlas"),
        size: wgpu::Extent3d {
            width: GLYPH_ATLAS_SIZE_PX,
            height: GLYPH_ATLAS_SIZE_PX,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let atlas_view = atlas_texture.create_view(&wgpu::TextureViewDescriptor::default());
    let atlas_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("avg-stage-glyph-sampler"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });

    let bind_group_layout =
        create_texture_bind_group_layout(device, "avg-stage-bgl", wgpu::ShaderStages::VERTEX);
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("avg-stage-bg"),
        layout: &bind_group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&atlas_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&atlas_sampler),
            },
        ],
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("avg-stage-pipeline-layout"),
        bind_group_layouts: &[&bind_group_layout],
        push_constant_ranges: &[],
    });

    let instance_layout = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<QuadInstance>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            wgpu::VertexAttribute {
                offset: 0,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 16,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 32,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 48,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32,
            },
        ],
    };

    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("avg-stage-pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[instance_layout],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: target_format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });

    let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("avg-post-process-wgsl"),
        source: wgpu::ShaderSource::Wgsl(include_str!("post_process.wgsl").into()),
    });
    let post_uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("avg-post-uniforms"),
        size: std::mem::size_of::<PostProcessUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let post_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("avg-post-sampler"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let post_bgl =
        create_texture_bind_group_layout(device, "avg-post-bgl", wgpu::ShaderStages::FRAGMENT);
    let post_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("avg-post-pipeline-layout"),
        bind_group_layouts: &[&post_bgl],
        push_constant_ranges: &[],
    });
    let post_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("avg-post-pipeline"),
        layout: Some(&post_layout),
        vertex: wgpu::VertexState {
            module: &post_shader,
            entry_point: Some("vs_fullscreen"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &post_shader,
            entry_point: Some("fs_post_process"),
            targets: &[Some(wgpu::ColorTargetState {
                format: target_format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });

    let post_target = allocate_post_target(
        device,
        target_format,
        width.max(1),
        height.max(1),
        &post_bgl,
        &post_uniform_buffer,
        &post_sampler,
    );

    StageGpuResources {
        pipeline,
        stage_bgl: bind_group_layout,
        stage_sampler: atlas_sampler,
        uniform_buffer,
        instance_buffer,
        atlas_texture,
        bind_group,
        post_pipeline,
        post_bgl,
        post_uniform_buffer,
        post_sampler,
        post_target,
    }
}

pub(crate) fn allocate_post_target(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    post_bgl: &wgpu::BindGroupLayout,
    post_uniform_buffer: &wgpu::Buffer,
    post_sampler: &wgpu::Sampler,
) -> PostProcessTarget {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("avg-stage-ping-pong"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("avg-post-bg"),
        layout: post_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: post_uniform_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(post_sampler),
            },
        ],
    });

    PostProcessTarget {
        view,
        bind_group,
        width,
        height,
    }
}

fn create_texture_bind_group_layout(
    device: &wgpu::Device,
    label: &str,
    uniform_stage: wgpu::ShaderStages,
) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: uniform_stage,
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
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}
