//! 基于 `cosmic-text` 的跨平台确定性文字排版与架式（Shelf-Packed）持久化字形图集。
//!
//! 设计要点：
//! 1. 杜绝操作系统原生字体引擎（Windows DirectWrite / macOS CoreText）导致的双端换行错位，全部在 Rust 内统一整形与光栅化。
//! 2. 每句台词仅在切句（`text_revision` 变化）时执行一次排版并缓存 `PositionedGlyph` 序列；
//!    打字机逐字揭示期间零重新排版、零重新光栅化，直接截取前 `revealed_glyphs` 个缓存实例送入 GPU。

use cosmic_text::{
    Attrs, Buffer, CacheKey, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Wrap,
    fontdb,
};
use std::collections::HashMap;

/// 字形图集纹理边长（像素），1024x1024 RGBA 足以常驻上千个高清中日文字形。
pub const GLYPH_ATLAS_SIZE_PX: u32 = 1024;

const ATLAS_PADDING_PX: u32 = 1;

/// 字形在 GPU 图集纹理中的归一化 UV 与像素尺寸记录。
#[derive(Debug, Clone, Copy)]
pub struct AtlasRegion {
    pub u0: f32,
    pub v0: f32,
    pub u_width: f32,
    pub v_height: f32,
    pub width_px: u32,
    pub height_px: u32,
    pub placement_left: i32,
    pub placement_top: i32,
}

/// 待上传至 GPU 图集纹理的单块脏像素区域。
pub struct DirtyAtlasUpload {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub rgba_bytes: Vec<u8>,
}

/// 已完成排版与图集映射的单个屏幕字形绘制描述。
#[derive(Debug, Clone, Copy)]
pub struct PositionedGlyph {
    pub screen_x: f32,
    pub screen_y: f32,
    pub width_px: f32,
    pub height_px: f32,
    pub u0: f32,
    pub v0: f32,
    pub u_width: f32,
    pub v_height: f32,
}

/// 跨平台确定性文字排版与字形图集缓存器。
pub struct TypographyAtlas {
    font_system: FontSystem,
    swash_cache: SwashCache,
    line_buffer: Buffer,
    cached_entries: HashMap<CacheKey, AtlasRegion>,
    cursor_x: u32,
    cursor_y: u32,
    row_height: u32,
    pending_uploads: Vec<DirtyAtlasUpload>,
    atlas_cleared_flag: bool,
    last_shaped_text: String,
    last_box_width: u32,
    shaped_glyphs: Vec<PositionedGlyph>,
}

impl TypographyAtlas {
    /// 使用工程捆绑的专属字体字节集初始化，彻底隔离宿主机系统字库差异以保证双端像素级一致换行。
    pub fn from_bundled_fonts(font_blobs: &[&[u8]]) -> Self {
        let mut db = fontdb::Database::new();
        for blob in font_blobs {
            db.load_font_data((*blob).to_vec());
        }
        let font_system = FontSystem::new_with_locale_and_db("zh-CN".to_owned(), db);
        Self::with_font_system(font_system)
    }

    /// 仅供尚未导入专属字体的空白预览工程使用的系统回退构造器。
    pub fn new_with_system_fallback() -> Self {
        Self::with_font_system(FontSystem::new())
    }

    fn with_font_system(mut font_system: FontSystem) -> Self {
        let line_buffer = Buffer::new(&mut font_system, Metrics::new(24.0, 34.0));
        Self {
            font_system,
            swash_cache: SwashCache::new(),
            line_buffer,
            cached_entries: HashMap::with_capacity(512),
            cursor_x: ATLAS_PADDING_PX,
            cursor_y: ATLAS_PADDING_PX,
            row_height: 0,
            pending_uploads: Vec::with_capacity(64),
            atlas_cleared_flag: false,
            last_shaped_text: String::new(),
            last_box_width: 0,
            shaped_glyphs: Vec::with_capacity(256),
        }
    }

    /// 排版指定文本（若与上一帧文本和盒宽相同则直接零开销命中缓存），返回可绘制的字形实例切片。
    pub fn shape_or_reuse(
        &mut self,
        text: &str,
        origin_x: f32,
        origin_y: f32,
        max_width_px: u32,
    ) -> &[PositionedGlyph] {
        if self.last_shaped_text == text && self.last_box_width == max_width_px {
            return &self.shaped_glyphs;
        }

        self.last_shaped_text.clear();
        self.last_shaped_text.push_str(text);
        self.last_box_width = max_width_px;
        self.shaped_glyphs.clear();

        if text.is_empty() {
            return &self.shaped_glyphs;
        }

        self.line_buffer
            .set_metrics(&mut self.font_system, Metrics::new(24.0, 34.0));
        self.line_buffer
            .set_wrap(&mut self.font_system, Wrap::WordOrGlyph);
        self.line_buffer.set_size(
            &mut self.font_system,
            Some(max_width_px as f32),
            Some(400.0),
        );
        self.line_buffer.set_text(
            &mut self.font_system,
            text,
            Attrs::new().family(Family::SansSerif),
            Shaping::Advanced,
        );
        self.line_buffer
            .shape_until_scroll(&mut self.font_system, false);

        // 先收集物理字形键与基准坐标，避免借用冲突。
        let mut raw_glyphs = Vec::with_capacity(text.chars().count());
        for run in self.line_buffer.layout_runs() {
            for glyph in run.glyphs {
                let physical = glyph.physical((origin_x, origin_y + run.line_y), 1.0);
                raw_glyphs.push(physical);
            }
        }

        for physical in raw_glyphs {
            if let Some(region) = self.ensure_glyph_cached(physical.cache_key)
                && region.width_px > 0
                && region.height_px > 0
            {
                self.shaped_glyphs.push(PositionedGlyph {
                    screen_x: (physical.x + region.placement_left) as f32,
                    screen_y: (physical.y - region.placement_top) as f32,
                    width_px: region.width_px as f32,
                    height_px: region.height_px as f32,
                    u0: region.u0,
                    v0: region.v0,
                    u_width: region.u_width,
                    v_height: region.v_height,
                });
            }
        }

        &self.shaped_glyphs
    }

    /// 针对分支选项按钮、角色名牌、HUD 胶囊、进度树与历史回看等短文本执行按字号排版并复用共享 GPU 字形图集。
    pub fn shape_ephemeral_into(
        &mut self,
        text: &str,
        origin_x: f32,
        origin_y: f32,
        max_width_px: u32,
        out: &mut Vec<PositionedGlyph>,
    ) {
        self.shape_ephemeral_sized_into(
            text,
            origin_x,
            origin_y,
            20.0,
            26.0,
            max_width_px,
            120.0,
            out,
        );
    }

    /// 按显式字号与行高排版短文本，严格避免大字号溢出小按钮或卡片边界。
    #[allow(clippy::too_many_arguments)]
    pub fn shape_ephemeral_sized_into(
        &mut self,
        text: &str,
        origin_x: f32,
        origin_y: f32,
        font_size_px: f32,
        line_height_px: f32,
        max_width_px: u32,
        max_height_px: f32,
        out: &mut Vec<PositionedGlyph>,
    ) {
        out.clear();
        if text.is_empty() {
            return;
        }

        self.line_buffer.set_metrics(
            &mut self.font_system,
            Metrics::new(font_size_px, line_height_px),
        );
        self.line_buffer
            .set_wrap(&mut self.font_system, Wrap::WordOrGlyph);
        self.line_buffer.set_size(
            &mut self.font_system,
            Some(max_width_px as f32),
            Some(max_height_px),
        );
        self.line_buffer.set_text(
            &mut self.font_system,
            text,
            Attrs::new().family(Family::SansSerif),
            Shaping::Advanced,
        );
        self.line_buffer
            .shape_until_scroll(&mut self.font_system, false);

        let mut raw_glyphs = Vec::with_capacity(text.chars().count());
        for run in self.line_buffer.layout_runs() {
            for glyph in run.glyphs {
                let physical = glyph.physical((origin_x, origin_y + run.line_y), 1.0);
                raw_glyphs.push(physical);
            }
        }

        for physical in raw_glyphs {
            if let Some(region) = self.ensure_glyph_cached(physical.cache_key)
                && region.width_px > 0
                && region.height_px > 0
            {
                out.push(PositionedGlyph {
                    screen_x: (physical.x + region.placement_left) as f32,
                    screen_y: (physical.y - region.placement_top) as f32,
                    width_px: region.width_px as f32,
                    height_px: region.height_px as f32,
                    u0: region.u0,
                    v0: region.v0,
                    u_width: region.u_width,
                    v_height: region.v_height,
                });
            }
        }
    }

    /// 取出本帧新增的图集脏块队列供 `wgpu::Queue::write_texture` 批量同步。
    pub fn drain_pending_uploads(&mut self) -> (bool, std::vec::Drain<'_, DirtyAtlasUpload>) {
        let was_cleared = self.atlas_cleared_flag;
        self.atlas_cleared_flag = false;
        (was_cleared, self.pending_uploads.drain(..))
    }

    fn ensure_glyph_cached(&mut self, key: CacheKey) -> Option<AtlasRegion> {
        if let Some(region) = self.cached_entries.get(&key) {
            return Some(*region);
        }

        let image = self
            .swash_cache
            .get_image_uncached(&mut self.font_system, key)?;
        let w = image.placement.width;
        let h = image.placement.height;
        if w == 0 || h == 0 {
            let empty_region = AtlasRegion {
                u0: 0.0,
                v0: 0.0,
                u_width: 0.0,
                v_height: 0.0,
                width_px: 0,
                height_px: 0,
                placement_left: image.placement.left,
                placement_top: image.placement.top,
            };
            self.cached_entries.insert(key, empty_region);
            return Some(empty_region);
        }

        if w + ATLAS_PADDING_PX * 2 > GLYPH_ATLAS_SIZE_PX
            || h + ATLAS_PADDING_PX * 2 > GLYPH_ATLAS_SIZE_PX
        {
            return None;
        }

        if self.cursor_x + w + ATLAS_PADDING_PX > GLYPH_ATLAS_SIZE_PX {
            self.cursor_x = ATLAS_PADDING_PX;
            self.cursor_y += self.row_height + ATLAS_PADDING_PX;
            self.row_height = 0;
        }

        // 图集满载时执行整页重置回收，确保长时间游玩数十万字剧本显存恒定不增长。
        if self.cursor_y + h + ATLAS_PADDING_PX > GLYPH_ATLAS_SIZE_PX {
            self.cached_entries.clear();
            self.pending_uploads.clear();
            self.cursor_x = ATLAS_PADDING_PX;
            self.cursor_y = ATLAS_PADDING_PX;
            self.row_height = 0;
            self.atlas_cleared_flag = true;
        }

        let alloc_x = self.cursor_x;
        let alloc_y = self.cursor_y;
        self.cursor_x += w + ATLAS_PADDING_PX;
        self.row_height = self.row_height.max(h);

        let rgba_bytes = convert_swash_to_rgba(&image.content, &image.data, (w * h) as usize);
        self.pending_uploads.push(DirtyAtlasUpload {
            x: alloc_x,
            y: alloc_y,
            width: w,
            height: h,
            rgba_bytes,
        });

        let inv = 1.0 / (GLYPH_ATLAS_SIZE_PX as f32);
        let region = AtlasRegion {
            u0: (alloc_x as f32) * inv,
            v0: (alloc_y as f32) * inv,
            u_width: (w as f32) * inv,
            v_height: (h as f32) * inv,
            width_px: w,
            height_px: h,
            placement_left: image.placement.left,
            placement_top: image.placement.top,
        };
        self.cached_entries.insert(key, region);
        Some(region)
    }
}

fn convert_swash_to_rgba(content: &SwashContent, raw: &[u8], pixel_count: usize) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(pixel_count * 4);
    match content {
        SwashContent::Mask => {
            for &alpha in raw.iter().take(pixel_count) {
                rgba.extend_from_slice(&[255, 255, 255, alpha]);
            }
        }
        SwashContent::Color => {
            rgba.extend_from_slice(&raw[..(pixel_count * 4).min(raw.len())]);
        }
        SwashContent::SubpixelMask => {
            for rgb in raw.chunks_exact(3).take(pixel_count) {
                let lum = ((u16::from(rgb[0]) + u16::from(rgb[1]) + u16::from(rgb[2])) / 3) as u8;
                rgba.extend_from_slice(&[255, 255, 255, lum]);
            }
        }
    }
    rgba
}
