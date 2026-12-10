//! 舞台渲染状态与 `wgpu` + `cosmic-text` 零每帧分配硬件渲染管线。
//!
//! 模块划分：
//! - 根模块：轻量可序列化舞台状态 `StageState`（含多层视差、镜头滤镜、粒子、幕布、转场、演出段与主题皮肤）。
//! - `particles`：零分配确定性环境 GPU 粒子实例生成器。
//! - `typography`：基于 `cosmic-text` 的跨平台一致排版与持久化架式字形图集。
//! - `pipeline` / `renderer`：单 DrawCall 舞台渲染器与恒等零开销旁路的融合后处理/转场管线。

pub mod mesh3d;
mod particles;
mod pipeline;
pub mod renderer;
pub mod texture_cache;
pub mod typography;

use avg_schema::{
    CameraFilterParams, CurtainMode, DialogueStyleKind, InGameUiSkin, ParallaxLayer,
    ParticlePreset, PerformanceSegment, Resolution, SpriteMotionPreset, TransitionKind,
    VisualUiThemeId,
};
pub use mesh3d::Mesh3dError;
pub use particles::MAX_STAGE_PARTICLES;
pub use pipeline::MAX_STAGE_QUADS;
pub use renderer::{
    StageGpuRenderer, StageRenderError, compute_choice_button_rects, compute_hud_button_rects,
    compute_progress_tree_node_rects, compute_save_load_rects, compute_settings_button_rects,
    compute_title_button_rects,
};
use serde::{Deserialize, Serialize};
pub use texture_cache::{
    DEFAULT_VRAM_BUDGET_BYTES, DecodedRgbaImage, GpuTextureCache, TextureCacheError,
    decode_image_to_rgba8,
};
pub use typography::{GLYPH_ATLAS_SIZE_PX, PositionedGlyph, TypographyAtlas};

const INITIAL_PORTRAIT_CAPACITY: usize = 8;

/// 宿主原生窗口传入 `wgpu` 的视口表面配置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewportConfig {
    pub physical_width: u32,
    pub physical_height: u32,
    pub logical_resolution: Resolution,
    pub vsync_enabled: bool,
}

/// 当前在场单名角色的立绘布置状态（默认静态 2D，按需启用 2.5D 深度与呼吸动效）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StagePortrait {
    pub character_id: String,
    pub portrait_uri: String,
    pub x_percent: f32,
    pub y_percent: f32,
    pub scale: f32,
    pub last_motion: Option<SpriteMotionPreset>,
    /// 2.5D 舞台深度层（`-1.0` 靠近镜头，`0.0` 默认平面，`+1.0` 远离镜头）。
    #[serde(default)]
    pub z_depth: f32,
    /// Live2D 风格柔和呼吸振幅（`0.0` 为纯静态 2D，`0.01..=0.05` 为自然呼吸律动）。
    #[serde(default)]
    pub breath_amplitude: f32,
}

/// 可选的原生 `wgpu` 实时 3D 模型场景配置（默认 `None`，保持纯 2D 零开销）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stage3dScene {
    pub model_uri: String,
    pub camera_distance: f32,
    pub camera_pitch_deg: f32,
    pub camera_yaw_deg: f32,
    pub auto_rotate_deg_per_sec: f32,
}

/// 画面漂浮文字演出实例。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveFloatingText {
    pub text: String,
    pub x_percent: f32,
    pub y_percent: f32,
}

/// 当前对话框正在展示的台词及其打字机字形揭示进度。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveDialogue {
    pub speaker: Option<String>,
    pub text: String,
    pub total_glyphs: usize,
    pub revealed_glyphs: usize,
}

/// 当前正在舞台中央呈现的分支选项按钮状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveChoiceButton {
    pub label: String,
    pub enabled: bool,
}

/// 播放器底部快捷工具栏状态（自动播放 / 快进 / 暂停 / 隐藏 / 进度树 / 快存 / 快读）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerHudOverlay {
    pub auto_active: bool,
    pub skip_active: bool,
    pub paused: bool,
    pub hovered_button: Option<usize>,
    pub labels: Vec<String>,
    pub paused_banner: String,
}

/// 局内剧情进度树（柚子社风格 Flowchart Tree）中的单个节点。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressTreeNode {
    pub fragment_id: String,
    pub label: String,
    pub depth: usize,
    pub row: usize,
    pub parent_index: Option<usize>,
    pub visited: bool,
    pub is_current: bool,
}

/// 局内全屏半透明剧情进度树弹层状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressTreeOverlay {
    pub title: String,
    pub nodes: Vec<ProgressTreeNode>,
    pub hovered_node: Option<usize>,
}

/// 历史对话回看（Backlog）单条台词记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BacklogEntry {
    pub speaker: Option<String>,
    pub text: String,
}

/// 局内全屏毛玻璃历史对话回看（Backlog）弹层状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BacklogOverlay {
    pub title: String,
    pub empty_hint: String,
    pub entries: Vec<BacklogEntry>,
    pub scroll_offset: usize,
}

/// 局内系统设置与主菜单弹层状态（音量调节、自动播放间隔、打字机速度、语言热切、返回标题与退出游戏）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsOverlay {
    pub title: String,
    /// 5 行数值调节项：`(标签, 当前值显示)`（主音量 / BGM / 语音音效 / 自动间隔 / 文字速度）。
    pub value_rows: Vec<(String, String)>,
    pub language_label: String,
    pub language_button: String,
    pub resume_button: String,
    pub restart_button: String,
    pub quit_button: String,
    pub hovered_button: Option<usize>,
}

/// 多槽位存读档面板中的单个槽位卡片数据。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveSlotCard {
    pub slot_index: u32,
    pub header: String,
    pub summary: String,
    pub timestamp_label: String,
    pub occupied: bool,
}

/// 6 槽位可视化存档 / 读档（Save / Load Grid）弹层状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveLoadOverlay {
    pub title: String,
    pub save_mode: bool,
    pub save_tab_label: String,
    pub load_tab_label: String,
    pub close_label: String,
    pub slots: Vec<SaveSlotCard>,
    pub hovered_item: Option<usize>,
}

/// 游戏主标题画面（Title Screen）弹层状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleScreenOverlay {
    pub game_title: String,
    pub subtitle: String,
    /// `(按钮文字, 是否可点击)`（开始新游戏 / 继续游玩 / 读取存档 / 系统设置 / 退出游戏）。
    pub buttons: Vec<(String, bool)>,
    pub hovered_button: Option<usize>,
}

/// 舞台即时视觉快照（供 `wgpu` 渲染器消费及 Rollback 快照快速恢复）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageState {
    pub active_theme: VisualUiThemeId,
    #[serde(default)]
    pub ui_skin: InGameUiSkin,
    pub dialogue_style: DialogueStyleKind,
    pub background_scene_id: Option<String>,
    pub background_uri: Option<String>,
    pub parallax_layers: Vec<ParallaxLayer>,
    pub mouse_parallax_amplitude: f32,
    pub mouse_norm_offset: [f32; 2],
    /// 2.5D 透视舞台深度强度（`0.0` = 默认纯 2D 正交；`> 0.0` 开启 Ren'Py 风格 2.5D 深度视差）。
    #[serde(default)]
    pub stage_3d_perspective: f32,
    /// 可选实时 `.glb` / `.gltf` 3D 模型渲染层（默认 `None` = 纯 2D）。
    #[serde(default)]
    pub active_3d_scene: Option<Stage3dScene>,
    pub active_transition: Option<(TransitionKind, f32)>,
    pub active_bgm_uri: Option<String>,
    #[serde(default)]
    pub pending_sfx_uri: Option<String>,
    #[serde(default)]
    pub pending_voice_uri: Option<String>,
    #[serde(default)]
    pub audio_cue_seq: u64,
    pub active_video_uri: Option<String>,
    pub portraits: Vec<StagePortrait>,
    pub speaker_focus_rule: Option<(bool, f32)>,
    pub camera_offset: [f32; 2],
    pub camera_zoom: f32,
    pub camera_filters: CameraFilterParams,
    pub curtain: Option<(bool, CurtainMode, [f32; 4])>,
    pub active_particles: Option<(ParticlePreset, f32)>,
    pub floating_texts: Vec<ActiveFloatingText>,
    pub active_performance: Option<PerformanceSegment>,
    pub active_extension_ui: Option<String>,
    pub dialogue: Option<ActiveDialogue>,
    #[serde(default)]
    pub active_choices: Vec<ActiveChoiceButton>,
    #[serde(default)]
    pub hovered_choice: Option<usize>,
    #[serde(default)]
    pub ui_hidden: bool,
    #[serde(default)]
    pub hud_overlay: Option<PlayerHudOverlay>,
    #[serde(default)]
    pub progress_tree_overlay: Option<ProgressTreeOverlay>,
    #[serde(default)]
    pub backlog_overlay: Option<BacklogOverlay>,
    #[serde(default)]
    pub settings_overlay: Option<SettingsOverlay>,
    #[serde(default)]
    pub save_load_overlay: Option<SaveLoadOverlay>,
    #[serde(default)]
    pub title_screen_overlay: Option<TitleScreenOverlay>,
}

impl Default for StageState {
    fn default() -> Self {
        Self::new()
    }
}

impl StageState {
    /// 创建带预分配容器的空白舞台状态。
    pub fn new() -> Self {
        Self {
            active_theme: VisualUiThemeId::ModernMinimal,
            ui_skin: InGameUiSkin::default(),
            dialogue_style: DialogueStyleKind::BottomAdv,
            background_scene_id: None,
            background_uri: None,
            parallax_layers: Vec::new(),
            mouse_parallax_amplitude: 0.0,
            mouse_norm_offset: [0.0, 0.0],
            stage_3d_perspective: 0.0,
            active_3d_scene: None,
            active_transition: None,
            active_bgm_uri: None,
            pending_sfx_uri: None,
            pending_voice_uri: None,
            audio_cue_seq: 0,
            active_video_uri: None,
            portraits: Vec::with_capacity(INITIAL_PORTRAIT_CAPACITY),
            speaker_focus_rule: None,
            camera_offset: [0.0, 0.0],
            camera_zoom: 1.0,
            camera_filters: CameraFilterParams::default(),
            curtain: None,
            active_particles: None,
            floating_texts: Vec::new(),
            active_performance: None,
            active_extension_ui: None,
            dialogue: None,
            active_choices: Vec::new(),
            hovered_choice: None,
            ui_hidden: false,
            hud_overlay: None,
            progress_tree_overlay: None,
            backlog_overlay: None,
            settings_overlay: None,
            save_load_overlay: None,
            title_screen_overlay: None,
        }
    }

    /// 原地清空舞台内容但保留已分配的 `Vec` 容量与激活主题，用于快速状态重建。
    pub fn clear_reusing_capacity(&mut self) {
        self.dialogue_style = DialogueStyleKind::BottomAdv;
        self.background_scene_id = None;
        self.background_uri = None;
        self.parallax_layers.clear();
        self.mouse_parallax_amplitude = 0.0;
        self.stage_3d_perspective = 0.0;
        self.active_3d_scene = None;
        self.active_transition = None;
        self.active_bgm_uri = None;
        self.pending_sfx_uri = None;
        self.pending_voice_uri = None;
        self.audio_cue_seq = 0;
        self.active_video_uri = None;
        self.portraits.clear();
        self.speaker_focus_rule = None;
        self.camera_offset = [0.0, 0.0];
        self.camera_zoom = 1.0;
        self.camera_filters = CameraFilterParams::default();
        self.curtain = None;
        self.active_particles = None;
        self.floating_texts.clear();
        self.active_performance = None;
        self.active_extension_ui = None;
        self.dialogue = None;
        self.active_choices.clear();
        self.hovered_choice = None;
        self.ui_hidden = false;
    }

    /// 更新或插入在场角色立绘。
    pub fn upsert_portrait(
        &mut self,
        character_id: &str,
        portrait_uri: &str,
        x_percent: f32,
        y_percent: f32,
        scale: f32,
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
            existing.scale = scale;
            return;
        }

        self.portraits.push(StagePortrait {
            character_id: character_id.to_owned(),
            portrait_uri: portrait_uri.to_owned(),
            x_percent,
            y_percent,
            scale,
            last_motion: None,
            z_depth: 0.0,
            breath_amplitude: 0.0,
        });
    }

    /// 移除指定在场角色立绘。
    pub fn remove_portrait(&mut self, character_id: &str) {
        self.portraits.retain(|p| p.character_id != character_id);
    }

    /// 归位镜头平移、缩放及全部 22 项后处理滤镜。
    pub fn reset_camera(&mut self) {
        self.camera_offset = [0.0, 0.0];
        self.camera_zoom = 1.0;
        self.camera_filters = CameraFilterParams::default();
    }

    /// 切换当前台词并一次性记录字形总数。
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

    /// 立即揭示整句全部字形。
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
    fn headless_wgpu_renders_stage_post_process_filters_particles_and_rule_mask() {
        let Ok(mut renderer) = StageGpuRenderer::new_headless(320, 180) else {
            return;
        };

        let mut stage = StageState::new();
        stage.background_scene_id = Some("opening".to_owned());
        stage.upsert_portrait("makoto", "characters/makoto.webp", 50.0, 55.0, 1.0);
        stage.active_particles = Some((ParticlePreset::Snow, 0.7));
        stage.curtain = Some((true, CurtainMode::CinematicLetterbox, [0.0, 0.0, 0.0, 1.0]));
        stage.camera_filters.vignette = 0.4;
        stage.camera_filters.bloom = 0.35;
        stage.camera_filters.crt_scanlines = 0.25;
        stage.active_transition = Some((
            TransitionKind::RuleMask {
                mask_index: 12,
                softness: 0.08,
            },
            0.75,
        ));
        stage.set_dialogue_line(
            Some("Makoto".to_owned()),
            "M2 滤镜与规则遮罩渲染测试".to_owned(),
        );
        stage.reveal_all_glyphs();

        let rgba = renderer.render_headless_rgba(&stage);
        assert_eq!(rgba.len(), 320 * 180 * 4);
        assert!(rgba.chunks_exact(4).any(|px| px[0] > 15 || px[2] > 25));
    }

    #[test]
    fn headless_wgpu_decodes_png_renders_textured_stage_and_enforces_lru_vram_budget() {
        let Ok(mut renderer) = StageGpuRenderer::new_headless(64, 64) else {
            return;
        };

        // 构造纯红色 16x16 PNG 与纯绿色 16x16 PNG（每张 RGBA8 占用 1024 字节）
        let encode_solid_png = |r: u8, g: u8, b: u8| -> Vec<u8> {
            let mut buf = Vec::new();
            let img = image::RgbaImage::from_pixel(16, 16, image::Rgba([r, g, b, 255]));
            img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                .expect("encode png");
            buf
        };

        let red_png = encode_solid_png(240, 20, 20);
        let green_png = encode_solid_png(20, 230, 30);

        // 将预算收紧为 1024 字节，验证上传第二张纹理时第一张按 LRU 自动淘汰
        renderer.set_vram_budget_bytes(1024);
        renderer
            .upload_image_bytes("bg/red.png", &red_png)
            .expect("upload red");
        assert!(renderer.has_cached_texture("bg/red.png"));
        assert_eq!(renderer.vram_used_bytes(), 1024);

        renderer
            .upload_image_bytes("bg/green.png", &green_png)
            .expect("upload green");
        assert!(!renderer.has_cached_texture("bg/red.png"));
        assert!(renderer.has_cached_texture("bg/green.png"));
        assert_eq!(renderer.cached_texture_count(), 1);
        assert_eq!(renderer.vram_used_bytes(), 1024);

        // 使用绿色真实纹理作为背景并执行无头 GPU 渲染，验证中心像素呈高绿低红
        let mut stage = StageState::new();
        stage.background_uri = Some("bg/green.png".to_owned());
        let rgba = renderer.render_headless_rgba(&stage);
        let center_offset = ((32 * 64) + 32) * 4;
        let r = rgba[center_offset];
        let g = rgba[center_offset + 1];
        assert!(
            g > 180 && r < 60,
            "expected green textured pixel, got R={r} G={g}"
        );
    }

    #[test]
    fn default_stage_is_pure_2d_and_supports_animated_gif_25d_and_glb_3d() {
        let mut stage = StageState::new();
        assert_eq!(stage.stage_3d_perspective, 0.0);
        assert!(stage.active_3d_scene.is_none());

        let Ok(mut renderer) = StageGpuRenderer::new_headless(96, 96) else {
            return;
        };

        // 1. 构造 2 帧动态 GIF（红帧 + 蓝帧），验证动图多帧解码与循环纹理缓存
        let mut gif_bytes = Vec::new();
        {
            let mut enc = image::codecs::gif::GifEncoder::new(&mut gif_bytes);
            let f1 = image::Frame::from_parts(
                image::RgbaImage::from_pixel(8, 8, image::Rgba([230, 30, 30, 255])),
                0,
                0,
                image::Delay::from_numer_denom_ms(50, 1),
            );
            let f2 = image::Frame::from_parts(
                image::RgbaImage::from_pixel(8, 8, image::Rgba([30, 30, 230, 255])),
                0,
                0,
                image::Delay::from_numer_denom_ms(50, 1),
            );
            enc.encode_frames([f1, f2]).expect("encode gif frames");
        }
        renderer
            .upload_image_bytes("bg/loop.gif", &gif_bytes)
            .expect("upload animated gif");
        assert!(renderer.has_animated_textures());

        // 2. 构造合法最小二进制 .glb（面向镜头的红色三角形），验证原生 wgpu 3D 渲染管线
        let verts: [[f32; 3]; 3] = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]];
        let normals: [[f32; 3]; 3] = [[0.0, 0.0, 1.0]; 3];
        let mut bin = Vec::new();
        for v in &verts {
            for f in v {
                bin.extend_from_slice(&f.to_le_bytes());
            }
        }
        for n in &normals {
            for f in n {
                bin.extend_from_slice(&f.to_le_bytes());
            }
        }
        let json_str = format!(
            r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":{}}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":36}},{{"buffer":0,"byteOffset":36,"byteLength":36}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[-1,-1,0],"max":[1,1,0]}},{{"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"}}],"materials":[{{"pbrMetallicRoughness":{{"baseColorFactor":[0.95,0.35,0.40,1.0]}}}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1}},"material":0}}]}}]}}"#,
            bin.len()
        );
        let mut json_bytes = json_str.into_bytes();
        while json_bytes.len() % 4 != 0 {
            json_bytes.push(b' ');
        }
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let total_len = (12 + 8 + json_bytes.len() + 8 + bin.len()) as u32;
        let mut glb = Vec::with_capacity(total_len as usize);
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&total_len.to_le_bytes());
        glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        glb.extend_from_slice(b"JSON");
        glb.extend_from_slice(&json_bytes);
        glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        glb.extend_from_slice(b"BIN\0");
        glb.extend_from_slice(&bin);

        renderer
            .upload_gltf_bytes("3d/crystal.glb", &glb)
            .expect("upload glb mesh");
        assert!(renderer.has_cached_mesh("3d/crystal.glb"));

        // 3. 同时启用 2.5D 透视 + 动态背景 + 3D 模型渲染，验证中心区域输出高亮 3D 模型像素
        stage.stage_3d_perspective = 0.5;
        stage.mouse_norm_offset = [0.1, -0.05];
        stage.active_3d_scene = Some(Stage3dScene {
            model_uri: "3d/crystal.glb".to_owned(),
            camera_distance: 2.6,
            camera_pitch_deg: 0.0,
            camera_yaw_deg: 0.0,
            auto_rotate_deg_per_sec: 0.0,
        });
        let rgba = renderer.render_headless_rgba(&stage);
        let center_offset = ((48 * 96) + 48) * 4;
        assert!(
            rgba[center_offset] > 120,
            "expected lit 3D triangle at center, got RGBA={:?}",
            &rgba[center_offset..center_offset + 4]
        );
    }
}
