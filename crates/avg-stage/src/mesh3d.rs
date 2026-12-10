//! 原生 `wgpu` 实时 3D 模型（`.glb` / `.gltf`）硬件渲染 Pass。
//!
//! 设计要点：
//! 1. 默认关闭（仅当 `StageState.active_3d_scene` 为 `Some` 时执行），零影响基础 2D 渲染开销。
//! 2. 通过 `gltf` 纯 Rust 解析 `.glb` / `.gltf` 顶点、法线、基础材质色与三角形索引，并自动居中与归一化至单位球体，
//!    确保任意外部 3D 模型拖入舞台都能立刻获得合理构图。
//! 3. 与 2D 舞台共享渲染目标（`LoadOp::Load` + 独立 `Depth32Float` 深度缓冲），可无缝叠放在 2D 背景与角色立绘之间。

use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use thiserror::Error;

/// 实时 3D 模型加载与解析错误。
#[derive(Debug, Error)]
pub enum Mesh3dError {
    #[error("failed to parse glTF/GLB bytes: {0}")]
    ParseFailed(String),

    #[error("glTF/GLB model contains no renderable triangle primitives")]
    EmptyMesh,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct Vertex3d {
    position: [f32; 3],
    normal: [f32; 3],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct Mesh3dUniforms {
    mvp: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    light_dir: [f32; 4],
    ambient_sky: [f32; 4],
    ambient_ground: [f32; 4],
}

struct CachedGpuMesh {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
}

/// 绑定在 `StageGpuRenderer` 内部的轻量实时 3D 模型渲染子管线。
pub struct Stage3dMeshPass {
    pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    depth_view: wgpu::TextureView,
    depth_width: u32,
    depth_height: u32,
    meshes: HashMap<String, CachedGpuMesh>,
}

impl Stage3dMeshPass {
    /// 创建 3D 渲染管线与初始深度缓冲（不加载任何模型，常驻内存极小）。
    pub fn new(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("avg-stage-mesh3d-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/mesh3d.wgsl").into()),
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("avg-stage-mesh3d-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("avg-stage-mesh3d-uniform"),
            size: std::mem::size_of::<Mesh3dUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("avg-stage-mesh3d-bg"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("avg-stage-mesh3d-layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("avg-stage-mesh3d-pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex3d>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3,
                        1 => Float32x3,
                        2 => Float32x4
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let depth_w = width.max(1);
        let depth_h = height.max(1);
        let depth_view = create_depth_view(device, depth_w, depth_h);

        Self {
            pipeline,
            uniform_buffer,
            bind_group,
            depth_view,
            depth_width: depth_w,
            depth_height: depth_h,
            meshes: HashMap::new(),
        }
    }

    /// 窗口尺寸变化时重建深度缓冲。
    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.depth_width != w || self.depth_height != h {
            self.depth_width = w;
            self.depth_height = h;
            self.depth_view = create_depth_view(device, w, h);
        }
    }

    /// 查询指定 `.glb` / `.gltf` 资产 URI 是否已上传至 GPU。
    pub fn has_mesh(&self, uri: &str) -> bool {
        self.meshes.contains_key(uri)
    }

    /// 从内存中的 `.glb` / `.gltf` 字节解析网格并上传至 GPU（自动居中并归一化至单位半径）。
    pub fn upload_gltf_bytes(
        &mut self,
        device: &wgpu::Device,
        uri: &str,
        bytes: &[u8],
    ) -> Result<(), Mesh3dError> {
        if self.meshes.contains_key(uri) {
            return Ok(());
        }
        let (doc, buffers, _images) =
            gltf::import_slice(bytes).map_err(|err| Mesh3dError::ParseFailed(err.to_string()))?;

        let mut vertices: Vec<Vertex3d> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();

        for mesh in doc.meshes() {
            for primitive in mesh.primitives() {
                if primitive.mode() != gltf::mesh::Mode::Triangles {
                    continue;
                }
                let reader = primitive.reader(|buffer| Some(&buffers[buffer.index()].0));
                let Some(pos_iter) = reader.read_positions() else {
                    continue;
                };
                let positions: Vec<[f32; 3]> = pos_iter.collect();
                if positions.is_empty() {
                    continue;
                }
                let normals: Vec<[f32; 3]> = reader
                    .read_normals()
                    .map(|it| it.collect())
                    .unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; positions.len()]);
                let mat_color = primitive
                    .material()
                    .pbr_metallic_roughness()
                    .base_color_factor();
                let vert_colors: Option<Vec<[f32; 4]>> =
                    reader.read_colors(0).map(|c| c.into_rgba_f32().collect());

                let base_vertex = vertices.len() as u32;
                for (i, &pos) in positions.iter().enumerate() {
                    let n = normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]);
                    let c = vert_colors
                        .as_ref()
                        .and_then(|vc| vc.get(i).copied())
                        .map_or(mat_color, |vc| {
                            [
                                vc[0] * mat_color[0],
                                vc[1] * mat_color[1],
                                vc[2] * mat_color[2],
                                vc[3] * mat_color[3],
                            ]
                        });
                    vertices.push(Vertex3d {
                        position: pos,
                        normal: n,
                        color: c,
                    });
                }

                if let Some(read_idx) = reader.read_indices() {
                    for idx in read_idx.into_u32() {
                        indices.push(base_vertex + idx);
                    }
                } else {
                    for i in 0..(positions.len() as u32) {
                        indices.push(base_vertex + i);
                    }
                }
            }
        }

        if vertices.is_empty() || indices.is_empty() {
            return Err(Mesh3dError::EmptyMesh);
        }

        // 自动居中并归一化至单位半径，保证任何外部建模软件导出的 .glb 均能清晰居中构图
        let mut min_p = [f32::MAX; 3];
        let mut max_p = [f32::MIN; 3];
        for v in &vertices {
            for k in 0..3 {
                min_p[k] = min_p[k].min(v.position[k]);
                max_p[k] = max_p[k].max(v.position[k]);
            }
        }
        let center = [
            (min_p[0] + max_p[0]) * 0.5,
            (min_p[1] + max_p[1]) * 0.5,
            (min_p[2] + max_p[2]) * 0.5,
        ];
        let extent = (max_p[0] - min_p[0])
            .max(max_p[1] - min_p[1])
            .max(max_p[2] - min_p[2])
            .max(1e-4);
        let inv_scale = 1.6 / extent;
        for v in &mut vertices {
            v.position[0] = (v.position[0] - center[0]) * inv_scale;
            v.position[1] = (v.position[1] - center[1]) * inv_scale;
            v.position[2] = (v.position[2] - center[2]) * inv_scale;
        }

        let vb_bytes = bytemuck::cast_slice(&vertices);
        let ib_bytes = bytemuck::cast_slice(&indices);

        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("avg-stage-mesh3d-vb"),
            size: vb_bytes.len() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: true,
        });
        vertex_buffer
            .slice(..)
            .get_mapped_range_mut()
            .copy_from_slice(vb_bytes);
        vertex_buffer.unmap();

        let index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("avg-stage-mesh3d-ib"),
            size: ib_bytes.len() as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: true,
        });
        index_buffer
            .slice(..)
            .get_mapped_range_mut()
            .copy_from_slice(ib_bytes);
        index_buffer.unmap();

        self.meshes.insert(
            uri.to_owned(),
            CachedGpuMesh {
                vertex_buffer,
                index_buffer,
                index_count: indices.len() as u32,
            },
        );
        Ok(())
    }

    /// 将指定已缓存的 3D 模型叠加渲染到当前目标视图（保留已有 2D 背景，独立深度清除）。
    #[allow(clippy::too_many_arguments)]
    pub fn encode_pass(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        model_uri: &str,
        aspect: f32,
        yaw_rad: f32,
        pitch_rad: f32,
        distance: f32,
    ) {
        let Some(mesh) = self.meshes.get(model_uri) else {
            return;
        };
        let model = mat4_mul(mat4_rotate_x(pitch_rad), mat4_rotate_y(yaw_rad));
        let view = mat4_translate(0.0, 0.0, -distance.clamp(1.2, 20.0));
        let proj = mat4_perspective(45.0_f32.to_radians(), aspect.max(0.1), 0.1, 100.0);
        let mvp = mat4_mul(proj, mat4_mul(view, model));

        let uniforms = Mesh3dUniforms {
            mvp,
            model,
            light_dir: [0.45, 0.72, 0.52, 0.0],
            ambient_sky: [0.68, 0.78, 0.96, 1.0],
            ambient_ground: [0.24, 0.20, 0.28, 1.0],
        };
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("avg-stage-mesh3d-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
        pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..mesh.index_count, 0, 0..1);
    }
}

fn create_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("avg-stage-mesh3d-depth"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn mat4_perspective(fov_y_rad: f32, aspect: f32, z_near: f32, z_far: f32) -> [[f32; 4]; 4] {
    let f = 1.0 / (fov_y_rad * 0.5).tan();
    let nf = 1.0 / (z_near - z_far);
    [
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, z_far * nf, -1.0],
        [0.0, 0.0, z_near * z_far * nf, 0.0],
    ]
}

fn mat4_translate(tx: f32, ty: f32, tz: f32) -> [[f32; 4]; 4] {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [tx, ty, tz, 1.0],
    ]
}

fn mat4_rotate_y(rad: f32) -> [[f32; 4]; 4] {
    let (s, c) = rad.sin_cos();
    [
        [c, 0.0, -s, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [s, 0.0, c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn mat4_rotate_x(rad: f32) -> [[f32; 4]; 4] {
    let (s, c) = rad.sin_cos();
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, c, s, 0.0],
        [0.0, -s, c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn mat4_mul(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0_f32; 4]; 4];
    for c in 0..4 {
        for r in 0..4 {
            out[c][r] =
                a[0][r] * b[c][0] + a[1][r] * b[c][1] + a[2][r] * b[c][2] + a[3][r] * b[c][3];
        }
    }
    out
}
