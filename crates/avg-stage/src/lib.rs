//! 舞台渲染状态与 `wgpu` + `cosmic-text` 零每帧分配硬件渲染管线。
//!
//! 模块划分：
//! - 根模块：轻量可序列化舞台状态 `StageState`（供虚拟机推进与 Rollback 快照复用）。
//! - `typography`：基于 `cosmic-text` 的跨平台一致排版与持久化架式字形图集。
//! - `renderer`：支持原生 `HWND` / `NSView` 表面直通与无头离屏回读的单 DrawCall `wgpu` 渲染器。

mod pipeline;
pub mod renderer;
pub mod typography;

use avg_schema::Resolution;
pub use pipeline::MAX_STAGE_QUADS;
pub use renderer::{StageGpuRenderer, StageRenderError};
use serde::{Deserialize, Serialize};
pub use typography::{GLYPH_ATLAS_SIZE_PX, PositionedGlyph, TypographyAtlas};

/// 默认预分配的同屏立绘槽位数，覆盖绝大多数视觉小说同屏人数上限。
const INITIAL_PORTRAIT_CAPACITY: usize = 8;

/// 宿主原生窗口传入 `wgpu` 的视口表面配置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewportConfig {
    pub physical_width: u32,
    pub physical_height: u32,
    pub logical_resolution: Resolution,
    pub vsync_enabled: bool,
}

/// 当前在场单名角色的立绘布置状态。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StagePortrait {
    pub character_id: String,
    pub portrait_uri: String,
    pub x_percent: f32,
    pub y_percent: f32,
}

/// 当前对话框正在展示的台词及其打字机字形揭示进度。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveDialogue {
    pub speaker: Option<String>,
    pub text: String,
    /// 切句时一次性排版得出的总字形数。
    pub total_glyphs: usize,
    /// 当前帧允许绘制的字形实例数；打字机动画仅递增此数值，避免每帧重新排版。
    pub revealed_glyphs: usize,
}

/// 舞台即时视觉快照（供 `wgpu` 渲染器消费及 Rollback 快照快速恢复）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageState {
    pub background_scene_id: Option<String>,
    pub background_uri: Option<String>,
    pub active_bgm_uri: Option<String>,
    pub portraits: Vec<StagePortrait>,
    pub dialogue: Option<ActiveDialogue>,
}

impl Default for StageState {
    fn default() -> Self {
        Self::new()
    }
}

impl StageState {
    /// 创建带预分配立绘容器的空白舞台状态。
    pub fn new() -> Self {
        Self {
            background_scene_id: None,
            background_uri: None,
            active_bgm_uri: None,
            portraits: Vec::with_capacity(INITIAL_PORTRAIT_CAPACITY),
            dialogue: None,
        }
    }

    /// 原地清空舞台内容但保留已分配的 `Vec` 容量，用于快速状态重建。
    pub fn clear_reusing_capacity(&mut self) {
        self.background_scene_id = None;
        self.background_uri = None;
        self.active_bgm_uri = None;
        self.portraits.clear();
        self.dialogue = None;
    }

    /// 更新或插入在场角色立绘；同角色已在场时直接原地覆盖坐标与贴图。
    pub fn upsert_portrait(
        &mut self,
        character_id: &str,
        portrait_uri: &str,
        x_percent: f32,
        y_percent: f32,
    ) {
        if let Some(existing) = self
            .portraits
            .iter_mut()
            .find(|p| p.character_id == character_id)
        {
            existing.portrait_uri.clear();
            existing.portrait_uri.push_str(portrait_uri);
            existing.x_percent = x_percent;
            existing.y_percent = y_percent;
            return;
        }

        self.portraits.push(StagePortrait {
            character_id: character_id.to_owned(),
            portrait_uri: portrait_uri.to_owned(),
            x_percent,
            y_percent,
        });
    }

    /// 切换当前台词并一次性记录字形总数，初始揭示 0 个字形以启动打字机推进。
    pub fn set_dialogue_line(&mut self, speaker: Option<String>, text: String) {
        let total_glyphs = text.chars().count();
        self.dialogue = Some(ActiveDialogue {
            speaker,
            text,
            total_glyphs,
            revealed_glyphs: 0,
        });
    }

    /// 推进打字机可见字形数；若已全部揭示则返回 `true`。
    pub fn advance_typewriter(&mut self, glyph_step: usize) -> bool {
        let Some(line) = &mut self.dialogue else {
            return true;
        };
        line.revealed_glyphs = (line.revealed_glyphs + glyph_step).min(line.total_glyphs);
        line.revealed_glyphs == line.total_glyphs
    }

    /// 玩家在打字机中途点击推进时，立即揭示整句全部字形。
    pub fn reveal_all_glyphs(&mut self) {
        if let Some(line) = &mut self.dialogue {
            line.revealed_glyphs = line.total_glyphs;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typewriter_advances_without_reshaping_text() {
        let mut stage = StageState::new();
        stage.set_dialogue_line(Some("Makoto".to_owned()), "你好世界".to_owned());

        assert!(!stage.advance_typewriter(2));
        assert_eq!(stage.dialogue.as_ref().map(|d| d.revealed_glyphs), Some(2));

        assert!(stage.advance_typewriter(5));
        assert_eq!(stage.dialogue.as_ref().map(|d| d.revealed_glyphs), Some(4));
    }

    #[test]
    fn headless_wgpu_renders_stage_and_cosmic_text_glyphs() {
        let Ok(mut renderer) = StageGpuRenderer::new_headless(320, 180) else {
            // 无 GPU 适配器的极简容器环境下跳过硬件回读，有适配器（含 DirectX / SwiftShader / Warp）时必须校验像素。
            return;
        };

        let mut stage = StageState::new();
        stage.background_scene_id = Some("opening".to_owned());
        stage.upsert_portrait("makoto", "characters/makoto.webp", 50.0, 55.0);
        stage.set_dialogue_line(
            Some("Makoto".to_owned()),
            "AVG Studio 硬件渲染测试".to_owned(),
        );
        stage.reveal_all_glyphs();

        let rgba = renderer.render_headless_rgba(&stage);
        assert_eq!(rgba.len(), 320 * 180 * 4);
        // 校验画面中确实绘制了非纯黑的背景、立绘与字形像素。
        assert!(rgba.chunks_exact(4).any(|px| px[0] > 20 && px[2] > 40));
    }
}
