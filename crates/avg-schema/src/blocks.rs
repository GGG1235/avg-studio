//! 全量内置指令积木（Story Blocks）、22 参数镜头后处理滤镜与 55 种规则遮罩/着色器转场契约。
//!
//! 设计要点：
//! 1. 完整覆盖视觉小说演出的 6 大类核心积木，所有枚举变体采用穷尽匹配以确保编译器检查全链路。
//! 2. `CameraFilterParams` 提供 `is_identity()` 恒等快判，使未开启滤镜的常规帧在渲染端零开销直通跳过后处理 Pass。

use crate::{BlockId, FragmentId, VariableValue};
use serde::{Deserialize, Serialize};

/// 16:9 舞台九宫格对齐锚点。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnchorPoint {
    TopLeft,
    TopCenter,
    TopRight,
    MiddleLeft,
    #[default]
    Center,
    MiddleRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl AnchorPoint {
    /// 将九宫格锚点映射为舞台预设归一化百分比坐标 `(x%, y%)`。
    pub fn preset_percent(self) -> (f32, f32) {
        match self {
            Self::TopLeft => (20.0, 25.0),
            Self::TopCenter => (50.0, 25.0),
            Self::TopRight => (80.0, 25.0),
            Self::MiddleLeft => (25.0, 55.0),
            Self::Center => (50.0, 55.0),
            Self::MiddleRight => (75.0, 55.0),
            Self::BottomLeft => (25.0, 82.0),
            Self::BottomCenter => (50.0, 82.0),
            Self::BottomRight => (75.0, 82.0),
        }
    }
}

/// 对话框呈现样式槽位类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DialogueStyleKind {
    #[default]
    BottomAdv,
    CinematicCentered,
    ComicBubble,
    FullScreenNvl,
    HandwrittenNote,
}

/// 多层景深复合场景中的单层视差背景定义。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParallaxLayer {
    pub layer_id: String,
    pub image_uri: String,
    /// 视差位移权重（`0.0` 为远景天空不动，`1.0` 为前景大幅跟随）。
    pub parallax_factor: f32,
    pub z_order: i32,
}

/// 55 种内置场景过渡转场（包含 40 种规则灰度遮罩 `mask_index: 0..=39` 与 15 种专用着色器转场）。
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum TransitionKind {
    #[default]
    Dissolve,
    WipeLeft,
    WipeRight,
    WipeUp,
    WipeDown,
    BlindsHorizontal {
        strips: u8,
    },
    BlindsVertical {
        strips: u8,
    },
    IrisCircle,
    ClockSweep,
    DiamondGrid,
    InkSlash,
    SmokeReveal,
    GlitchCut,
    PageCurl,
    Mosaic,
    ZoomBlur,
    /// 40 种程序化/贴图规则遮罩（`mask_index` 取值 `0..=39`，覆盖扇形、螺旋、羽化噪声、斜切条带等图案）。
    RuleMask {
        mask_index: u8,
        softness: f32,
    },
}

/// 精灵程序化预设动作种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpriteMotionPreset {
    Jump,
    Shiver,
    Nod,
    Breathe,
    RecoilFlash,
    Pace,
}

/// 补间缓动曲线类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EasingCurve {
    Linear,
    EaseIn,
    EaseOut,
    #[default]
    EaseInOut,
}

/// 虚拟摄像机 22 项 WGSL 后处理滤镜参数集（默认值严格对应视觉恒等变换）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraFilterParams {
    pub vignette: f32,
    pub exposure: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub temperature: f32,
    pub lut_intensity: f32,
    pub bloom: f32,
    pub godray: f32,
    pub chromatic_aberration: f32,
    pub film_grain: f32,
    pub shockwave: f32,
    pub glitch: f32,
    pub crt_scanlines: f32,
    pub pixelate: f32,
    pub sharpen: f32,
    pub radial_blur: f32,
    pub motion_blur: f32,
    pub zoom_blur: f32,
    pub dof_blur: f32,
    pub sepia: f32,
    pub invert: f32,
}

impl Default for CameraFilterParams {
    fn default() -> Self {
        Self {
            vignette: 0.0,
            exposure: 0.0,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            temperature: 0.0,
            lut_intensity: 0.0,
            bloom: 0.0,
            godray: 0.0,
            chromatic_aberration: 0.0,
            film_grain: 0.0,
            shockwave: 0.0,
            glitch: 0.0,
            crt_scanlines: 0.0,
            pixelate: 0.0,
            sharpen: 0.0,
            radial_blur: 0.0,
            motion_blur: 0.0,
            zoom_blur: 0.0,
            dof_blur: 0.0,
            sepia: 0.0,
            invert: 0.0,
        }
    }
}

impl CameraFilterParams {
    /// 判断全部 22 项滤镜参数是否均处于无损恒等状态；为 `true` 时渲染管线直接跳过后处理 Pass。
    pub fn is_identity(&self) -> bool {
        const EPS: f32 = 1e-4;
        self.vignette.abs() < EPS
            && self.exposure.abs() < EPS
            && self.brightness.abs() < EPS
            && (self.contrast - 1.0).abs() < EPS
            && (self.saturation - 1.0).abs() < EPS
            && self.temperature.abs() < EPS
            && self.lut_intensity.abs() < EPS
            && self.bloom.abs() < EPS
            && self.godray.abs() < EPS
            && self.chromatic_aberration.abs() < EPS
            && self.film_grain.abs() < EPS
            && self.shockwave.abs() < EPS
            && self.glitch.abs() < EPS
            && self.crt_scanlines.abs() < EPS
            && self.pixelate.abs() < EPS
            && self.sharpen.abs() < EPS
            && self.radial_blur.abs() < EPS
            && self.motion_blur.abs() < EPS
            && self.zoom_blur.abs() < EPS
            && self.dof_blur.abs() < EPS
            && self.sepia.abs() < EPS
            && self.invert.abs() < EPS
    }
}

/// 幕布与电影宽银幕黑边形态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurtainMode {
    #[default]
    FullScreen,
    CinematicLetterbox,
}

/// 环境 GPU 粒子预设类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticlePreset {
    #[default]
    Snow,
    Sakura,
    Rain,
    Fireflies,
    DustMotes,
    Embers,
}

/// 分支选项中的单个玩家可选项定义。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceOption {
    pub label: String,
    pub target_fragment_id: FragmentId,
    #[serde(default)]
    pub visible_if_flag: Option<String>,
    #[serde(default)]
    pub required_flag: Option<String>,
}

/// 变量比较运算符。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompareOp {
    Eq,
    Ne,
    Gt,
    Gte,
    Lt,
    Lte,
}

/// 音频通道分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioChannel {
    Bgm,
    Se,
    Voice,
    Ambience,
}

/// 等待指令同步策略（避免布尔参数陷阱）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitPolicy {
    #[default]
    FixedDuration,
    WaitForAsyncAnimations,
}

/// 时间轴演出段内的单条按毫秒触发的关键帧事件。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineKeyframe {
    pub offset_ms: u32,
    pub action: Box<StoryBlock>,
}

/// 全量内置指令积木定义（涵盖叙事文本、多层舞台、镜头滤镜、音视频、控制流及时间轴演出段）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum StoryBlock {
    Dialogue {
        id: BlockId,
        speaker: String,
        #[serde(default)]
        portrait_id: Option<String>,
        text: String,
        #[serde(default)]
        voice_uri: Option<String>,
    },
    Narration {
        id: BlockId,
        text: String,
    },
    FloatingText {
        id: BlockId,
        text: String,
        x_percent: f32,
        y_percent: f32,
        duration_ms: u32,
    },
    SwitchDialogueStyle {
        id: BlockId,
        style: DialogueStyleKind,
    },
    Comment {
        id: BlockId,
        note: String,
    },
    Scene {
        id: BlockId,
        scene_id: String,
        background_uri: String,
        #[serde(default)]
        parallax_layers: Vec<ParallaxLayer>,
        #[serde(default)]
        mouse_parallax_amplitude: f32,
        #[serde(default)]
        auto_add_to_gallery: bool,
        #[serde(default)]
        transition: TransitionKind,
        transition_ms: u32,
    },
    DestroyScene {
        id: BlockId,
        scene_id: String,
    },
    CharacterStage {
        id: BlockId,
        character_id: String,
        portrait_uri: String,
        #[serde(default)]
        anchor: AnchorPoint,
        x_percent: f32,
        y_percent: f32,
        #[serde(default = "default_unit_f32")]
        scale: f32,
    },
    RemoveCharacter {
        id: BlockId,
        character_id: String,
        fade_ms: u32,
    },
    AnimateSprite {
        id: BlockId,
        character_id: String,
        preset: SpriteMotionPreset,
        duration_ms: u32,
    },
    PortraitStyleRule {
        id: BlockId,
        highlight_active_speaker: bool,
        inactive_dim_factor: f32,
    },
    Camera {
        id: BlockId,
        offset_x: f32,
        offset_y: f32,
        #[serde(default = "default_unit_f32")]
        zoom: f32,
        #[serde(default)]
        filters: CameraFilterParams,
        #[serde(default)]
        easing: EasingCurve,
        duration_ms: u32,
    },
    ResetCamera {
        id: BlockId,
        duration_ms: u32,
    },
    Curtain {
        id: BlockId,
        closed: bool,
        #[serde(default)]
        mode: CurtainMode,
        color_hex: String,
        duration_ms: u32,
    },
    Particle {
        id: BlockId,
        enabled: bool,
        preset: ParticlePreset,
        #[serde(default)]
        intensity: f32,
        #[serde(default)]
        between_layer_z: Option<i32>,
    },
    Sound {
        id: BlockId,
        channel: AudioChannel,
        audio_uri: String,
        loop_playback: bool,
    },
    StopSound {
        id: BlockId,
        channel: AudioChannel,
        fade_out_ms: u32,
    },
    Video {
        id: BlockId,
        video_uri: String,
        skippable: bool,
        alpha_overlay: bool,
    },
    StopVideo {
        id: BlockId,
    },
    Branch {
        id: BlockId,
        options: Vec<ChoiceOption>,
        #[serde(default)]
        timeout_ms: Option<u32>,
    },
    If {
        id: BlockId,
        variable_key: String,
        op: CompareOp,
        expected: VariableValue,
        then_blocks: Vec<StoryBlock>,
        else_blocks: Vec<StoryBlock>,
    },
    SetVar {
        id: BlockId,
        variable_key: String,
        value: VariableValue,
        #[serde(default)]
        persistent_global: bool,
    },
    Wait {
        id: BlockId,
        duration_ms: u32,
        #[serde(default)]
        policy: WaitPolicy,
    },
    CallFragment {
        id: BlockId,
        target_fragment_id: FragmentId,
    },
    ReturnToEntry {
        id: BlockId,
    },
    PerformanceSegment {
        id: BlockId,
        name: String,
        duration_ms: u32,
        keyframes: Vec<TimelineKeyframe>,
    },
    ShowExtensionUi {
        id: BlockId,
        extension_ui_id: String,
    },
    CallExtensionFunction {
        id: BlockId,
        method_target: String,
        payload_json: String,
    },
}

fn default_unit_f32() -> f32 {
    1.0
}

impl StoryBlock {
    /// 提取任意积木变体的强类型唯一 ID。
    pub fn id(&self) -> &BlockId {
        match self {
            Self::Dialogue { id, .. }
            | Self::Narration { id, .. }
            | Self::FloatingText { id, .. }
            | Self::SwitchDialogueStyle { id, .. }
            | Self::Comment { id, .. }
            | Self::Scene { id, .. }
            | Self::DestroyScene { id, .. }
            | Self::CharacterStage { id, .. }
            | Self::RemoveCharacter { id, .. }
            | Self::AnimateSprite { id, .. }
            | Self::PortraitStyleRule { id, .. }
            | Self::Camera { id, .. }
            | Self::ResetCamera { id, .. }
            | Self::Curtain { id, .. }
            | Self::Particle { id, .. }
            | Self::Sound { id, .. }
            | Self::StopSound { id, .. }
            | Self::Video { id, .. }
            | Self::StopVideo { id }
            | Self::Branch { id, .. }
            | Self::If { id, .. }
            | Self::SetVar { id, .. }
            | Self::Wait { id, .. }
            | Self::CallFragment { id, .. }
            | Self::ReturnToEntry { id }
            | Self::PerformanceSegment { id, .. }
            | Self::ShowExtensionUi { id, .. }
            | Self::CallExtensionFunction { id, .. } => id,
        }
    }

    /// 返回该积木类型对应的多语言标题词条键。
    pub fn title_i18n_key(&self) -> &'static str {
        match self {
            Self::Dialogue { .. } => "block.dialogue.title",
            Self::Narration { .. } => "block.narration.title",
            Self::FloatingText { .. } => "block.floating_text.title",
            Self::SwitchDialogueStyle { .. } => "block.switch_dialogue_style.title",
            Self::Comment { .. } => "block.comment.title",
            Self::Scene { .. } => "block.scene.title",
            Self::DestroyScene { .. } => "block.destroy_scene.title",
            Self::CharacterStage { .. } => "block.character_stage.title",
            Self::RemoveCharacter { .. } => "block.remove_character.title",
            Self::AnimateSprite { .. } => "block.animate_sprite.title",
            Self::PortraitStyleRule { .. } => "block.portrait_style_rule.title",
            Self::Camera { .. } => "block.camera.title",
            Self::ResetCamera { .. } => "block.reset_camera.title",
            Self::Curtain { .. } => "block.curtain.title",
            Self::Particle { .. } => "block.particle.title",
            Self::Sound { .. } => "block.sound.title",
            Self::StopSound { .. } => "block.stop_sound.title",
            Self::Video { .. } => "block.video.title",
            Self::StopVideo { .. } => "block.stop_video.title",
            Self::Branch { .. } => "block.branch.title",
            Self::If { .. } => "block.if.title",
            Self::SetVar { .. } => "block.set_var.title",
            Self::Wait { .. } => "block.wait.title",
            Self::CallFragment { .. } => "block.call_fragment.title",
            Self::ReturnToEntry { .. } => "block.return_to_entry.title",
            Self::PerformanceSegment { .. } => "block.performance_segment.title",
            Self::ShowExtensionUi { .. } => "block.show_extension_ui.title",
            Self::CallExtensionFunction { .. } => "block.call_extension_fn.title",
        }
    }
}
