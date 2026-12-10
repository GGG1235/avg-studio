//! 受控显存预算（默认 256 MB）的 GPU 纹理 LRU 缓存与 PNG/JPEG/WebP 实时解码模块。
//!
//! 设计要点：
//! 1. 遵循性能规范 9.2：默认显存上限 256 MB；超限时自动按最近最少使用（LRU）顺序淘汰旧纹理。
//! 2. 每张纹理在上传时一次性构建复用于 `stage.wgsl` 的 `wgpu::BindGroup`，渲染热路径通过整型槽位索引直接绑定，实现零每帧堆分配。

use std::collections::HashMap;
use thiserror::Error;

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
        }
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

    /// 检查资源 URI 是否已在显存中缓存。
    pub fn contains(&self, uri: &str) -> bool {
        self.uri_to_slot.contains_key(uri)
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

    /// 解码 PNG/JPEG/WebP 字节并上传到 GPU 显存池，超限时自动执行 LRU 淘汰。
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
        if let Some(existing) = self.touch_slot(uri) {
            return Ok(existing);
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
