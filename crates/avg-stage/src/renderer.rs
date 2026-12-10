//! `wgpu` 硬件加速 2D 舞台渲染器（同时支持原生 `HWND` / `NSView` 表面直通与无头离屏测试渲染）。
//!
//! 设计要点：
//! 1. 预分配定长 GPU 实例缓冲、CPU 实例暂存 `Vec` 与文本拼接复用 `String`，使每帧 `render_surface_frame` 保持零堆分配。
//! 2. 背景层、角色立绘、对话框半透明底板以及 `cosmic-text` 图集字形合并为单次实例化绘制（1 次 DrawCall）。

use crate::StageState;
use crate::pipeline::{
    MAX_STAGE_QUADS, QuadInstance, StageGpuResources, StageUniforms, create_stage_gpu_resources,
};
use crate::typography::TypographyAtlas;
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

/// 包装外部宿主传入的原生窗口句柄以安全创建 `'static` 生命周期的 `wgpu::Surface`。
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

/// 跨平台 `wgpu` 舞台渲染核心。
pub struct StageGpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: Option<wgpu::Surface<'static>>,
    surface_config: Option<wgpu::SurfaceConfiguration>,
    target_format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    gpu: StageGpuResources,
    typography: TypographyAtlas,
    instance_scratch: Vec<QuadInstance>,
    display_line_scratch: String,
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

        let target_format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let gpu = create_stage_gpu_resources(&device, target_format);
        Ok(Self {
            device,
            queue,
            surface: None,
            surface_config: None,
            target_format,
            width: width.max(1),
            height: height.max(1),
            gpu,
            typography: TypographyAtlas::new_with_system_fallback(),
            instance_scratch: Vec::with_capacity(MAX_STAGE_QUADS),
            display_line_scratch: String::with_capacity(512),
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

        let gpu = create_stage_gpu_resources(&device, format);
        Ok(Self {
            device,
            queue,
            surface: Some(surface),
            surface_config: Some(config),
            target_format: format,
            width,
            height,
            gpu,
            typography: TypographyAtlas::new_with_system_fallback(),
            instance_scratch: Vec::with_capacity(MAX_STAGE_QUADS),
            display_line_scratch: String::with_capacity(512),
        })
    }

    /// 调整渲染视口物理像素尺寸并重配交换链。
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
    }

    /// 将当前 `StageState` 渲染并提交到绑定的原生窗口表面（单次 DrawCall，零每帧堆分配）。
    pub fn render_surface_frame(&mut self, state: &StageState) -> Result<(), StageRenderError> {
        let Some(surface) = &self.surface else {
            return Ok(());
        };
        let frame = surface
            .get_current_texture()
            .map_err(|err| StageRenderError::SurfaceAcquire(err.to_string()))?;
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let instance_count = self.prepare_gpu_buffers(state);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("avg-stage-surface-encoder"),
            });
        self.encode_render_pass(&mut encoder, &view, instance_count);
        self.queue.submit(std::iter::once(encoder.finish()));
        frame.present();
        Ok(())
    }

    /// 在无头离屏纹理上执行完整 GPU 渲染并读回 RGBA 字节（供自动化回归测试及存档缩略图截取）。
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
        let view = offscreen.create_view(&wgpu::TextureViewDescriptor::default());

        let instance_count = self.prepare_gpu_buffers(state);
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
        self.encode_render_pass(&mut encoder, &view, instance_count);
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

    fn prepare_gpu_buffers(&mut self, state: &StageState) -> u32 {
        let w = self.width as f32;
        let h = self.height as f32;

        self.instance_scratch.clear();

        let bg_color = if state.background_scene_id.is_some() {
            [0.10, 0.16, 0.26, 1.0]
        } else {
            [0.05, 0.06, 0.08, 1.0]
        };
        self.push_quad([0.0, 0.0, w, h], [0.0, 0.0, 0.0, 0.0], bg_color, 0.0);

        for portrait in &state.portraits {
            let pw = w * 0.22;
            let ph = h * 0.72;
            let px = (portrait.x_percent / 100.0) * w - pw * 0.5;
            let py = (portrait.y_percent / 100.0) * h - ph * 0.5;
            self.push_quad(
                [px, py, pw, ph],
                [0.0, 0.0, 0.0, 0.0],
                [0.28, 0.52, 0.78, 0.92],
                0.0,
            );
        }

        if let Some(dlg) = &state.dialogue {
            let margin = w * 0.05;
            let box_y = h * 0.68;
            let box_w = (w - margin * 2.0).max(64.0);
            let box_h = (h * 0.26).max(48.0);
            self.push_quad(
                [margin, box_y, box_w, box_h],
                [0.0, 0.0, 0.0, 0.0],
                [0.04, 0.05, 0.08, 0.84],
                0.0,
            );

            // 原地复用预分配的 `display_line_scratch` 拼接台词，保证帧循环零字符串堆分配。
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
                margin + text_pad,
                box_y + text_pad,
                (box_w - text_pad * 2.0) as u32,
            );

            let speaker_prefix_len = dlg.speaker.as_ref().map_or(0, |s| {
                if s.is_empty() {
                    0
                } else {
                    s.chars().count() + 3
                }
            });
            let visible_limit = (speaker_prefix_len + dlg.revealed_glyphs).min(shaped.len());

            for &g in shaped.iter().take(visible_limit) {
                if self.instance_scratch.len() >= MAX_STAGE_QUADS {
                    break;
                }
                self.instance_scratch.push(QuadInstance {
                    rect_px: [g.screen_x, g.screen_y, g.width_px, g.height_px],
                    uv_rect: [g.u0, g.v0, g.u_width, g.v_height],
                    color: [0.95, 0.96, 0.98, 1.0],
                    mode: 1.0,
                });
            }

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
            self.instance_scratch.push(QuadInstance {
                rect_px,
                uv_rect,
                color,
                mode,
            });
        }
    }

    fn encode_render_pass(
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
            pass.set_bind_group(0, &self.gpu.bind_group, &[]);
            pass.set_vertex_buffer(0, self.gpu.instance_buffer.slice(..));
            pass.draw(0..6, 0..instance_count);
        }
    }
}
