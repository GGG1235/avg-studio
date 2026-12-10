//! `wgpu` 硬件加速 2D 舞台渲染器（含多层视差、GPU 环境粒子、单 Pass 融合滤镜/转场及零开销恒等旁路）。

use crate::StageState;
use crate::particles::emit_particles_into_scratch;
use crate::pipeline::{
    MAX_STAGE_QUADS, PostProcessUniforms, QuadInstance, StageGpuResources, StageUniforms,
    allocate_post_target, create_stage_gpu_resources,
};
use crate::texture_cache::{DEFAULT_VRAM_BUDGET_BYTES, GpuTextureCache, TextureCacheError};
use crate::typography::{PositionedGlyph, TypographyAtlas};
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
        self.frame_counter = self.frame_counter.wrapping_add(1);
        let time_sec = (self.frame_counter as f32) / 60.0;
        let instance_count = self.prepare_gpu_buffers(state, time_sec);

        // 严格遵守性能规范 9.2：全部 22 项滤镜处于恒等值且无激活转场时，直接向最终目标单 Pass 渲染，0 额外开销。
        let needs_post_pass =
            !state.camera_filters.is_identity() || state.active_transition.is_some();

        if !needs_post_pass {
            self.encode_stage_pass(encoder, final_view, instance_count);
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
        self.encode_post_pass(encoder, final_view);
    }

    fn prepare_gpu_buffers(&mut self, state: &StageState, time_sec: f32) -> u32 {
        let w = self.width as f32;
        let h = self.height as f32;
        let zoom = state.camera_zoom.max(0.2);
        let cam_dx = state.camera_offset[0];
        let cam_dy = state.camera_offset[1];

        self.instance_scratch.clear();
        self.draw_runs_scratch.clear();

        // 1. 多层视差复合背景与基础场景（已加载真实贴图时直出 GPU 纹理，否则退回色块占位）
        if let Some(bg_uri) = state.background_uri.as_deref()
            && let Some(slot_idx) = self.texture_cache.touch_slot(bg_uri)
        {
            self.push_textured_quad(
                slot_idx,
                [-cam_dx, -cam_dy, w * zoom, h * zoom],
                [1.0, 1.0, 1.0, 1.0],
            );
        } else {
            let bg_color = if state.background_scene_id.is_some() {
                [0.10, 0.16, 0.26, 1.0]
            } else {
                [0.05, 0.06, 0.08, 1.0]
            };
            self.push_quad([0.0, 0.0, w, h], [0.0, 0.0, 0.0, 0.0], bg_color, 0.0);
        }

        for (layer_idx, layer) in state.parallax_layers.iter().enumerate() {
            let parallax_x =
                state.mouse_norm_offset[0] * state.mouse_parallax_amplitude * layer.parallax_factor;
            let parallax_y =
                state.mouse_norm_offset[1] * state.mouse_parallax_amplitude * layer.parallax_factor;
            if let Some(slot_idx) = self.texture_cache.touch_slot(&layer.image_uri) {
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

        // 2. 在场角色立绘（应用说话人焦点规则自动高亮/压暗及缩放；已上传纹理时按原始宽高比渲染）
        let active_speaker = state.dialogue.as_ref().and_then(|d| d.speaker.as_deref());
        for portrait in &state.portraits {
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

            let total_scale = portrait.scale * focus_scale * zoom;
            let ph = h * 0.72 * total_scale;
            if let Some(slot_idx) = self.texture_cache.touch_slot(&portrait.portrait_uri) {
                let aspect = self
                    .texture_cache
                    .dimensions(slot_idx)
                    .map_or(0.55, |(tw, th)| (tw as f32) / (th.max(1) as f32));
                let pw = ph * aspect;
                let px = (portrait.x_percent / 100.0) * w - pw * 0.5 - cam_dx;
                let py = (portrait.y_percent / 100.0) * h - ph * 0.5 - cam_dy;
                self.push_textured_quad(
                    slot_idx,
                    [px, py, pw, ph],
                    [dim_mult, dim_mult, dim_mult, 1.0],
                );
            } else {
                let pw = w * 0.22 * total_scale;
                let px = (portrait.x_percent / 100.0) * w - pw * 0.5 - cam_dx;
                let py = (portrait.y_percent / 100.0) * h - ph * 0.5 - cam_dy;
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

        // 4.5 画面漂浮文字演出（章节标题、地点字幕等）
        for ft in &state.floating_texts {
            let fx = (ft.x_percent / 100.0) * w - 180.0;
            let fy = (ft.y_percent / 100.0) * h - 22.0;
            self.push_quad(
                [fx.max(12.0), fy.max(12.0), 360.0, 44.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.08, 0.09, 0.13, 0.78],
                0.0,
            );
            self.typography.shape_ephemeral_into(
                &ft.text,
                (fx + 18.0).max(24.0),
                (fy + 8.0).max(18.0),
                324,
                &mut self.ephemeral_glyphs_scratch,
            );
            let glyph_start = self.instance_scratch.len() as u32;
            for &g in &self.ephemeral_glyphs_scratch {
                if self.instance_scratch.len() >= MAX_STAGE_QUADS {
                    break;
                }
                self.instance_scratch.push(QuadInstance {
                    rect_px: [g.screen_x, g.screen_y, g.width_px, g.height_px],
                    uv_rect: [g.u0, g.v0, g.u_width, g.v_height],
                    color: [0.98, 0.96, 0.90, 1.0],
                    mode: 1.0,
                });
            }
            let glyph_end = self.instance_scratch.len() as u32;
            self.record_atlas_range(glyph_start, glyph_end);
        }

        // 5. Visual UI 主题化对话框（仅在非演出段锁定隐藏态时显示）与 `cosmic-text` 字形图集
        let hide_hud = state
            .active_performance
            .as_ref()
            .is_some_and(|seg| !seg.paused);
        if !hide_hud && let Some(dlg) = &state.dialogue {
            let (box_color, text_color) = state.active_theme.stage_palette();
            let (box_x, box_y, box_w, box_h) = compute_dialogue_rect(state.dialogue_style, w, h);
            self.push_quad(
                [box_x, box_y, box_w, box_h],
                [0.0, 0.0, 0.0, 0.0],
                box_color,
                0.0,
            );
            // 顶部珊瑚红细高光条，增强现代视觉小说对话框层次感
            self.push_quad(
                [box_x, box_y, box_w, 3.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.95, 0.36, 0.40, 0.92],
                0.0,
            );

            self.display_line_scratch.clear();
            if let Some(spk) = &dlg.speaker
                && !spk.is_empty()
            {
                let _ = write!(&mut self.display_line_scratch, "[{spk}] ");
            }
            self.display_line_scratch.push_str(&dlg.text);

            let text_pad = 24.0;
            let shaped = self.typography.shape_or_reuse(
                &self.display_line_scratch,
                box_x + text_pad,
                box_y + text_pad,
                (box_w - text_pad * 2.0).max(32.0) as u32,
            );

            let speaker_prefix_len = dlg.speaker.as_ref().map_or(0, |s| {
                if s.is_empty() {
                    0
                } else {
                    s.chars().count() + 3
                }
            });
            let visible_limit = (speaker_prefix_len + dlg.revealed_glyphs).min(shaped.len());

            let glyph_start = self.instance_scratch.len() as u32;
            for &g in shaped.iter().take(visible_limit) {
                if self.instance_scratch.len() >= MAX_STAGE_QUADS {
                    break;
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
        }

        // 6. 交互式分支选项卡片（支持鼠标悬停珊瑚红高亮与键盘数字键 1..9 快捷提示）
        if !hide_hud && !state.active_choices.is_empty() {
            let rects = compute_choice_button_rects(state.active_choices.len(), w, h);
            for (idx, (choice, rect)) in state.active_choices.iter().zip(rects.iter()).enumerate() {
                let is_hovered = state.hovered_choice == Some(idx) && choice.enabled;
                let bg_rgba = if !choice.enabled {
                    [0.12, 0.13, 0.16, 0.65]
                } else if is_hovered {
                    [0.32, 0.14, 0.18, 0.96]
                } else {
                    [0.10, 0.11, 0.15, 0.90]
                };
                let accent_rgba = if is_hovered {
                    [1.0, 0.42, 0.46, 1.0]
                } else {
                    [0.88, 0.34, 0.38, 0.85]
                };
                let label_rgba = if choice.enabled {
                    [0.96, 0.97, 0.99, 1.0]
                } else {
                    [0.55, 0.58, 0.64, 0.85]
                };

                // 选项卡片底板 + 左侧强调色竖条
                self.push_quad(*rect, [0.0, 0.0, 0.0, 0.0], bg_rgba, 0.0);
                self.push_quad(
                    [rect[0], rect[1], 5.0, rect[3]],
                    [0.0, 0.0, 0.0, 0.0],
                    accent_rgba,
                    0.0,
                );

                self.display_line_scratch.clear();
                let _ = write!(
                    &mut self.display_line_scratch,
                    "[{}] {}",
                    idx + 1,
                    choice.label
                );
                self.typography.shape_ephemeral_into(
                    &self.display_line_scratch,
                    rect[0] + 22.0,
                    rect[1] + 10.0,
                    (rect[2] - 36.0).max(48.0) as u32,
                    &mut self.ephemeral_glyphs_scratch,
                );

                let glyph_start = self.instance_scratch.len() as u32;
                for &g in &self.ephemeral_glyphs_scratch {
                    if self.instance_scratch.len() >= MAX_STAGE_QUADS {
                        break;
                    }
                    self.instance_scratch.push(QuadInstance {
                        rect_px: [g.screen_x, g.screen_y, g.width_px, g.height_px],
                        uv_rect: [g.u0, g.v0, g.u_width, g.v_height],
                        color: label_rgba,
                        mode: 1.0,
                    });
                }
                let glyph_end = self.instance_scratch.len() as u32;
                self.record_atlas_range(glyph_start, glyph_end);
            }
        }

        // 统一将本帧新增的全部字形（对话框 + 分支选项）上传到 GPU 持久化图集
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

fn compute_dialogue_rect(style: DialogueStyleKind, w: f32, h: f32) -> (f32, f32, f32, f32) {
    match style {
        DialogueStyleKind::BottomAdv | DialogueStyleKind::HandwrittenNote => {
            let m = w * 0.05;
            (m, h * 0.68, (w - m * 2.0).max(64.0), (h * 0.26).max(48.0))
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
