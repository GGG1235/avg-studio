//! `wgpu` 硬件加速 2D 舞台渲染器（含多层视差、GPU 环境粒子、单 Pass 融合滤镜/转场及零开销恒等旁路）。

use crate::mesh3d::{Mesh3dError, Stage3dMeshPass};
use crate::particles::emit_particles_into_scratch;
use crate::pipeline::{
    MAX_STAGE_QUADS, PostProcessUniforms, QuadInstance, StageGpuResources, StageUniforms,
    allocate_post_target, create_stage_gpu_resources,
};
use crate::texture_cache::{DEFAULT_VRAM_BUDGET_BYTES, GpuTextureCache, TextureCacheError};
use crate::typography::{PositionedGlyph, TypographyAtlas};
use crate::{ProgressTreeNode, StageState};
use avg_schema::{CurtainMode, DialogueStyleKind};
use raw_window_handle::{
    AppKitDisplayHandle, AppKitWindowHandle, DisplayHandle, HandleError, HasDisplayHandle,
    HasWindowHandle, RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use std::ffi::c_void;
use std::fmt::Write as _;
use std::num::NonZeroUsize;
use std::sync::Arc;
use thiserror::Error;

const RGBA_BYTES_PER_PIXEL: u32 = 4;
const COPY_BYTES_PER_ROW_ALIGNMENT: u32 = 256;

/// 硬件舞台渲染器初始化或帧提交错误。
#[derive(Debug, Error)]
pub enum StageRenderError {
    #[error("invalid native window pointer (null handle)")]
    NullWindowHandle,

    #[error("failed to create wgpu surface: {0}")]
    CreateSurface(String),

    #[error("no compatible GPU adapter found (DirectX 12 / Metal / Vulkan)")]
    AdapterNotFound,

    #[error("failed to request wgpu device: {0}")]
    RequestDevice(String),

    #[error("surface texture acquisition failed: {0}")]
    SurfaceAcquire(String),
}

struct ForeignWindowTarget {
    raw_window: RawWindowHandle,
    raw_display: RawDisplayHandle,
}

// SAFETY: 句柄仅在创建 `wgpu::Surface` 及宿主窗口存活期内使用；宿主窗口销毁前必须先解绑渲染器。
unsafe impl Send for ForeignWindowTarget {}
// SAFETY: 同上，`wgpu` 表面目标要求实现跨线程同步标记。
unsafe impl Sync for ForeignWindowTarget {}

impl HasWindowHandle for ForeignWindowTarget {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: 构造时已验证底层 `HWND` 或 `NSView` 指针非空，且由原生宿主窗口保证存活。
        Ok(unsafe { WindowHandle::borrow_raw(self.raw_window) })
    }
}

impl HasDisplayHandle for ForeignWindowTarget {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        // SAFETY: Win32 与 AppKit 的 DisplayHandle 均不持有悬垂资源指针。
        Ok(unsafe { DisplayHandle::borrow_raw(self.raw_display) })
    }
}

#[derive(Clone, Copy)]
enum StageDrawRun {
    /// 绑定字形图集与纯色批处理（单次 DrawCall 绘制连续实例范围）。
    AtlasBatch { start: u32, end: u32 },
    /// 绑定指定 LRU 槽位的独立纹理并绘制单个精灵实例。
    TexturedQuad { slot_idx: usize, instance_idx: u32 },
}

/// 跨平台 `wgpu` 舞台渲染核心。
pub struct StageGpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: Option<wgpu::Surface<'static>>,
    surface_config: Option<wgpu::SurfaceConfiguration>,
    target_format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    frame_counter: u64,
    gpu: StageGpuResources,
    mesh3d: Stage3dMeshPass,
    typography: TypographyAtlas,
    texture_cache: GpuTextureCache,
    instance_scratch: Vec<QuadInstance>,
    draw_runs_scratch: Vec<StageDrawRun>,
    display_line_scratch: String,
    ephemeral_glyphs_scratch: Vec<PositionedGlyph>,
}

impl StageGpuRenderer {
    /// 绑定实现了标准窗口句柄特征的安全宿主对象（如 `Arc<winit::window::Window>`），全程无需 `unsafe`。
    pub fn attach_window<W>(
        window: Arc<W>,
        width: u32,
        height: u32,
    ) -> Result<Self, StageRenderError>
    where
        W: HasWindowHandle + HasDisplayHandle + Send + Sync + 'static,
    {
        Self::new_with_surface_target(window, width.max(1), height.max(1))
    }

    /// 绑定 Windows 原生 `HWND` 创建硬件加速交换链渲染器（优先启用 DirectX 12 / Vulkan）。
    ///
    /// # Safety
    /// `hwnd` 必须为当前进程内有效的 Win32 窗口句柄，且在 `StageGpuRenderer` 销毁前保持存活。
    pub unsafe fn attach_win32_hwnd(
        hwnd: isize,
        width: u32,
        height: u32,
    ) -> Result<Self, StageRenderError> {
        let non_zero =
            NonZeroUsize::new(hwnd as usize).ok_or(StageRenderError::NullWindowHandle)?;
        let win_handle = Win32WindowHandle::new(
            non_zero
                .try_into()
                .map_err(|_| StageRenderError::NullWindowHandle)?,
        );
        let target = ForeignWindowTarget {
            raw_window: RawWindowHandle::Win32(win_handle),
            raw_display: RawDisplayHandle::Windows(raw_window_handle::WindowsDisplayHandle::new()),
        };
        Self::new_with_surface_target(Box::new(target), width.max(1), height.max(1))
    }

    /// 绑定 macOS 原生 `NSView*`（承载 `CAMetalLayer`）创建 Metal 硬件交换链渲染器。
    ///
    /// # Safety
    /// `ns_view_ptr` 必须指向有效的 `NSView` 实例，且在 `StageGpuRenderer` 销毁前保持存活。
    pub unsafe fn attach_macos_ns_view(
        ns_view_ptr: *mut c_void,
        width: u32,
        height: u32,
    ) -> Result<Self, StageRenderError> {
        let non_null =
            std::ptr::NonNull::new(ns_view_ptr).ok_or(StageRenderError::NullWindowHandle)?;
        let appkit_handle = AppKitWindowHandle::new(non_null);
        let target = ForeignWindowTarget {
            raw_window: RawWindowHandle::AppKit(appkit_handle),
            raw_display: RawDisplayHandle::AppKit(AppKitDisplayHandle::new()),
        };
        Self::new_with_surface_target(Box::new(target), width.max(1), height.max(1))
    }

    /// 创建无需窗口句柄的无头 GPU 离屏渲染器（用于自动化回归测试与存档缩略图离线截取）。
    pub fn new_headless(width: u32, height: u32) -> Result<Self, StageRenderError> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok_or(StageRenderError::AdapterNotFound)?;

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("avg-stage-headless-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .map_err(|err| StageRenderError::RequestDevice(err.to_string()))?;

        let w = width.max(1);
        let h = height.max(1);
        let target_format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let gpu = create_stage_gpu_resources(&device, target_format, w, h);
        let mesh3d = Stage3dMeshPass::new(&device, target_format, w, h);
        Ok(Self {
            device,
            queue,
            surface: None,
            surface_config: None,
            target_format,
            width: w,
            height: h,
            frame_counter: 0,
            gpu,
            mesh3d,
            typography: TypographyAtlas::new_with_system_fallback(),
            texture_cache: GpuTextureCache::new(DEFAULT_VRAM_BUDGET_BYTES),
            instance_scratch: Vec::with_capacity(MAX_STAGE_QUADS),
            draw_runs_scratch: Vec::with_capacity(32),
            display_line_scratch: String::with_capacity(512),
            ephemeral_glyphs_scratch: Vec::with_capacity(128),
        })
    }

    fn new_with_surface_target(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<Self, StageRenderError> {
        let instance = wgpu::Instance::default();
        let surface = instance
            .create_surface(target)
            .map_err(|err| StageRenderError::CreateSurface(err.to_string()))?;

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .ok_or(StageRenderError::AdapterNotFound)?;

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("avg-stage-surface-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .map_err(|err| StageRenderError::RequestDevice(err.to_string()))?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(wgpu::TextureFormat::is_srgb)
            .unwrap_or(caps.formats[0]);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let gpu = create_stage_gpu_resources(&device, format, width, height);
        let mesh3d = Stage3dMeshPass::new(&device, format, width, height);
        Ok(Self {
            device,
            queue,
            surface: Some(surface),
            surface_config: Some(config),
            target_format: format,
            width,
            height,
            frame_counter: 0,
            gpu,
            mesh3d,
            typography: TypographyAtlas::new_with_system_fallback(),
            texture_cache: GpuTextureCache::new(DEFAULT_VRAM_BUDGET_BYTES),
            instance_scratch: Vec::with_capacity(MAX_STAGE_QUADS),
            draw_runs_scratch: Vec::with_capacity(32),
            display_line_scratch: String::with_capacity(512),
            ephemeral_glyphs_scratch: Vec::with_capacity(128),
        })
    }

    /// 解码 PNG / JPEG / WebP 图像字节并上传至受控 256 MB 显存池（命中缓存时零开销直接返回）。
    pub fn upload_image_bytes(
        &mut self,
        uri: &str,
        encoded_bytes: &[u8],
    ) -> Result<(), TextureCacheError> {
        let _ = self.texture_cache.upload_encoded_image(
            &self.device,
            &self.queue,
            &self.gpu.stage_bgl,
            &self.gpu.uniform_buffer,
            &self.gpu.stage_sampler,
            uri,
            encoded_bytes,
        )?;
        Ok(())
    }

    /// 检查指定资产 URI 是否已上传至 GPU 显存池。
    pub fn has_cached_texture(&self, uri: &str) -> bool {
        self.texture_cache.contains(uri)
    }

    /// 返回当前显存池中是否存在正在循环播放的动态图（GIF / APNG）。
    pub fn has_animated_textures(&self) -> bool {
        self.texture_cache.has_animated_textures()
    }

    /// 检查指定 `.glb` / `.gltf` 3D 模型是否已上传至 GPU 缓冲。
    pub fn has_cached_mesh(&self, uri: &str) -> bool {
        self.mesh3d.has_mesh(uri)
    }

    /// 解析 `.glb` / `.gltf` 二进制或文本资产并上传至原生 `wgpu` 3D 渲染管线。
    pub fn upload_gltf_bytes(&mut self, uri: &str, bytes: &[u8]) -> Result<(), Mesh3dError> {
        self.mesh3d.upload_gltf_bytes(&self.device, uri, bytes)
    }

    /// 返回当前纹理池已占用的 GPU 显存字节数。
    pub fn vram_used_bytes(&self) -> usize {
        self.texture_cache.vram_used_bytes()
    }

    /// 返回当前常驻 GPU 显存的纹理张数。
    pub fn cached_texture_count(&self) -> usize {
        self.texture_cache.cached_count()
    }

    /// 动态调整 GPU 纹理池显存预算上限并立即执行超限 LRU 淘汰。
    pub fn set_vram_budget_bytes(&mut self, budget_bytes: usize) {
        self.texture_cache.set_budget_bytes(budget_bytes);
    }

    /// 调整渲染视口物理像素尺寸并按需重新分配 Ping-Pong 后处理纹理（非每帧路径）。
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.width = width;
        self.height = height;
        if let (Some(surface), Some(cfg)) = (&self.surface, &mut self.surface_config) {
            cfg.width = width;
            cfg.height = height;
            surface.configure(&self.device, cfg);
        }
        if self.gpu.post_target.width != width || self.gpu.post_target.height != height {
            self.gpu.post_target = allocate_post_target(
                &self.device,
                self.target_format,
                width,
                height,
                &self.gpu.post_bgl,
                &self.gpu.post_uniform_buffer,
                &self.gpu.post_sampler,
            );
        }
        self.mesh3d.resize(&self.device, width, height);
    }

    /// 将当前 `StageState` 渲染并提交到绑定的原生窗口表面（未开滤镜/转场时单 Pass 直出，零每帧堆分配）。
    pub fn render_surface_frame(&mut self, state: &StageState) -> Result<(), StageRenderError> {
        let Some(surface) = &self.surface else {
            return Ok(());
        };
        let frame = surface
            .get_current_texture()
            .map_err(|err| StageRenderError::SurfaceAcquire(err.to_string()))?;
        let final_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("avg-stage-surface-encoder"),
            });
        self.encode_full_frame(&mut encoder, state, &final_view);
        self.queue.submit(std::iter::once(encoder.finish()));
        frame.present();
        Ok(())
    }

    /// 在无头离屏纹理上执行完整 GPU 渲染（含滤镜与转场 Pass）并读回 RGBA 字节。
    pub fn render_headless_rgba(&mut self, state: &StageState) -> Vec<u8> {
        let offscreen = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("avg-stage-offscreen"),
            size: wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let final_view = offscreen.create_view(&wgpu::TextureViewDescriptor::default());

        let unpadded_bytes = self.width * RGBA_BYTES_PER_PIXEL;
        let padded_bytes =
            unpadded_bytes.div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT;
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("avg-stage-readback"),
            size: u64::from(padded_bytes * self.height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("avg-stage-headless-encoder"),
            });
        self.encode_full_frame(&mut encoder, state, &final_view);
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &offscreen,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(std::iter::once(encoder.finish()));

        let slice = readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::Maintain::Wait);

        let mapped = slice.get_mapped_range();
        let mut rgba = Vec::with_capacity((unpadded_bytes * self.height) as usize);
        for row in 0..self.height {
            let start = (row * padded_bytes) as usize;
            let end = start + (unpadded_bytes as usize);
            rgba.extend_from_slice(&mapped[start..end]);
        }
        drop(mapped);
        readback.unmap();
        rgba
    }

    fn encode_full_frame(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        state: &StageState,
        final_view: &wgpu::TextureView,
    ) {
        // 暂停态冻结时间计数器，令粒子与滤镜时间同步静止
        let is_paused = state.hud_overlay.as_ref().is_some_and(|h| h.paused);
        if !is_paused {
            self.frame_counter = self.frame_counter.wrapping_add(1);
        }
        let time_sec = (self.frame_counter as f32) / 60.0;
        let instance_count = self.prepare_gpu_buffers(state, time_sec);

        // 严格遵守性能规范 9.2：全部 22 项滤镜处于恒等值且无激活转场时，直接向最终目标单 Pass 渲染，0 额外开销。
        let needs_post_pass =
            !state.camera_filters.is_identity() || state.active_transition.is_some();

        if !needs_post_pass {
            self.encode_stage_pass(encoder, final_view, instance_count);
            self.encode_optional_3d_pass(encoder, final_view, state, time_sec);
            return;
        }

        let pp_uniforms = PostProcessUniforms::from_stage(
            &state.camera_filters,
            state.active_transition,
            self.width as f32,
            self.height as f32,
            time_sec,
        );
        self.queue.write_buffer(
            &self.gpu.post_uniform_buffer,
            0,
            bytemuck::bytes_of(&pp_uniforms),
        );

        self.encode_stage_pass(encoder, &self.gpu.post_target.view, instance_count);
        self.encode_optional_3d_pass(encoder, &self.gpu.post_target.view, state, time_sec);
        self.encode_post_pass(encoder, final_view);
    }

    fn encode_optional_3d_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        state: &StageState,
        time_sec: f32,
    ) {
        let Some(scene3d) = &state.active_3d_scene else {
            return;
        };
        let aspect = (self.width as f32) / (self.height.max(1) as f32);
        let parallax_yaw = state.mouse_norm_offset[0] * 14.0;
        let parallax_pitch = state.mouse_norm_offset[1] * 8.0;
        let yaw_rad =
            (scene3d.camera_yaw_deg + scene3d.auto_rotate_deg_per_sec * time_sec + parallax_yaw)
                .to_radians();
        let pitch_rad = (scene3d.camera_pitch_deg + parallax_pitch)
            .clamp(-80.0, 80.0)
            .to_radians();
        self.mesh3d.encode_pass(
            &self.queue,
            encoder,
            target_view,
            &scene3d.model_uri,
            aspect,
            yaw_rad,
            pitch_rad,
            scene3d.camera_distance,
        );
    }

    fn prepare_gpu_buffers(&mut self, state: &StageState, time_sec: f32) -> u32 {
        let w = self.width as f32;
        let h = self.height as f32;
        let zoom = state.camera_zoom.max(0.2);
        let cam_dx = state.camera_offset[0];
        let cam_dy = state.camera_offset[1];

        self.instance_scratch.clear();
        self.draw_runs_scratch.clear();

        let elapsed_ms = (time_sec * 1000.0) as u64;
        let persp = state.stage_3d_perspective.clamp(0.0, 1.0);
        let bg_parallax_x = state.mouse_norm_offset[0] * persp * 18.0;
        let bg_parallax_y = state.mouse_norm_offset[1] * persp * 10.0;
        let bg_overscan = 1.0 + persp * 0.06;

        // 1. 多层视差复合背景与基础场景（默认纯 2D；支持静态图与动态 GIF/APNG，按需启用 2.5D 深度视差）
        if let Some(bg_uri) = state.background_uri.as_deref()
            && let Some(slot_idx) = self.texture_cache.touch_slot_at(bg_uri, elapsed_ms)
        {
            let bw = w * zoom * bg_overscan;
            let bh = h * zoom * bg_overscan;
            let bx = -(bw - w) * 0.5 - cam_dx - bg_parallax_x;
            let by = -(bh - h) * 0.5 - cam_dy - bg_parallax_y;
            self.push_textured_quad(slot_idx, [bx, by, bw, bh], [1.0, 1.0, 1.0, 1.0]);
        } else {
            let bg_color = if state.background_scene_id.is_some() {
                [0.10, 0.16, 0.26, 1.0]
            } else {
                [0.05, 0.06, 0.08, 1.0]
            };
            self.push_quad([0.0, 0.0, w, h], [0.0, 0.0, 0.0, 0.0], bg_color, 0.0);
        }

        for (layer_idx, layer) in state.parallax_layers.iter().enumerate() {
            let amp = state.mouse_parallax_amplitude + persp * 26.0;
            let parallax_x = state.mouse_norm_offset[0] * amp * layer.parallax_factor;
            let parallax_y = state.mouse_norm_offset[1] * amp * layer.parallax_factor;
            if let Some(slot_idx) = self
                .texture_cache
                .touch_slot_at(&layer.image_uri, elapsed_ms)
            {
                self.push_textured_quad(
                    slot_idx,
                    [parallax_x - cam_dx, parallax_y - cam_dy, w * zoom, h * zoom],
                    [1.0, 1.0, 1.0, 1.0],
                );
            } else {
                let shade = (0.14 + (layer_idx as f32) * 0.06).min(0.45);
                self.push_quad(
                    [parallax_x - cam_dx, parallax_y - cam_dy, w * zoom, h * zoom],
                    [0.0, 0.0, 0.0, 0.0],
                    [shade * 0.7, shade * 0.9, shade * 1.2, 0.45],
                    0.0,
                );
            }
        }

        // 2. 在场角色立绘（默认静态 2D；按需启用 2.5D 深度视差、动态 GIF/APNG 与 Live2D 风格柔和呼吸）
        let active_speaker = state.dialogue.as_ref().and_then(|d| d.speaker.as_deref());
        for (p_idx, portrait) in state.portraits.iter().enumerate() {
            let is_speaking =
                active_speaker.is_some_and(|s| s.eq_ignore_ascii_case(&portrait.character_id));
            let (dim_mult, focus_scale) = match state.speaker_focus_rule {
                Some((true, dim_factor)) if active_speaker.is_some() => {
                    if is_speaking {
                        (1.0, 1.04)
                    } else {
                        (dim_factor.clamp(0.25, 1.0), 0.98)
                    }
                }
                _ => (1.0, 1.0),
            };

            let z = portrait.z_depth.clamp(-1.0, 1.0);
            let depth_scale = 1.0 / (1.0 + z * persp * 0.35);
            let breath_amp = portrait.breath_amplitude.clamp(0.0, 0.06);
            let breath_wave = if breath_amp > 0.0 {
                (time_sec * 2.1 + (p_idx as f32) * 1.3).sin()
            } else {
                0.0
            };
            let breath_scale = 1.0 + breath_wave * breath_amp;
            let breath_dy = -breath_wave * breath_amp * h * 0.22;
            let p_parallax_x = state.mouse_norm_offset[0] * persp * (1.0 - z * 0.6) * 28.0;
            let p_parallax_y = state.mouse_norm_offset[1] * persp * (1.0 - z * 0.6) * 14.0;

            let total_scale = portrait.scale * focus_scale * zoom * depth_scale * breath_scale;
            let ph = h * 0.72 * total_scale;
            if let Some(slot_idx) = self
                .texture_cache
                .touch_slot_at(&portrait.portrait_uri, elapsed_ms)
            {
                let aspect = self
                    .texture_cache
                    .dimensions(slot_idx)
                    .map_or(0.55, |(tw, th)| (tw as f32) / (th.max(1) as f32));
                let pw = ph * aspect;
                let px = (portrait.x_percent / 100.0) * w - pw * 0.5 - cam_dx + p_parallax_x;
                let py =
                    (portrait.y_percent / 100.0) * h - ph * 0.5 - cam_dy + p_parallax_y + breath_dy;
                self.push_textured_quad(
                    slot_idx,
                    [px, py, pw, ph],
                    [dim_mult, dim_mult, dim_mult, 1.0],
                );
            } else {
                let pw = w * 0.22 * total_scale;
                let px = (portrait.x_percent / 100.0) * w - pw * 0.5 - cam_dx + p_parallax_x;
                let py =
                    (portrait.y_percent / 100.0) * h - ph * 0.5 - cam_dy + p_parallax_y + breath_dy;
                self.push_quad(
                    [px, py, pw, ph],
                    [0.0, 0.0, 0.0, 0.0],
                    [0.28 * dim_mult, 0.52 * dim_mult, 0.78 * dim_mult, 0.92],
                    0.0,
                );
            }
        }

        // 3. 确定性环境 GPU 粒子实例
        if let Some((preset, intensity)) = state.active_particles {
            let particle_start = self.instance_scratch.len() as u32;
            emit_particles_into_scratch(
                preset,
                intensity,
                time_sec,
                w,
                h,
                &mut self.instance_scratch,
            );
            let particle_end = self.instance_scratch.len() as u32;
            self.record_atlas_range(particle_start, particle_end);
        }

        // 4. 电影宽银幕黑边或全屏幕布
        if let Some((closed, mode, rgba)) = state.curtain
            && closed
        {
            match mode {
                CurtainMode::FullScreen => {
                    self.push_quad([0.0, 0.0, w, h], [0.0, 0.0, 0.0, 0.0], rgba, 0.0);
                }
                CurtainMode::CinematicLetterbox => {
                    let bar_h = h * 0.11;
                    self.push_quad([0.0, 0.0, w, bar_h], [0.0, 0.0, 0.0, 0.0], rgba, 0.0);
                    self.push_quad([0.0, h - bar_h, w, bar_h], [0.0, 0.0, 0.0, 0.0], rgba, 0.0);
                }
            }
        }

        // 4.5 画面漂浮文字演出（圆角毛玻璃章节标题、地点字幕等）
        let skin = &state.ui_skin;
        let accent_rgb = parse_hex_rgb(&skin.accent_hex, [0.95, 0.36, 0.40]);
        let dlg_bg_rgb = parse_hex_rgb(&skin.dialogue_bg_hex, [0.06, 0.07, 0.10]);
        let dlg_text_rgb = parse_hex_rgb(&skin.text_hex, [0.96, 0.97, 0.98]);
        let corner_r = skin.corner_radius_px.clamp(0.0, 28.0);
        let dlg_alpha = skin.dialogue_opacity.clamp(0.25, 1.0);

        if !state.ui_hidden && state.title_screen_overlay.is_none() {
            for ft in &state.floating_texts {
                let ft_max_w = (w * 0.72).max(220.0);
                let ft_w = ((ft.text.chars().count() as f32) * 20.0 + 56.0).clamp(220.0, ft_max_w);
                let ft_h = 40.0;
                let fx = ((ft.x_percent / 100.0) * w - ft_w * 0.5)
                    .clamp(12.0, (w - ft_w - 12.0).max(12.0));
                let fy = ((ft.y_percent / 100.0) * h - ft_h * 0.5)
                    .clamp(12.0, (h - ft_h - 12.0).max(12.0));
                let ft_rect = [fx, fy, ft_w, ft_h];
                self.push_glass_panel(
                    ft_rect,
                    (corner_r * 0.75).max(8.0),
                    0.22,
                    [dlg_bg_rgb[0], dlg_bg_rgb[1], dlg_bg_rgb[2], 0.80],
                );
                self.push_sized_clipped_text(
                    &ft.text,
                    ft_rect,
                    16.0,
                    8.0,
                    19.0,
                    24.0,
                    [0.98, 0.96, 0.92, 1.0],
                    true,
                );
            }
        }

        // 5. Visual UI 圆角毛玻璃对话框 + 独立悬浮角色名牌胶囊 + 呼吸推进指示光点
        let hide_hud = state.ui_hidden
            || state.title_screen_overlay.is_some()
            || state
                .active_performance
                .as_ref()
                .is_some_and(|seg| !seg.paused);
        if !hide_hud && let Some(dlg) = &state.dialogue {
            let (box_x, box_y, box_w, box_h) = compute_dialogue_rect(state.dialogue_style, w, h);
            let text_color = [dlg_text_rgb[0], dlg_text_rgb[1], dlg_text_rgb[2], 1.0];

            self.push_glass_panel(
                [box_x, box_y, box_w, box_h],
                corner_r,
                0.24,
                [dlg_bg_rgb[0], dlg_bg_rgb[1], dlg_bg_rgb[2], dlg_alpha],
            );
            let inset = (corner_r * 0.75).max(8.0);
            self.push_quad(
                [
                    box_x + inset,
                    box_y + 1.0,
                    (box_w - inset * 2.0).max(16.0),
                    2.5,
                ],
                [0.0, 0.0, 0.0, 0.0],
                [accent_rgb[0], accent_rgb[1], accent_rgb[2], 0.90],
                0.0,
            );

            // 独立悬浮角色名牌胶囊
            if let Some(spk) = &dlg.speaker
                && !spk.is_empty()
            {
                let plate_w = ((spk.chars().count() as f32) * 16.0 + 44.0).clamp(96.0, 260.0);
                let plate_h = 34.0;
                let plate_x = box_x + 18.0;
                let plate_y = (box_y - plate_h + 6.0).max(8.0);
                let plate_rect = [plate_x, plate_y, plate_w, plate_h];
                self.push_glass_panel(
                    plate_rect,
                    (corner_r * 0.65).clamp(6.0, 14.0),
                    0.30,
                    [
                        accent_rgb[0] * 0.85,
                        accent_rgb[1] * 0.85,
                        accent_rgb[2] * 0.85,
                        0.94,
                    ],
                );
                self.push_sized_clipped_text(
                    spk,
                    plate_rect,
                    12.0,
                    6.0,
                    17.0,
                    22.0,
                    [1.0, 1.0, 1.0, 1.0],
                    true,
                );
            }

            self.display_line_scratch.clear();
            self.display_line_scratch.push_str(&dlg.text);

            let text_pad_x = 26.0;
            let text_pad_y = 20.0;
            let shaped = self.typography.shape_or_reuse(
                &self.display_line_scratch,
                box_x + text_pad_x,
                box_y + text_pad_y,
                (box_w - text_pad_x * 2.0).max(32.0) as u32,
            );

            let visible_limit = dlg.revealed_glyphs.min(shaped.len());
            let glyph_start = self.instance_scratch.len() as u32;
            for &g in shaped.iter().take(visible_limit) {
                if self.instance_scratch.len() >= MAX_STAGE_QUADS {
                    break;
                }
                if g.screen_x + g.width_px > box_x + box_w - 14.0
                    || g.screen_y + g.height_px > box_y + box_h - 10.0
                {
                    continue;
                }
                self.instance_scratch.push(QuadInstance {
                    rect_px: [g.screen_x, g.screen_y, g.width_px, g.height_px],
                    uv_rect: [g.u0, g.v0, g.u_width, g.v_height],
                    color: text_color,
                    mode: 1.0,
                });
            }
            let glyph_end = self.instance_scratch.len() as u32;
            self.record_atlas_range(glyph_start, glyph_end);

            let pulse = 0.45 + 0.55 * (0.5 + 0.5 * (time_sec * 4.2).sin());
            self.push_quad(
                [box_x + box_w - 28.0, box_y + box_h - 24.0, 10.0, 10.0],
                [0.0, 0.0, 1.0, 1.0],
                [accent_rgb[0], accent_rgb[1], accent_rgb[2], pulse],
                2.0,
            );
        }

        // 6. 交互式圆角毛玻璃分支选项卡片
        if !hide_hud && !state.active_choices.is_empty() {
            let rects = compute_choice_button_rects(state.active_choices.len(), w, h);
            for (idx, (choice, rect)) in state.active_choices.iter().zip(rects.iter()).enumerate() {
                let is_hovered = state.hovered_choice == Some(idx) && choice.enabled;
                let bg_rgba = if !choice.enabled {
                    [dlg_bg_rgb[0], dlg_bg_rgb[1], dlg_bg_rgb[2], 0.55]
                } else if is_hovered {
                    [
                        (dlg_bg_rgb[0] + accent_rgb[0] * 0.35).min(1.0),
                        (dlg_bg_rgb[1] + accent_rgb[1] * 0.35).min(1.0),
                        (dlg_bg_rgb[2] + accent_rgb[2] * 0.35).min(1.0),
                        0.95,
                    ]
                } else {
                    [
                        dlg_bg_rgb[0],
                        dlg_bg_rgb[1],
                        dlg_bg_rgb[2],
                        (dlg_alpha + 0.04).min(0.96),
                    ]
                };
                let label_rgba = if choice.enabled {
                    [dlg_text_rgb[0], dlg_text_rgb[1], dlg_text_rgb[2], 1.0]
                } else {
                    [0.55, 0.58, 0.64, 0.85]
                };

                self.push_glass_panel(
                    *rect,
                    (corner_r * 0.8).clamp(6.0, 18.0),
                    if is_hovered { 0.36 } else { 0.20 },
                    bg_rgba,
                );
                self.push_glass_panel(
                    [rect[0] + 8.0, rect[1] + 10.0, 4.0, rect[3] - 20.0],
                    2.0,
                    0.15,
                    [
                        accent_rgb[0],
                        accent_rgb[1],
                        accent_rgb[2],
                        if is_hovered { 1.0 } else { 0.82 },
                    ],
                );

                self.display_line_scratch.clear();
                let _ = write!(
                    &mut self.display_line_scratch,
                    "[{}] {}",
                    idx + 1,
                    choice.label
                );
                let choice_text = self.display_line_scratch.clone();
                self.push_sized_clipped_text(
                    &choice_text,
                    *rect,
                    22.0,
                    12.0,
                    20.0,
                    26.0,
                    label_rgba,
                    false,
                );
            }
        }

        // 7. 播放器底部圆角毛玻璃快捷 HUD 工具条（14.5px 精致字号 + 水平居中 + 严格框内裁剪）
        if !hide_hud
            && skin.hud_visible
            && let Some(hud) = &state.hud_overlay
        {
            let rects = compute_hud_button_rects(hud.labels.len(), w, h);
            for (idx, (label, rect)) in hud.labels.iter().zip(rects.iter()).enumerate() {
                let is_active = (idx == 0 && hud.auto_active)
                    || (idx == 1 && hud.skip_active)
                    || (idx == 2 && hud.paused);
                let is_hovered = hud.hovered_button == Some(idx);
                let bg_rgba = if is_active {
                    [accent_rgb[0], accent_rgb[1], accent_rgb[2], 0.92]
                } else if is_hovered {
                    [
                        (dlg_bg_rgb[0] + 0.14).min(1.0),
                        (dlg_bg_rgb[1] + 0.15).min(1.0),
                        (dlg_bg_rgb[2] + 0.18).min(1.0),
                        0.90,
                    ]
                } else {
                    [dlg_bg_rgb[0], dlg_bg_rgb[1], dlg_bg_rgb[2], 0.78]
                };
                self.push_glass_panel(
                    *rect,
                    (corner_r * 0.55).clamp(4.0, 10.0),
                    if is_hovered { 0.30 } else { 0.18 },
                    bg_rgba,
                );
                self.push_sized_clipped_text(
                    label,
                    *rect,
                    6.0,
                    6.0,
                    14.5,
                    18.0,
                    if is_active {
                        [1.0, 1.0, 1.0, 1.0]
                    } else {
                        [dlg_text_rgb[0], dlg_text_rgb[1], dlg_text_rgb[2], 0.96]
                    },
                    true,
                );
            }

            if hud.paused && !hud.paused_banner.is_empty() {
                let bw = 340.0_f32.min(w * 0.7);
                let bx = (w - bw) * 0.5;
                let banner_rect = [bx, 20.0, bw, 38.0];
                self.push_glass_panel(
                    banner_rect,
                    12.0,
                    0.30,
                    [
                        accent_rgb[0] * 0.9,
                        accent_rgb[1] * 0.9,
                        accent_rgb[2] * 0.9,
                        0.94,
                    ],
                );
                self.push_sized_clipped_text(
                    &hud.paused_banner,
                    banner_rect,
                    14.0,
                    8.0,
                    16.0,
                    22.0,
                    [1.0, 1.0, 1.0, 1.0],
                    true,
                );
            }
        }

        // 8. 柚子社风格局内剧情进度树弹层（全屏磨砂遮罩 + 树状连线 + 点击已解锁节点时空跳转）
        if let Some(tree) = &state.progress_tree_overlay {
            self.push_quad(
                [0.0, 0.0, w, h],
                [0.0, 0.0, 0.0, 0.0],
                [0.05, 0.06, 0.09, 0.88],
                0.0,
            );
            let header_rect = [24.0, 20.0, (w - 48.0).max(120.0), 42.0];
            self.push_glass_panel(
                header_rect,
                10.0,
                0.24,
                [dlg_bg_rgb[0], dlg_bg_rgb[1], dlg_bg_rgb[2], 0.94],
            );
            self.push_sized_clipped_text(
                &tree.title,
                header_rect,
                16.0,
                10.0,
                16.5,
                22.0,
                [0.96, 0.97, 1.0, 1.0],
                false,
            );

            let rects = compute_progress_tree_node_rects(&tree.nodes, w, h);
            // 先绘制父子节点正交树状连线
            for (idx, node) in tree.nodes.iter().enumerate() {
                if let Some(p_idx) = node.parent_index
                    && let (Some(pr), Some(cr)) = (rects.get(p_idx), rects.get(idx))
                {
                    let line_rgba = if node.visited {
                        [0.95, 0.38, 0.42, 0.85]
                    } else {
                        [0.35, 0.39, 0.48, 0.55]
                    };
                    let sx = pr[0] + pr[2];
                    let sy = pr[1] + pr[3] * 0.5;
                    let ex = cr[0];
                    let ey = cr[1] + cr[3] * 0.5;
                    if (ex - sx).abs() > 4.0 {
                        let mid_x = (sx + ex) * 0.5;
                        self.push_quad(
                            [sx, sy - 1.5, (mid_x - sx).max(2.0), 3.0],
                            [0.0, 0.0, 0.0, 0.0],
                            line_rgba,
                            0.0,
                        );
                        let top_y = sy.min(ey);
                        let span_y = (ey - sy).abs().max(3.0);
                        self.push_quad(
                            [mid_x - 1.5, top_y, 3.0, span_y],
                            [0.0, 0.0, 0.0, 0.0],
                            line_rgba,
                            0.0,
                        );
                        self.push_quad(
                            [mid_x, ey - 1.5, (ex - mid_x).max(2.0), 3.0],
                            [0.0, 0.0, 0.0, 0.0],
                            line_rgba,
                            0.0,
                        );
                    } else {
                        let cx = pr[0] + pr[2] * 0.5;
                        let top_y = (pr[1] + pr[3]).min(cr[1]);
                        let span_y = ((cr[1]) - (pr[1] + pr[3])).abs().max(3.0);
                        self.push_quad(
                            [cx - 1.5, top_y, 3.0, span_y],
                            [0.0, 0.0, 0.0, 0.0],
                            line_rgba,
                            0.0,
                        );
                    }
                }
            }

            // 再绘制每个进度树节点卡片
            for (idx, (node, rect)) in tree.nodes.iter().zip(rects.iter()).enumerate() {
                let is_hovered = tree.hovered_node == Some(idx) && node.visited;
                let card_bg = if node.is_current {
                    [0.36, 0.15, 0.20, 0.96]
                } else if is_hovered {
                    [0.24, 0.27, 0.38, 0.96]
                } else if node.visited {
                    [0.14, 0.17, 0.24, 0.92]
                } else {
                    [0.09, 0.10, 0.13, 0.72]
                };
                let bar_rgba = if node.is_current {
                    [1.0, 0.42, 0.46, 1.0]
                } else if node.visited {
                    [0.35, 0.80, 0.55, 0.95]
                } else {
                    [0.32, 0.35, 0.42, 0.60]
                };
                let txt_rgba = if node.visited {
                    [0.96, 0.97, 0.99, 1.0]
                } else {
                    [0.52, 0.56, 0.64, 0.80]
                };

                self.push_glass_panel(
                    *rect,
                    (corner_r * 0.75).clamp(6.0, 14.0),
                    if is_hovered { 0.34 } else { 0.18 },
                    card_bg,
                );
                self.push_glass_panel(
                    [rect[0] + 6.0, rect[1] + 10.0, 4.0, rect[3] - 20.0],
                    2.0,
                    0.12,
                    bar_rgba,
                );
                self.push_sized_clipped_text(
                    &node.label,
                    *rect,
                    16.0,
                    18.0,
                    16.0,
                    22.0,
                    txt_rgba,
                    false,
                );
            }
        }

        // 9. 历史对话回看（Backlog）全屏磨砂弹层
        if let Some(backlog) = &state.backlog_overlay {
            self.push_quad(
                [0.0, 0.0, w, h],
                [0.0, 0.0, 0.0, 0.0],
                [0.04, 0.05, 0.08, 0.90],
                0.0,
            );
            let header_rect = [28.0, 20.0, (w - 56.0).max(120.0), 42.0];
            self.push_glass_panel(
                header_rect,
                10.0,
                0.24,
                [dlg_bg_rgb[0], dlg_bg_rgb[1], dlg_bg_rgb[2], 0.94],
            );
            self.push_sized_clipped_text(
                &backlog.title,
                header_rect,
                16.0,
                10.0,
                16.5,
                22.0,
                [0.96, 0.97, 1.0, 1.0],
                false,
            );

            if backlog.entries.is_empty() {
                let empty_rect = [w * 0.25, h * 0.44, w * 0.5, 44.0];
                self.push_sized_clipped_text(
                    &backlog.empty_hint,
                    empty_rect,
                    12.0,
                    10.0,
                    18.0,
                    24.0,
                    [0.65, 0.70, 0.78, 0.90],
                    true,
                );
            } else {
                let row_h = 84.0;
                let row_gap = 10.0;
                let area_top = 76.0;
                let area_h = (h - area_top - 24.0).max(row_h);
                let visible_rows = ((area_h / (row_h + row_gap)).floor() as usize).max(1);
                let total = backlog.entries.len();
                let end_idx = total.saturating_sub(backlog.scroll_offset);
                let start_idx = end_idx.saturating_sub(visible_rows);

                for (slot, entry) in backlog.entries[start_idx..end_idx].iter().enumerate() {
                    let ry = area_top + (slot as f32) * (row_h + row_gap);
                    let row_rect = [36.0, ry, (w - 72.0).max(160.0), row_h];
                    self.push_glass_panel(
                        row_rect,
                        10.0,
                        0.18,
                        [dlg_bg_rgb[0], dlg_bg_rgb[1], dlg_bg_rgb[2], 0.84],
                    );

                    if let Some(spk) = &entry.speaker
                        && !spk.is_empty()
                    {
                        let spk_w = ((spk.chars().count() as f32) * 14.0 + 30.0).clamp(72.0, 180.0);
                        let spk_rect = [row_rect[0] + 14.0, ry + 10.0, spk_w, 24.0];
                        self.push_glass_panel(
                            spk_rect,
                            6.0,
                            0.22,
                            [
                                accent_rgb[0] * 0.85,
                                accent_rgb[1] * 0.85,
                                accent_rgb[2] * 0.85,
                                0.90,
                            ],
                        );
                        self.push_sized_clipped_text(
                            spk,
                            spk_rect,
                            8.0,
                            3.0,
                            13.5,
                            18.0,
                            [1.0, 1.0, 1.0, 1.0],
                            true,
                        );
                    }

                    let body_rect = [
                        row_rect[0] + 14.0,
                        ry + 38.0,
                        row_rect[2] - 28.0,
                        row_h - 44.0,
                    ];
                    self.push_sized_clipped_text(
                        &entry.text,
                        body_rect,
                        2.0,
                        2.0,
                        16.5,
                        22.0,
                        [dlg_text_rgb[0], dlg_text_rgb[1], dlg_text_rgb[2], 0.96],
                        false,
                    );
                }
            }
        }

        // 10. 商业 Galgame 主标题画面（Title Screen：背景 CG + 柔和暗角 + 标题卡片 + 5 项毛玻璃菜单）
        if let Some(title) = &state.title_screen_overlay {
            // 底部与左侧柔和暗角遮罩，保证亮色背景 CG 上文字清晰可读
            self.push_quad(
                [0.0, 0.0, w, h],
                [0.0, 0.0, 0.0, 0.0],
                [0.03, 0.04, 0.08, 0.42],
                0.0,
            );
            let banner_w = (w * 0.50).clamp(360.0, 680.0);
            let banner_h = 112.0;
            let bx = (w * 0.07).clamp(28.0, 96.0);
            let by = (h * 0.14).clamp(48.0, 140.0);
            let banner_rect = [bx, by, banner_w, banner_h];
            self.push_glass_panel(
                banner_rect,
                16.0,
                0.28,
                [dlg_bg_rgb[0], dlg_bg_rgb[1], dlg_bg_rgb[2], 0.78],
            );
            self.push_quad(
                [bx + 18.0, by + 18.0, 4.0, banner_h - 36.0],
                [0.0, 0.0, 0.0, 0.0],
                [accent_rgb[0], accent_rgb[1], accent_rgb[2], 0.96],
                0.0,
            );
            self.push_sized_clipped_text(
                &title.game_title,
                [bx + 34.0, by + 16.0, banner_w - 50.0, 46.0],
                2.0,
                4.0,
                28.0,
                34.0,
                [1.0, 1.0, 1.0, 1.0],
                false,
            );
            if !title.subtitle.is_empty() {
                self.push_sized_clipped_text(
                    &title.subtitle,
                    [bx + 36.0, by + 66.0, banner_w - 52.0, 32.0],
                    2.0,
                    4.0,
                    15.5,
                    20.0,
                    [0.86, 0.89, 0.96, 0.92],
                    false,
                );
            }

            let btn_rects = compute_title_button_rects(title.buttons.len(), w, h);
            for (idx, ((label, enabled), rect)) in
                title.buttons.iter().zip(btn_rects.iter()).enumerate()
            {
                let hov = *enabled && title.hovered_button == Some(idx);
                let bg = if !*enabled {
                    [dlg_bg_rgb[0], dlg_bg_rgb[1], dlg_bg_rgb[2], 0.48]
                } else if hov {
                    [accent_rgb[0], accent_rgb[1], accent_rgb[2], 0.92]
                } else {
                    [dlg_bg_rgb[0], dlg_bg_rgb[1], dlg_bg_rgb[2], 0.84]
                };
                self.push_glass_panel(*rect, 11.0, if hov { 0.34 } else { 0.22 }, bg);
                self.push_sized_clipped_text(
                    label,
                    *rect,
                    14.0,
                    11.0,
                    16.5,
                    22.0,
                    if *enabled {
                        [1.0, 1.0, 1.0, 1.0]
                    } else {
                        [0.62, 0.65, 0.72, 0.65]
                    },
                    true,
                );
            }
        }

        // 11. 6 槽位可视化存档 / 读档网格弹层（Save / Load Grid）
        if let Some(sl) = &state.save_load_overlay {
            self.push_quad(
                [0.0, 0.0, w, h],
                [0.0, 0.0, 0.0, 0.0],
                [0.04, 0.05, 0.09, 0.88],
                0.0,
            );
            let modal_w = (w * 0.80).clamp(580.0, 960.0);
            let modal_h = (h * 0.78).clamp(420.0, 560.0);
            let mx = (w - modal_w) * 0.5;
            let my = (h - modal_h) * 0.5;
            self.push_glass_panel(
                [mx, my, modal_w, modal_h],
                16.0,
                0.28,
                [dlg_bg_rgb[0], dlg_bg_rgb[1], dlg_bg_rgb[2], 0.95],
            );
            self.push_sized_clipped_text(
                &sl.title,
                [mx + 22.0, my + 16.0, modal_w * 0.45, 34.0],
                4.0,
                6.0,
                17.5,
                22.0,
                [0.98, 0.98, 1.0, 1.0],
                false,
            );

            let rects = compute_save_load_rects(w, h);
            // 顶部模式切换页签（0 = 存档，1 = 读档）
            for (tab_idx, tab_label, active) in [
                (0usize, sl.save_tab_label.as_str(), sl.save_mode),
                (1usize, sl.load_tab_label.as_str(), !sl.save_mode),
            ] {
                if let Some(&r) = rects.get(tab_idx) {
                    let hov = sl.hovered_item == Some(tab_idx);
                    let bg = if active {
                        [accent_rgb[0], accent_rgb[1], accent_rgb[2], 0.92]
                    } else if hov {
                        [0.24, 0.28, 0.37, 0.90]
                    } else {
                        [0.14, 0.17, 0.24, 0.85]
                    };
                    self.push_glass_panel(r, 8.0, 0.24, bg);
                    self.push_sized_clipped_text(
                        tab_label,
                        r,
                        8.0,
                        6.0,
                        14.5,
                        18.0,
                        [1.0, 1.0, 1.0, 1.0],
                        true,
                    );
                }
            }

            // 2×3 存档槽位卡片（索引 2..=7）
            for (slot_i, card) in sl.slots.iter().take(6).enumerate() {
                let item_idx = 2 + slot_i;
                if let Some(&r) = rects.get(item_idx) {
                    let hov = sl.hovered_item == Some(item_idx);
                    let actionable = sl.save_mode || card.occupied;
                    let bg = if hov && actionable {
                        [0.22, 0.26, 0.36, 0.95]
                    } else if card.occupied {
                        [0.13, 0.16, 0.23, 0.90]
                    } else {
                        [0.09, 0.11, 0.16, 0.78]
                    };
                    self.push_glass_panel(r, 11.0, if hov && actionable { 0.36 } else { 0.20 }, bg);
                    // 左侧槽位状态色条
                    self.push_quad(
                        [r[0] + 6.0, r[1] + 10.0, 3.5, (r[3] - 20.0).max(12.0)],
                        [0.0, 0.0, 0.0, 0.0],
                        if card.occupied {
                            [accent_rgb[0], accent_rgb[1], accent_rgb[2], 0.95]
                        } else {
                            [0.42, 0.46, 0.56, 0.45]
                        },
                        0.0,
                    );
                    self.push_sized_clipped_text(
                        &card.header,
                        [r[0] + 16.0, r[1] + 8.0, r[2] - 24.0, 26.0],
                        2.0,
                        2.0,
                        14.5,
                        18.0,
                        [1.0, 0.96, 0.98, 1.0],
                        false,
                    );
                    self.push_sized_clipped_text(
                        &card.summary,
                        [
                            r[0] + 16.0,
                            r[1] + 36.0,
                            r[2] - 24.0,
                            (r[3] - 66.0).max(24.0),
                        ],
                        2.0,
                        2.0,
                        13.5,
                        18.0,
                        if card.occupied {
                            [dlg_text_rgb[0], dlg_text_rgb[1], dlg_text_rgb[2], 0.90]
                        } else {
                            [0.60, 0.64, 0.72, 0.70]
                        },
                        false,
                    );
                    if !card.timestamp_label.is_empty() {
                        self.push_sized_clipped_text(
                            &card.timestamp_label,
                            [r[0] + 16.0, r[1] + r[3] - 26.0, r[2] - 24.0, 20.0],
                            2.0,
                            1.0,
                            12.0,
                            16.0,
                            [0.72, 0.76, 0.84, 0.80],
                            false,
                        );
                    }
                }
            }

            // 底部关闭按钮（索引 8）
            if let Some(&r_close) = rects.get(8) {
                let hov = sl.hovered_item == Some(8);
                let bg = if hov {
                    [accent_rgb[0], accent_rgb[1], accent_rgb[2], 0.92]
                } else {
                    [0.16, 0.19, 0.26, 0.88]
                };
                self.push_glass_panel(r_close, 9.0, 0.24, bg);
                self.push_sized_clipped_text(
                    &sl.close_label,
                    r_close,
                    8.0,
                    8.0,
                    15.0,
                    20.0,
                    [1.0, 1.0, 1.0, 1.0],
                    true,
                );
            }
        }

        // 12. 局内系统设置与退出菜单弹层（含音量/自动速度/打字机速度调节、语言热切、继续/返回标题/退出游戏）
        if let Some(settings) = &state.settings_overlay {
            self.push_quad(
                [0.0, 0.0, w, h],
                [0.0, 0.0, 0.0, 0.0],
                [0.04, 0.05, 0.08, 0.86],
                0.0,
            );
            let modal_w = (w * 0.56).clamp(440.0, 660.0);
            let modal_h = 456.0;
            let mx = (w - modal_w) * 0.5;
            let my = (h - modal_h) * 0.5;
            let modal_rect = [mx, my, modal_w, modal_h];
            self.push_glass_panel(
                modal_rect,
                16.0,
                0.28,
                [dlg_bg_rgb[0], dlg_bg_rgb[1], dlg_bg_rgb[2], 0.95],
            );

            let title_rect = [mx + 20.0, my + 16.0, modal_w - 40.0, 34.0];
            self.push_sized_clipped_text(
                &settings.title,
                title_rect,
                4.0,
                5.0,
                17.5,
                22.0,
                [0.98, 0.98, 1.0, 1.0],
                false,
            );
            self.push_quad(
                [mx + 20.0, my + 54.0, modal_w - 40.0, 1.5],
                [0.0, 0.0, 0.0, 0.0],
                [accent_rgb[0], accent_rgb[1], accent_rgb[2], 0.65],
                0.0,
            );

            let btn_rects = compute_settings_button_rects(w, h);
            // 渲染 5 行数值调节项（主音量 / BGM / 语音音效 / 自动间隔 / 文字速度）
            for (row_idx, (label, val_text)) in settings.value_rows.iter().take(5).enumerate() {
                let ry = my + 72.0 + (row_idx as f32) * 46.0;
                let label_rect = [mx + 26.0, ry, modal_w * 0.44, 34.0];
                self.push_sized_clipped_text(
                    label,
                    label_rect,
                    2.0,
                    7.0,
                    15.5,
                    20.0,
                    [dlg_text_rgb[0], dlg_text_rgb[1], dlg_text_rgb[2], 0.92],
                    false,
                );

                let minus_idx = row_idx * 2;
                let plus_idx = row_idx * 2 + 1;
                if let (Some(&r_minus), Some(&r_plus)) =
                    (btn_rects.get(minus_idx), btn_rects.get(plus_idx))
                {
                    for (b_idx, b_rect, sym) in [(minus_idx, r_minus, "-"), (plus_idx, r_plus, "+")]
                    {
                        let hov = settings.hovered_button == Some(b_idx);
                        let bg = if hov {
                            [accent_rgb[0], accent_rgb[1], accent_rgb[2], 0.90]
                        } else {
                            [0.18, 0.21, 0.28, 0.88]
                        };
                        self.push_glass_panel(b_rect, 7.0, 0.22, bg);
                        self.push_sized_clipped_text(
                            sym,
                            b_rect,
                            2.0,
                            5.0,
                            16.0,
                            20.0,
                            [1.0, 1.0, 1.0, 1.0],
                            true,
                        );
                    }
                    let val_rect = [
                        r_minus[0] + r_minus[2] + 6.0,
                        ry,
                        (r_plus[0] - (r_minus[0] + r_minus[2]) - 12.0).max(40.0),
                        34.0,
                    ];
                    self.push_sized_clipped_text(
                        val_text,
                        val_rect,
                        2.0,
                        7.0,
                        15.0,
                        20.0,
                        [0.96, 0.97, 1.0, 1.0],
                        true,
                    );
                }
            }

            // 第 6 行：语言切换
            let lang_y = my + 72.0 + 5.0 * 46.0;
            self.push_sized_clipped_text(
                &settings.language_label,
                [mx + 26.0, lang_y, modal_w * 0.44, 34.0],
                2.0,
                7.0,
                15.5,
                20.0,
                [dlg_text_rgb[0], dlg_text_rgb[1], dlg_text_rgb[2], 0.92],
                false,
            );
            if let Some(&r_lang) = btn_rects.get(10) {
                let hov = settings.hovered_button == Some(10);
                let bg = if hov {
                    [accent_rgb[0], accent_rgb[1], accent_rgb[2], 0.90]
                } else {
                    [0.18, 0.21, 0.28, 0.88]
                };
                self.push_glass_panel(r_lang, 8.0, 0.22, bg);
                self.push_sized_clipped_text(
                    &settings.language_button,
                    r_lang,
                    6.0,
                    7.0,
                    14.5,
                    18.0,
                    [1.0, 1.0, 1.0, 1.0],
                    true,
                );
            }

            // 底部 3 个主操作按钮：继续游戏 / 返回标题 / 退出游戏
            let action_specs = [
                (11usize, settings.resume_button.as_str(), false),
                (12usize, settings.restart_button.as_str(), false),
                (13usize, settings.quit_button.as_str(), true),
            ];
            for (b_idx, text, is_danger) in action_specs {
                if let Some(&r) = btn_rects.get(b_idx) {
                    let hov = settings.hovered_button == Some(b_idx);
                    let bg = if is_danger {
                        if hov {
                            [0.95, 0.24, 0.30, 0.96]
                        } else {
                            [
                                accent_rgb[0] * 0.88,
                                accent_rgb[1] * 0.88,
                                accent_rgb[2] * 0.88,
                                0.90,
                            ]
                        }
                    } else if hov {
                        [0.26, 0.30, 0.39, 0.94]
                    } else {
                        [0.16, 0.19, 0.26, 0.88]
                    };
                    self.push_glass_panel(r, 9.0, 0.26, bg);
                    self.push_sized_clipped_text(
                        text,
                        r,
                        8.0,
                        9.0,
                        15.0,
                        20.0,
                        [1.0, 1.0, 1.0, 1.0],
                        true,
                    );
                }
            }
        }

        // 统一将本帧新增的全部字形（对话框 + 分支选项 + HUD + 进度树）上传到 GPU 持久化图集
        let (_was_cleared, uploads) = self.typography.drain_pending_uploads();
        for item in uploads {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.gpu.atlas_texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: item.x,
                        y: item.y,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &item.rgba_bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(item.width * RGBA_BYTES_PER_PIXEL),
                    rows_per_image: Some(item.height),
                },
                wgpu::Extent3d {
                    width: item.width,
                    height: item.height,
                    depth_or_array_layers: 1,
                },
            );
        }

        let uniforms = StageUniforms {
            viewport_size: [w, h],
            _padding: [0.0, 0.0],
        };
        self.queue
            .write_buffer(&self.gpu.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));

        if !self.instance_scratch.is_empty() {
            self.queue.write_buffer(
                &self.gpu.instance_buffer,
                0,
                bytemuck::cast_slice(&self.instance_scratch),
            );
        }

        self.instance_scratch.len() as u32
    }

    #[allow(clippy::too_many_arguments)]
    fn push_sized_clipped_text(
        &mut self,
        text: &str,
        rect: [f32; 4],
        pad_x: f32,
        pad_y: f32,
        font_size_px: f32,
        line_height_px: f32,
        color: [f32; 4],
        center_x: bool,
    ) {
        let avail_w = (rect[2] - pad_x * 2.0).max(16.0);
        let avail_h = (rect[3] - pad_y * 2.0).max(14.0);
        self.typography.shape_ephemeral_sized_into(
            text,
            rect[0] + pad_x,
            rect[1] + pad_y,
            font_size_px,
            line_height_px,
            avail_w as u32,
            avail_h,
            &mut self.ephemeral_glyphs_scratch,
        );

        let shift_x = if center_x && !self.ephemeral_glyphs_scratch.is_empty() {
            let min_x = self
                .ephemeral_glyphs_scratch
                .iter()
                .map(|g| g.screen_x)
                .fold(f32::INFINITY, f32::min);
            let max_x = self
                .ephemeral_glyphs_scratch
                .iter()
                .map(|g| g.screen_x + g.width_px)
                .fold(f32::NEG_INFINITY, f32::max);
            let text_w = (max_x - min_x).max(0.0);
            ((rect[0] + (rect[2] - text_w) * 0.5) - min_x).max(0.0)
        } else {
            0.0
        };

        let clip_right = rect[0] + rect[2] - 2.0;
        let clip_bottom = rect[1] + rect[3] - 2.0;
        let glyph_start = self.instance_scratch.len() as u32;
        for &g in &self.ephemeral_glyphs_scratch {
            if self.instance_scratch.len() >= MAX_STAGE_QUADS {
                break;
            }
            let gx = g.screen_x + shift_x;
            let gy = g.screen_y;
            if gx < rect[0] + 1.0
                || gx + g.width_px > clip_right
                || gy < rect[1] + 1.0
                || gy + g.height_px > clip_bottom
            {
                continue;
            }
            self.instance_scratch.push(QuadInstance {
                rect_px: [gx, gy, g.width_px, g.height_px],
                uv_rect: [g.u0, g.v0, g.u_width, g.v_height],
                color,
                mode: 1.0,
            });
        }
        let glyph_end = self.instance_scratch.len() as u32;
        self.record_atlas_range(glyph_start, glyph_end);
    }

    fn push_glass_panel(
        &mut self,
        rect_px: [f32; 4],
        radius_px: f32,
        rim_strength: f32,
        color: [f32; 4],
    ) {
        self.push_quad(rect_px, [radius_px, rim_strength, 0.0, 0.0], color, 4.0);
    }

    fn push_quad(&mut self, rect_px: [f32; 4], uv_rect: [f32; 4], color: [f32; 4], mode: f32) {
        if self.instance_scratch.len() < MAX_STAGE_QUADS {
            let idx = self.instance_scratch.len() as u32;
            self.instance_scratch.push(QuadInstance {
                rect_px,
                uv_rect,
                color,
                mode,
            });
            self.record_atlas_range(idx, idx + 1);
        }
    }

    fn push_textured_quad(&mut self, slot_idx: usize, rect_px: [f32; 4], color: [f32; 4]) {
        if self.instance_scratch.len() < MAX_STAGE_QUADS {
            let instance_idx = self.instance_scratch.len() as u32;
            self.instance_scratch.push(QuadInstance {
                rect_px,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                color,
                mode: 1.0,
            });
            self.draw_runs_scratch.push(StageDrawRun::TexturedQuad {
                slot_idx,
                instance_idx,
            });
        }
    }

    fn record_atlas_range(&mut self, start: u32, end: u32) {
        if start >= end {
            return;
        }
        if let Some(StageDrawRun::AtlasBatch { end: prev_end, .. }) =
            self.draw_runs_scratch.last_mut()
            && *prev_end == start
        {
            *prev_end = end;
            return;
        }
        self.draw_runs_scratch
            .push(StageDrawRun::AtlasBatch { start, end });
    }

    fn encode_stage_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        instance_count: u32,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("avg-stage-main-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });

        if instance_count > 0 {
            pass.set_pipeline(&self.gpu.pipeline);
            pass.set_vertex_buffer(0, self.gpu.instance_buffer.slice(..));
            for &run in &self.draw_runs_scratch {
                match run {
                    StageDrawRun::AtlasBatch { start, end } => {
                        pass.set_bind_group(0, &self.gpu.bind_group, &[]);
                        pass.draw(0..6, start..end);
                    }
                    StageDrawRun::TexturedQuad {
                        slot_idx,
                        instance_idx,
                    } => {
                        if let Some(bg) = self.texture_cache.bind_group(slot_idx) {
                            pass.set_bind_group(0, bg, &[]);
                            pass.draw(0..6, instance_idx..(instance_idx + 1));
                        }
                    }
                }
            }
        }
    }

    fn encode_post_pass(&self, encoder: &mut wgpu::CommandEncoder, final_view: &wgpu::TextureView) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("avg-stage-post-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: final_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });

        pass.set_pipeline(&self.gpu.post_pipeline);
        pass.set_bind_group(0, &self.gpu.post_target.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// 计算主标题画面右侧/居中毛玻璃菜单各按钮的物理像素矩形 `[x, y, width, height]`。
pub fn compute_title_button_rects(count: usize, w: f32, h: f32) -> Vec<[f32; 4]> {
    if count == 0 {
        return Vec::new();
    }
    let btn_w = (w * 0.23).clamp(210.0, 290.0);
    let btn_h = 46.0;
    let gap = 12.0;
    let total_h = (count as f32) * btn_h + ((count.saturating_sub(1)) as f32) * gap;
    let x = (w - btn_w - (w * 0.07).clamp(28.0, 96.0)).max(24.0);
    let start_y = (h - total_h - (h * 0.10).clamp(36.0, 84.0)).max(120.0);
    (0..count)
        .map(|i| [x, start_y + (i as f32) * (btn_h + gap), btn_w, btn_h])
        .collect()
}

/// 计算 6 槽位可视化存档/读档弹层内 9 个交互区矩形：
/// `0` 存档页签、`1` 读档页签、`2..=7` 六张 2×3 槽位卡片、`8` 关闭按钮。
pub fn compute_save_load_rects(w: f32, h: f32) -> Vec<[f32; 4]> {
    let modal_w = (w * 0.80).clamp(580.0, 960.0);
    let modal_h = (h * 0.78).clamp(420.0, 560.0);
    let mx = (w - modal_w) * 0.5;
    let my = (h - modal_h) * 0.5;

    let mut rects = Vec::with_capacity(9);
    let tab_w = 104.0;
    let tab_h = 32.0;
    let tab_y = my + 16.0;
    rects.push([
        mx + modal_w - 22.0 - tab_w * 2.0 - 10.0,
        tab_y,
        tab_w,
        tab_h,
    ]);
    rects.push([mx + modal_w - 22.0 - tab_w, tab_y, tab_w, tab_h]);

    let grid_x = mx + 22.0;
    let grid_y = my + 64.0;
    let grid_w = modal_w - 44.0;
    let grid_h = modal_h - 128.0;
    let cols = 3usize;
    let rows = 2usize;
    let gap_x = 14.0;
    let gap_y = 14.0;
    let card_w = (grid_w - gap_x * ((cols - 1) as f32)) / (cols as f32);
    let card_h = (grid_h - gap_y * ((rows - 1) as f32)) / (rows as f32);

    for r in 0..rows {
        for c in 0..cols {
            rects.push([
                grid_x + (c as f32) * (card_w + gap_x),
                grid_y + (r as f32) * (card_h + gap_y),
                card_w,
                card_h,
            ]);
        }
    }

    let close_w = 148.0;
    rects.push([
        mx + (modal_w - close_w) * 0.5,
        my + modal_h - 50.0,
        close_w,
        36.0,
    ]);
    rects
}

/// 计算系统设置弹层内 14 个交互按钮的物理像素矩形 `[x, y, width, height]`（供渲染与鼠标点击命中共享）。
/// 索引约定：`0..=9` 为 5 行数值的 `-`/`+`，`10` 为语言切换，`11` 继续游戏，`12` 返回标题，`13` 退出游戏。
pub fn compute_settings_button_rects(w: f32, h: f32) -> Vec<[f32; 4]> {
    let modal_w = (w * 0.56).clamp(440.0, 660.0);
    let modal_h = 456.0;
    let mx = (w - modal_w) * 0.5;
    let my = (h - modal_h) * 0.5;

    let mut rects = Vec::with_capacity(14);
    let ctrl_right = mx + modal_w - 26.0;
    let plus_x = ctrl_right - 36.0;
    let minus_x = ctrl_right - 148.0;

    for row in 0..5 {
        let ry = my + 72.0 + (row as f32) * 46.0;
        rects.push([minus_x, ry, 36.0, 32.0]);
        rects.push([plus_x, ry, 36.0, 32.0]);
    }

    let lang_y = my + 72.0 + 5.0 * 46.0;
    rects.push([minus_x, lang_y, 148.0, 32.0]);

    let footer_y = my + modal_h - 56.0;
    let gap = 14.0;
    let btn_w = (modal_w - 52.0 - gap * 2.0) / 3.0;
    for i in 0..3 {
        rects.push([
            mx + 26.0 + (i as f32) * (btn_w + gap),
            footer_y,
            btn_w,
            38.0,
        ]);
    }
    rects
}

/// 计算底部快捷 HUD 工具栏各按钮的物理像素矩形 `[x, y, width, height]`，供渲染器与鼠标点击共享。
pub fn compute_hud_button_rects(count: usize, w: f32, h: f32) -> Vec<[f32; 4]> {
    if count == 0 {
        return Vec::new();
    }
    let btn_w = (w * 0.068).clamp(68.0, 90.0);
    let btn_h = 30.0;
    let gap = 7.0;
    let total_w = (count as f32) * btn_w + ((count.saturating_sub(1)) as f32) * gap;
    let start_x = (w - w * 0.05 - total_w).max(12.0);
    let y = (h - btn_h - 10.0).max(8.0);
    (0..count)
        .map(|i| [start_x + (i as f32) * (btn_w + gap), y, btn_w, btn_h])
        .collect()
}

/// 计算局内剧情进度树（Flowchart Tree）每个节点卡片的物理像素矩形 `[x, y, width, height]`。
pub fn compute_progress_tree_node_rects(
    nodes: &[ProgressTreeNode],
    w: f32,
    h: f32,
) -> Vec<[f32; 4]> {
    let node_w = (w * 0.18).clamp(160.0, 240.0);
    let node_h = 58.0;
    let stride_x = node_w + (w * 0.05).clamp(40.0, 84.0);
    let stride_y = node_h + (h * 0.06).clamp(32.0, 56.0);
    let origin_x = 48.0;
    let origin_y = 104.0;

    nodes
        .iter()
        .map(|n| {
            [
                origin_x + (n.depth as f32) * stride_x,
                origin_y + (n.row as f32) * stride_y,
                node_w,
                node_h,
            ]
        })
        .collect()
}

/// 计算舞台中央分支选项按钮的物理像素矩形 `[x, y, width, height]`，供渲染器与鼠标点击命中检测共享。
pub fn compute_choice_button_rects(option_count: usize, w: f32, h: f32) -> Vec<[f32; 4]> {
    if option_count == 0 {
        return Vec::new();
    }
    let btn_w = (w * 0.56).clamp(240.0, 760.0);
    let btn_h = (h * 0.082).clamp(44.0, 62.0);
    let gap = (h * 0.022).clamp(10.0, 18.0);
    let total_h = (option_count as f32) * btn_h + ((option_count.saturating_sub(1)) as f32) * gap;
    let start_x = (w - btn_w) * 0.5;
    let start_y = ((h * 0.62) - total_h).max(h * 0.14) * 0.5 + h * 0.08;

    (0..option_count)
        .map(|i| [start_x, start_y + (i as f32) * (btn_h + gap), btn_w, btn_h])
        .collect()
}

fn parse_hex_rgb(hex: &str, fallback: [f32; 3]) -> [f32; 3] {
    let trimmed = hex.trim().trim_start_matches('#');
    if trimmed.len() < 6 {
        return fallback;
    }
    let Ok(r) = u8::from_str_radix(&trimmed[0..2], 16) else {
        return fallback;
    };
    let Ok(g) = u8::from_str_radix(&trimmed[2..4], 16) else {
        return fallback;
    };
    let Ok(b) = u8::from_str_radix(&trimmed[4..6], 16) else {
        return fallback;
    };
    [
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
    ]
}

fn compute_dialogue_rect(style: DialogueStyleKind, w: f32, h: f32) -> (f32, f32, f32, f32) {
    match style {
        DialogueStyleKind::BottomAdv | DialogueStyleKind::HandwrittenNote => {
            let m = w * 0.05;
            (m, h * 0.66, (w - m * 2.0).max(64.0), (h * 0.24).max(48.0))
        }
        DialogueStyleKind::CinematicCentered => {
            let m = w * 0.14;
            (m, h * 0.78, (w - m * 2.0).max(64.0), (h * 0.14).max(40.0))
        }
        DialogueStyleKind::ComicBubble => (
            w * 0.12,
            h * 0.14,
            (w * 0.42).max(64.0),
            (h * 0.24).max(48.0),
        ),
        DialogueStyleKind::FullScreenNvl => {
            let m = w * 0.08;
            (m, h * 0.08, (w - m * 2.0).max(64.0), (h * 0.84).max(64.0))
        }
    }
}
