//! 项目、章节、剧本片段、28 种指令积木、11 大系统槽位与 Visual UI 的强类型数据契约。
//!
//! 设计要点：
//! 1. 遵循“仅在系统边界解析校验，内部信任强类型”原则：`parse_project_json` 在加载时一次性校验结构完整性。
//! 2. 严格对齐三端统一领域词汇（`Project`、`Chapter`、`Fragment`、`StoryBlock`、`SystemSlot`、`SaveSlot`、`PerformanceSegment`）。
//! 3. 所有积木、主题与系统槽位的界面名称只暴露语义化 i18n 键，绝不硬编码自然语言字符串。

pub mod blocks;
pub mod visual_ui;

pub use blocks::{
    AnchorPoint, AudioChannel, CameraFilterParams, ChoiceOption, CompareOp, CurtainMode,
    DialogueStyleKind, EasingCurve, ParallaxLayer, ParticlePreset, SpriteMotionPreset, StoryBlock,
    TimelineKeyframe, TransitionKind, WaitPolicy,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;
pub use visual_ui::{
    ButtonFiveStates, GradientStop, SemanticInputAction, TextDropShadow, TextFillStyle,
    TextOuterStroke, TextureFillScope, VisualTextAppearance, VisualUiDocument, VisualUiNode,
    VisualUiThemeId,
};

/// 默认场景转场持续时长（毫秒）。
pub const DEFAULT_TRANSITION_MS: u32 = 500;

/// 入口剧本片段的固定标准名称。
pub const ENTRY_FRAGMENT_NAME: &str = "main";

/// 强类型章节唯一标识。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChapterId(pub String);

/// 强类型剧本片段唯一标识。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FragmentId(pub String);

/// 强类型指令积木唯一标识。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BlockId(pub String);

/// 工程边界解析与结构校验错误；附带 i18n 诊断键供界面按激活语言渲染。
#[derive(Debug, Error, PartialEq, Eq)]
pub enum SchemaError {
    #[error("invalid project json: {0}")]
    InvalidJson(String),

    #[error("project must contain at least one chapter")]
    EmptyChapters,

    #[error("chapter '{chapter_name}' is missing entry fragment 'main'")]
    MissingMainFragment { chapter_name: String },
}

impl SchemaError {
    /// 返回对应的多语言诊断词条键，便于 UI 层统一翻译。
    pub fn i18n_key(&self) -> &'static str {
        match self {
            Self::InvalidJson(_) | Self::EmptyChapters => "diag.project.empty_chapters",
            Self::MissingMainFragment { .. } => "diag.chapter.missing_main_fragment",
        }
    }
}

/// 剧本运行时支持的变量值类型。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum VariableValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
}

/// 引擎级 11 大标准系统 UI 槽位（全部系统界面均通过槽位解耦，可被独立替换）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SystemSlot {
    #[serde(rename = "internal.system.loading")]
    Loading,
    #[serde(rename = "internal.system.title")]
    Title,
    #[serde(rename = "internal.system.toolbar")]
    Toolbar,
    #[serde(rename = "internal.system.save")]
    Save,
    #[serde(rename = "internal.system.load")]
    Load,
    #[serde(rename = "internal.system.settings")]
    Settings,
    #[serde(rename = "internal.system.history")]
    History,
    #[serde(rename = "internal.system.gallery")]
    Gallery,
    #[serde(rename = "internal.system.choice")]
    Choice,
    #[serde(rename = "internal.system.input")]
    Input,
    #[serde(rename = "internal.system.message")]
    Message,
}

impl SystemSlot {
    /// 返回全部 11 个标准系统槽位的固定枚举序列，供默认壳与主题切换器批量生成绑定。
    pub const ALL: [Self; 11] = [
        Self::Loading,
        Self::Title,
        Self::Toolbar,
        Self::Save,
        Self::Load,
        Self::Settings,
        Self::History,
        Self::Gallery,
        Self::Choice,
        Self::Input,
        Self::Message,
    ];

    /// 获取该系统槽位在 `avg-i18n` 中的显示名词条键。
    pub fn title_i18n_key(self) -> &'static str {
        match self {
            Self::Loading => "slot.loading.title",
            Self::Title => "slot.title.title",
            Self::Toolbar => "slot.toolbar.title",
            Self::Save => "slot.save.title",
            Self::Load => "slot.load.title",
            Self::Settings => "slot.settings.title",
            Self::History => "slot.history.title",
            Self::Gallery => "slot.gallery.title",
            Self::Choice => "slot.choice.title",
            Self::Input => "slot.input.title",
            Self::Message => "slot.message.title",
        }
    }
}

/// 章节内可复用的剧本片段。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fragment {
    pub id: FragmentId,
    pub name: String,
    pub blocks: Vec<StoryBlock>,
}

/// 独立剧本章节。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chapter {
    pub id: ChapterId,
    pub name: String,
    pub fragments: Vec<Fragment>,
}

impl Chapter {
    /// 获取章节入口 `main` 片段；已通过边界校验的章节内部必定存在入口片段。
    pub fn entry_fragment(&self) -> Option<&Fragment> {
        self.fragments
            .iter()
            .find(|f| f.name == ENTRY_FRAGMENT_NAME)
    }
}

/// 舞台基准分辨率配置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolution {
    pub width: u32,
    pub height: u32,
}

/// 子片段调用栈帧（支持在 `CallFragment` 子片段内部存档后精确返回父片段断点）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FragmentCallFrame {
    pub return_chapter_index: usize,
    pub return_fragment_id: FragmentId,
    pub return_block_index: usize,
}

/// 存档槽位持久化元数据。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveSlot {
    pub slot_index: u32,
    pub timestamp_utc_ms: u64,
    pub chapter_id: ChapterId,
    pub fragment_id: FragmentId,
    pub block_index: usize,
    #[serde(default)]
    pub call_stack: Vec<FragmentCallFrame>,
    pub summary_text: String,
    pub variables: BTreeMap<String, VariableValue>,
}

/// 时间轴演出段运行时快照信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerformanceSegment {
    pub id: BlockId,
    pub name: String,
    pub elapsed_ms: u32,
    pub duration_ms: u32,
    pub paused: bool,
}

/// Steam 商业发行集成配置（按项目显式开启，未开启或离线环境下所有调用均无错降级）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SteamConfig {
    pub enabled: bool,
    pub app_id: Option<u32>,
    pub cloud_saves: bool,
    pub overlay_auto_pause: bool,
    pub screenshots: bool,
}

/// 玩家/作者可自由定制的游戏内 UI 皮肤参数（圆角、毛玻璃透明度、强调色、底色与文字色）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InGameUiSkin {
    pub accent_hex: String,
    pub dialogue_bg_hex: String,
    pub dialogue_opacity: f32,
    pub text_hex: String,
    pub corner_radius_px: f32,
    pub hud_visible: bool,
}

impl Default for InGameUiSkin {
    fn default() -> Self {
        Self {
            accent_hex: "#F25C66".to_owned(),
            dialogue_bg_hex: "#0F121A".to_owned(),
            dialogue_opacity: 0.86,
            text_hex: "#F5F7FA".to_owned(),
            corner_radius_px: 14.0,
            hud_visible: true,
        }
    }
}

/// AVG 工程顶层聚合根。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub resolution: Resolution,
    #[serde(default)]
    pub active_theme: VisualUiThemeId,
    #[serde(default)]
    pub ui_skin: InGameUiSkin,
    #[serde(default)]
    pub steam: SteamConfig,
    pub initial_variables: BTreeMap<String, VariableValue>,
    pub system_bindings: BTreeMap<SystemSlot, String>,
    #[serde(default)]
    pub action_bindings: BTreeMap<SemanticInputAction, Vec<String>>,
    /// 剧本多语言译文表：`locale (如 "de-DE" / "ja-JP" / "en-US") -> (block_id 或 "branch_id#opt0" -> 译文)`。
    #[serde(default)]
    pub script_translations: BTreeMap<String, BTreeMap<String, String>>,
    pub chapters: Vec<Chapter>,
}

impl Project {
    /// 按当前语言代码解析指定积木或选项的剧本译文；若无译文则返回原始正文。
    pub fn resolve_localized_text<'a>(
        &'a self,
        locale: &str,
        key: &str,
        fallback: &'a str,
    ) -> &'a str {
        self.script_translations
            .get(locale)
            .and_then(|table| table.get(key))
            .map(String::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback)
    }

    /// 写入或清空指定语言下某条积木的剧本译文（空字符串自动移除覆盖项，恢复回退原文）。
    pub fn set_localized_text(&mut self, locale: &str, key: &str, text: String) {
        if text.trim().is_empty() {
            if let Some(table) = self.script_translations.get_mut(locale) {
                table.remove(key);
                if table.is_empty() {
                    self.script_translations.remove(locale);
                }
            }
        } else {
            self.script_translations
                .entry(locale.to_owned())
                .or_default()
                .insert(key.to_owned(), text);
        }
    }
    /// 创建一个绑定全部 11 个默认系统槽位与默认输入按键的最小合法空白工程。
    pub fn blank(project_id: impl Into<String>, project_name: impl Into<String>) -> Self {
        let entry_fragment = Fragment {
            id: FragmentId("frag-main".to_owned()),
            name: ENTRY_FRAGMENT_NAME.to_owned(),
            blocks: vec![
                StoryBlock::Scene {
                    id: BlockId("blk-scene-opening".to_owned()),
                    scene_id: "opening".to_owned(),
                    background_uri: "backgrounds/opening.webp".to_owned(),
                    parallax_layers: Vec::new(),
                    mouse_parallax_amplitude: 0.0,
                    auto_add_to_gallery: false,
                    transition: TransitionKind::Dissolve,
                    transition_ms: DEFAULT_TRANSITION_MS,
                },
                StoryBlock::Narration {
                    id: BlockId("blk-narration-opening".to_owned()),
                    text: "...".to_owned(),
                },
            ],
        };

        let first_chapter = Chapter {
            id: ChapterId("ch-01".to_owned()),
            name: "01".to_owned(),
            fragments: vec![entry_fragment],
        };

        let mut system_bindings = BTreeMap::new();
        for slot in SystemSlot::ALL {
            system_bindings.insert(
                slot,
                format!("builtin-default-shell/{:?}", slot).to_lowercase(),
            );
        }

        let mut action_bindings = BTreeMap::new();
        action_bindings.insert(
            SemanticInputAction::Advance,
            vec![
                "mousedown".to_owned(),
                "Space".to_owned(),
                "Enter".to_owned(),
            ],
        );
        action_bindings.insert(SemanticInputAction::Skip, vec!["Control".to_owned()]);
        action_bindings.insert(SemanticInputAction::AutoToggle, vec!["a".to_owned()]);
        action_bindings.insert(
            SemanticInputAction::HideDialogue,
            vec!["contextmenu".to_owned(), "Delete".to_owned()],
        );
        action_bindings.insert(SemanticInputAction::ReplayVoice, vec!["r".to_owned()]);

        Self {
            id: project_id.into(),
            name: project_name.into(),
            resolution: Resolution {
                width: 1920,
                height: 1080,
            },
            active_theme: VisualUiThemeId::ModernMinimal,
            ui_skin: InGameUiSkin::default(),
            steam: SteamConfig::default(),
            initial_variables: BTreeMap::new(),
            system_bindings,
            action_bindings,
            script_translations: BTreeMap::new(),
            chapters: vec![first_chapter],
        }
    }
}

/// 在文件加载边界解析并一次性校验工程结构不变量。
pub fn parse_project_json(raw_json: &str) -> Result<Project, SchemaError> {
    let project: Project =
        serde_json::from_str(raw_json).map_err(|err| SchemaError::InvalidJson(err.to_string()))?;

    if project.chapters.is_empty() {
        return Err(SchemaError::EmptyChapters);
    }

    for chapter in &project.chapters {
        if chapter.entry_fragment().is_none() {
            return Err(SchemaError::MissingMainFragment {
                chapter_name: chapter.name.clone(),
            });
        }
    }

    Ok(project)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_project_binds_all_eleven_slots_and_roundtrips() {
        let project = Project::blank("proj-demo", "Demo");
        assert_eq!(project.system_bindings.len(), 11);
        assert!(CameraFilterParams::default().is_identity());

        let serialized = serde_json::to_string_pretty(&project).expect("序列化必须成功");
        let parsed = parse_project_json(&serialized).expect("边界校验必须通过");
        assert_eq!(parsed, project);
    }

    #[test]
    fn rejects_chapter_without_main_fragment_at_boundary() {
        let mut project = Project::blank("proj-bad", "Bad");
        project.chapters[0].fragments.clear();
        let raw = serde_json::to_string(&project).expect("序列化必须成功");

        let err = parse_project_json(&raw).expect_err("缺少 main 片段必须在边界报错");
        assert_eq!(
            err,
            SchemaError::MissingMainFragment {
                chapter_name: "01".to_owned()
            }
        );
    }
}
