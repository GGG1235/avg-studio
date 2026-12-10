//! 受控显存预算（默认 256 MB）的 GPU 纹理 LRU 缓存与 PNG/JPEG/WebP 实时解码模块。
//!
//! 设计要点：
//! 1. 遵循性能规范 9.2：默认显存上限 256 MB；超限时自动按最近最少使用（LRU）顺序淘汰旧纹理。
//! 2. 每张纹理在上传时一次性构建复用于 `stage.wgsl` 的 `wgpu::BindGroup`，渲染热路径通过整型槽位索引直接绑定，实现零每帧堆分配。

use image::AnimationDecoder;
use std::collections::HashMap;
use std::io::Cursor;
use thiserror::Error;

/// 单条动态图（GIF / APNG）允许缓存的最大帧数，防止异常超大动图耗尽显存。
const MAX_ANIMATED_FRAMES: usize = 120;

/// 默认 GPU 纹理显存池上限（256 MiB）。
pub const DEFAULT_VRAM_BUDGET_BYTES: usize = 256 * 1024 * 1024;

/// 图像解码与纹理上传错误。
#[derive(Debug, Error)]
pub enum TextureCacheError {
    #[error("failed to decode image bytes (supported: PNG/JPEG/WebP): {0}")]
    DecodeFailed(String),

    #[error("decoded image has zero width or height")]
    EmptyImage,
}

/// 解码后的 CPU 侧 RGBA8 像素数据。
#[derive(Debug, Clone)]
pub struct DecodedRgbaImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// 将内存中的 PNG / JPEG / WebP 字节解码为直通 GPU 的 RGBA8 缓冲。
pub fn decode_image_to_rgba8(bytes: &[u8]) -> Result<DecodedRgbaImage, TextureCacheError> {
    let img = image::load_from_memory(bytes)
        .map_err(|err| TextureCacheError::DecodeFailed(err.to_string()))?;
    let rgba8 = img.to_rgba8();
    let (width, height) = rgba8.dimensions();
    if width == 0 || height == 0 {
        return Err(TextureCacheError::EmptyImage);
    }
    Ok(DecodedRgbaImage {
        width,
        height,
        rgba: rgba8.into_raw(),
    })
}

/// 解码后的单帧动态图数据（RGBA8 + 帧持续毫秒数）。
#[derive(Debug, Clone)]
pub struct DecodedAnimationFrame {
    pub width: u32,
    pub height: u32,
    pub delay_ms: u32,
    pub rgba: Vec<u8>,
}

/// 尝试将动态 GIF 或 APNG 解码为多帧动画序列；普通静态图像返回 `Ok(None)`（零额外开销）。
pub fn decode_animation_frames(
    bytes: &[u8],
) -> Result<Option<Vec<DecodedAnimationFrame>>, TextureCacheError> {
    if bytes.len() >= 6 && (&bytes[0..6] == b"GIF89a" || &bytes[0..6] == b"GIF87a") {
        let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes))
            .map_err(|err| TextureCacheError::DecodeFailed(err.to_string()))?;
        let raw_frames: Vec<_> = decoder
            .into_frames()
            .take(MAX_ANIMATED_FRAMES)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| TextureCacheError::DecodeFailed(err.to_string()))?;
        if raw_frames.len() <= 1 {
            return Ok(None);
        }
        let mut out = Vec::with_capacity(raw_frames.len());
        for frame in raw_frames {
            let (num, den) = frame.delay().numer_denom_ms();
            let delay_ms = num.checked_div(den).map_or(100, |v| v.max(16));
            let buf = frame.into_buffer();
            let (w, h) = buf.dimensions();
            if w > 0 && h > 0 {
                out.push(DecodedAnimationFrame {
                    width: w,
                    height: h,
                    delay_ms,
                    rgba: buf.into_raw(),
                });
            }
        }
        return Ok((out.len() > 1).then_some(out));
    }

    // 检查 PNG 是否为多帧 APNG（仅在包含 `acTL` 动画块时启用，静态 PNG 零开销跳过）
    if bytes.len() > 32
        && &bytes[0..8] == b"\x89PNG\r\n\x1a\n"
        && bytes.windows(4).any(|w| w == b"acTL")
    {
        let decoder = image::codecs::png::PngDecoder::new(Cursor::new(bytes))
            .map_err(|err| TextureCacheError::DecodeFailed(err.to_string()))?;
        if decoder.is_apng().unwrap_or(false) {
            let apng = decoder
                .apng()
                .map_err(|err| TextureCacheError::DecodeFailed(err.to_string()))?;
            let raw_frames: Vec<_> = apng
                .into_frames()
                .take(MAX_ANIMATED_FRAMES)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|err| TextureCacheError::DecodeFailed(err.to_string()))?;
            if raw_frames.len() > 1 {
                let mut out = Vec::with_capacity(raw_frames.len());
                for frame in raw_frames {
                    let (num, den) = frame.delay().numer_denom_ms();
                    let delay_ms = num.checked_div(den).map_or(66, |v| v.max(16));
                    let buf = frame.into_buffer();
                    let (w, h) = buf.dimensions();
                    if w > 0 && h > 0 {
                        out.push(DecodedAnimationFrame {
                            width: w,
                            height: h,
                            delay_ms,
                            rgba: buf.into_raw(),
                        });
                    }
                }
                return Ok((out.len() > 1).then_some(out));
            }
        }
    }

    Ok(None)
}

struct AnimatedTrack {
    frame_slots: Vec<usize>,
    frame_delays_ms: Vec<u32>,
    total_duration_ms: u32,
}

struct CachedTextureSlot {
    uri: String,
    width: u32,
    height: u32,
    byte_size: usize,
    last_used_tick: u64,
    bind_group: wgpu::BindGroup,
}

/// 绑定到 `wgpu::Device` 的有界 LRU 纹理缓存池。
pub struct GpuTextureCache {
    budget_bytes: usize,
    used_bytes: usize,
    tick: u64,
    slots: Vec<Option<CachedTextureSlot>>,
    free_slots: Vec<usize>,
    uri_to_slot: HashMap<String, usize>,
    animations: HashMap<String, AnimatedTrack>,
}

impl GpuTextureCache {
    /// 创建指定显存字节上限的纹理缓存池。
    pub fn new(budget_bytes: usize) -> Self {
        Self {
            budget_bytes: budget_bytes.max(1024),
            used_bytes: 0,
            tick: 0,
            slots: Vec::with_capacity(32),
            free_slots: Vec::with_capacity(8),
            uri_to_slot: HashMap::with_capacity(32),
            animations: HashMap::new(),
        }
    }

    /// 返回当前显存池中是否存在正在循环播放的动态图（GIF / APNG）。
    pub fn has_animated_textures(&self) -> bool {
        !self.animations.is_empty()
    }

    /// 返回当前已占用的 GPU 纹理估算显存字节数。
    pub fn vram_used_bytes(&self) -> usize {
        self.used_bytes
    }

    /// 返回当前显存预算上限字节数。
    pub fn budget_bytes(&self) -> usize {
        self.budget_bytes
    }

    /// 返回当前常驻显存的纹理数量。
    pub fn cached_count(&self) -> usize {
        self.uri_to_slot.len()
    }

    /// 调整显存预算并立即淘汰超额旧纹理。
    pub fn set_budget_bytes(&mut self, budget_bytes: usize) {
        self.budget_bytes = budget_bytes.max(1024);
        self.evict_until_within_budget(0);
    }

    /// 检查资源 URI 是否已在显存中缓存（含静态图与动态图序列）。
    pub fn contains(&self, uri: &str) -> bool {
        self.uri_to_slot.contains_key(uri) || self.animations.contains_key(uri)
    }

    /// 按当前播放时间毫秒数获取动态图当前帧槽位；若为普通静态 2D 图像则直接返回静态槽位（零堆分配）。
    pub fn touch_slot_at(&mut self, uri: &str, elapsed_ms: u64) -> Option<usize> {
        if let Some(anim) = self.animations.get(uri)
            && !anim.frame_slots.is_empty()
        {
            let total = u64::from(anim.total_duration_ms.max(1));
            let mut cursor = (elapsed_ms % total) as u32;
            let mut chosen = anim.frame_slots[0];
            for (&slot_idx, &delay) in anim.frame_slots.iter().zip(anim.frame_delays_ms.iter()) {
                chosen = slot_idx;
                if cursor < delay {
                    break;
                }
                cursor = cursor.saturating_sub(delay);
            }
            self.tick = self.tick.wrapping_add(1);
            if let Some(entry) = self.slots.get_mut(chosen).and_then(Option::as_mut) {
                entry.last_used_tick = self.tick;
                return Some(chosen);
            }
        }
        self.touch_slot(uri)
    }

    /// 命中缓存时刷新 LRU 时间戳并返回槽位索引（零堆分配）。
    pub fn touch_slot(&mut self, uri: &str) -> Option<usize> {
        let &slot_idx = self.uri_to_slot.get(uri)?;
        self.tick = self.tick.wrapping_add(1);
        if let Some(entry) = self.slots.get_mut(slot_idx).and_then(Option::as_mut) {
            entry.last_used_tick = self.tick;
        }
        Some(slot_idx)
    }

    /// 按槽位索引获取渲染用的 `wgpu::BindGroup`。
    pub fn bind_group(&self, slot_idx: usize) -> Option<&wgpu::BindGroup> {
        self.slots
            .get(slot_idx)
            .and_then(Option::as_ref)
            .map(|entry| &entry.bind_group)
    }

    /// 按槽位索引读取纹理原始像素尺寸（用于按比例保持立绘/背景宽高比）。
    pub fn dimensions(&self, slot_idx: usize) -> Option<(u32, u32)> {
        self.slots
            .get(slot_idx)
            .and_then(Option::as_ref)
            .map(|entry| (entry.width, entry.height))
    }

    /// 解码静态 PNG/JPEG/WebP 或动态 GIF/APNG 字节并上传到 GPU 显存池，超限时自动执行 LRU 淘汰。
    #[allow(clippy::too_many_arguments)]
    pub fn upload_encoded_image(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        stage_bgl: &wgpu::BindGroupLayout,
        uniform_buffer: &wgpu::Buffer,
        sampler: &wgpu::Sampler,
        uri: &str,
        encoded_bytes: &[u8],
    ) -> Result<usize, TextureCacheError> {
        if let Some(existing) = self.touch_slot_at(uri, 0) {
            return Ok(existing);
        }
        if let Some(frames) = decode_animation_frames(encoded_bytes)? {
            let mut frame_slots = Vec::with_capacity(frames.len());
            let mut frame_delays_ms = Vec::with_capacity(frames.len());
            let mut total_duration_ms = 0u32;
            for (idx, frame) in frames.into_iter().enumerate() {
                let frame_uri = format!("{uri}#frame{idx}");
                let slot = self.upload_rgba(
                    device,
                    queue,
                    stage_bgl,
                    uniform_buffer,
                    sampler,
                    &frame_uri,
                    frame.width,
                    frame.height,
                    &frame.rgba,
                );
                frame_slots.push(slot);
                frame_delays_ms.push(frame.delay_ms);
                total_duration_ms = total_duration_ms.saturating_add(frame.delay_ms);
            }
            let first = frame_slots[0];
            self.animations.insert(
                uri.to_owned(),
                AnimatedTrack {
                    frame_slots,
                    frame_delays_ms,
                    total_duration_ms: total_duration_ms.max(16),
                },
            );
            return Ok(first);
        }
        let decoded = decode_image_to_rgba8(encoded_bytes)?;
        Ok(self.upload_rgba(
            device,
            queue,
            stage_bgl,
            uniform_buffer,
            sampler,
            uri,
            decoded.width,
            decoded.height,
            &decoded.rgba,
        ))
    }

    /// 直接上传已解码的 RGBA8 像素数据到 GPU 显存池。
    #[allow(clippy::too_many_arguments)]
    pub fn upload_rgba(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        stage_bgl: &wgpu::BindGroupLayout,
        uniform_buffer: &wgpu::Buffer,
        sampler: &wgpu::Sampler,
        uri: &str,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> usize {
        if let Some(existing) = self.touch_slot(uri) {
            return existing;
        }

        let byte_size = (width as usize) * (height as usize) * 4;
        self.evict_until_within_budget(byte_size);

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("avg-stage-cached-sprite"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("avg-stage-sprite-bg"),
            layout: stage_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });

        self.tick = self.tick.wrapping_add(1);
        let entry = CachedTextureSlot {
            uri: uri.to_owned(),
            width,
            height,
            byte_size,
            last_used_tick: self.tick,
            bind_group,
        };

        let slot_idx = if let Some(reused) = self.free_slots.pop() {
            self.slots[reused] = Some(entry);
            reused
        } else {
            let idx = self.slots.len();
            self.slots.push(Some(entry));
            idx
        };

        self.uri_to_slot.insert(uri.to_owned(), slot_idx);
        self.used_bytes += byte_size;
        slot_idx
    }

    fn evict_until_within_budget(&mut self, incoming_bytes: usize) {
        while self.used_bytes + incoming_bytes > self.budget_bytes && !self.uri_to_slot.is_empty() {
            let victim = self
                .slots
                .iter()
                .enumerate()
                .filter_map(|(idx, slot)| slot.as_ref().map(|s| (idx, s.last_used_tick)))
                .min_by_key(|&(_, tick)| tick)
                .map(|(idx, _)| idx);

            let Some(victim_idx) = victim else {
                break;
            };
            if let Some(removed) = self.slots[victim_idx].take() {
                self.uri_to_slot.remove(&removed.uri);
                self.used_bytes = self.used_bytes.saturating_sub(removed.byte_size);
                self.free_slots.push(victim_idx);
            }
        }
    }
}
