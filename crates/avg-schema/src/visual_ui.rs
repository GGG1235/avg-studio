//! Visual UI 声明式界面架构、4 套官方主题皮肤预设与物理语义输入绑定契约。
//!
//! 设计要点：
//! 1. 将 11 个系统界面槽位与对话框抽象为声明式节点树（九宫格底板、五态交互按钮、高级渐变/贴图文字与外描边）。
//! 2. 内置 4 套完整主题调色与排版契约（现代极简玻璃、校园手账、水墨漫画、古典书卷），支持一键整套换肤或单槽位独立替换。

use crate::SystemSlot;
use serde::{Deserialize, Serialize};

/// 内置 4 套完整 Visual UI 主题皮肤标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VisualUiThemeId {
    #[default]
    ModernMinimal,
    CampusNotes,
    ComicInk,
    ClassicalFolio,
}

impl VisualUiThemeId {
    /// 获取主题在 `avg-i18n` 中的菜单名称词条键。
    pub fn title_i18n_key(self) -> &'static str {
        match self {
            Self::ModernMinimal => "menu.theme.modern_minimal",
            Self::CampusNotes => "menu.theme.campus_notes",
            Self::ComicInk => "menu.theme.comic_ink",
            Self::ClassicalFolio => "menu.theme.classical_folio",
        }
    }

    /// 返回该主题对应的对话框底板线性 RGBA 色彩与文字主色，供硬件舞台预览即时响应换肤。
    pub fn stage_palette(self) -> ([f32; 4], [f32; 4]) {
        match self {
            Self::ModernMinimal => ([0.04, 0.05, 0.08, 0.84], [0.95, 0.96, 0.98, 1.0]),
            Self::CampusNotes => ([0.96, 0.94, 0.88, 0.94], [0.18, 0.20, 0.24, 1.0]),
            Self::ComicInk => ([0.08, 0.08, 0.09, 0.95], [1.00, 0.92, 0.35, 1.0]),
            Self::ClassicalFolio => ([0.16, 0.11, 0.08, 0.92], [0.94, 0.87, 0.74, 1.0]),
        }
    }
}

/// 引擎内置的 5 大核心物理输入语义动作（`internal.input.*`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SemanticInputAction {
    #[serde(rename = "internal.input.advance")]
    Advance,
    #[serde(rename = "internal.input.skip")]
    Skip,
    #[serde(rename = "internal.input.auto-toggle")]
    AutoToggle,
    #[serde(rename = "internal.input.hide-dialogue")]
    HideDialogue,
    #[serde(rename = "internal.input.replay-voice")]
    ReplayVoice,
}

/// 渐变色标定义（位置百分比 `0.0..=100.0`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    pub color_hex: String,
    pub position_percent: f32,
}

/// 文字纹理贴图映射作用域。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureFillScope {
    #[default]
    ContinuousText,
    PerGlyph,
}

/// 高级文字填充样式（纯色、多色标线性/径向渐变或图片纹理填充，始终保留可读兜底色）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum TextFillStyle {
    Solid {
        color_hex: String,
    },
    LinearGradient {
        angle_deg: f32,
        stops: Vec<GradientStop>,
        fallback_hex: String,
    },
    RadialGradient {
        center_x_percent: f32,
        center_y_percent: f32,
        stops: Vec<GradientStop>,
        fallback_hex: String,
    },
    ImageTexture {
        asset_uri: String,
        scale_percent: f32,
        scope: TextureFillScope,
        fallback_hex: String,
    },
}

/// 不侵占字面内部面积的外描边样式。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextOuterStroke {
    pub width_px: f32,
    pub color_hex: String,
}

/// 单层文字阴影定义（数组顺序即绘制叠放顺序）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextDropShadow {
    pub offset_x_px: f32,
    pub offset_y_px: f32,
    pub blur_px: f32,
    pub color_hex: String,
}

/// 可复用于普通按钮标签、说话人姓名栏与对话正文的完整文字外观描述。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisualTextAppearance {
    pub font_size_px: f32,
    pub line_height_px: f32,
    pub fill: TextFillStyle,
    pub outer_stroke: Option<TextOuterStroke>,
    pub shadows: Vec<TextDropShadow>,
}

/// 五态交互按钮贴图或色彩配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ButtonFiveStates {
    pub normal_style: String,
    pub hover_style: String,
    pub pressed_style: String,
    pub disabled_style: String,
    pub focus_style: String,
}

/// Visual UI 声明式布局树节点。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "node_type", rename_all = "kebab-case")]
pub enum VisualUiNode {
    /// 九宫格可拉伸面板容器。
    NineSlicePanel {
        id: String,
        rect_percent: [f32; 4],
        background_hex: String,
        slice_insets_px: [u16; 4],
        children: Vec<VisualUiNode>,
    },
    /// 文本展示标签（支持绑定动态运行时数据键，如 `{speaker}`、`{dialogue_text}`）。
    TextLabel {
        id: String,
        rect_percent: [f32; 4],
        binding_or_i18n_key: String,
        appearance: VisualTextAppearance,
    },
    /// 五态交互按钮（点击后触发系统槽位跳转或语义动作）。
    InteractiveButton {
        id: String,
        rect_percent: [f32; 4],
        label_i18n_key: String,
        action_target: String,
        states: ButtonFiveStates,
    },
}

/// 承载单个系统槽位（如标题页、存档页、历史回看页）的完整声明式界面文档。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisualUiDocument {
    pub id: String,
    pub slot: SystemSlot,
    pub theme: VisualUiThemeId,
    pub root: VisualUiNode,
}
