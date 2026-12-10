//! 项目、章节、剧本片段、指令积木与系统槽位的强类型数据契约。
//!
//! 设计要点：
//! 1. 遵循“仅在系统边界解析校验，内部信任强类型”原则：`parse_project_json` 在加载时一次性校验结构完整性。
//! 2. 严格对齐三端统一领域词汇（`Project`、`Chapter`、`Fragment`、`StoryBlock`、`SystemSlot`、`SaveSlot`）。
//! 3. 所有积木与系统槽位的界面名称只暴露语义化 i18n 键，绝不硬编码自然语言字符串。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// 默认场景转场持续时长（毫秒）。
pub const DEFAULT_TRANSITION_MS: u32 = 500;

/// 入口剧本片段的固定标准名称。
pub const ENTRY_FRAGMENT_NAME: &str = "main";

/// 强类型章节唯一标识，避免与片段 ID、积木 ID 在内部调用时混用。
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
    /// JSON 反序列化失败。
    #[error("invalid project json: {0}")]
    InvalidJson(String),

    /// 工程未包含任何章节。
    #[error("project must contain at least one chapter")]
    EmptyChapters,

    /// 指定章节缺少名为 `main` 的入口片段。
    #[error("chapter '{chapter_name}' is missing entry fragment 'main'")]
    MissingMainFragment { chapter_name: String },
}

impl SchemaError {
    /// 返回对应的多语言诊断词条键，便于 UI 层统一翻译。
    pub fn i18n_key(&self) -> &'static str {
        match self {
            Self::InvalidJson(_) => "diag.project.empty_chapters",
            Self::EmptyChapters => "diag.project.empty_chapters",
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

/// 分支选项中的单个玩家可选项定义。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceOption {
    pub label: String,
    pub target_fragment_id: FragmentId,
    /// 可选的变量布尔条件键；配置后仅当该布尔变量为真时才允许点击。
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
}

/// M1 阶段核心指令积木定义；后续里程碑在此枚举上做穷尽式扩展，由编译器保证全链路覆盖。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum StoryBlock {
    /// 角色对话积木。
    Dialogue {
        id: BlockId,
        speaker: String,
        portrait_id: Option<String>,
        text: String,
        voice_uri: Option<String>,
    },
    /// 无说话人旁白或全屏独白积木。
    Narration { id: BlockId, text: String },
    /// 场景背景切换积木。
    Scene {
        id: BlockId,
        scene_id: String,
        background_uri: String,
        transition_ms: u32,
    },
    /// 角色立绘上场与坐标变换积木（归一化百分比坐标 `0.0..=100.0`）。
    CharacterStage {
        id: BlockId,
        character_id: String,
        portrait_uri: String,
        x_percent: f32,
        y_percent: f32,
    },
    /// 玩家剧情分支选择积木。
    Branch {
        id: BlockId,
        options: Vec<ChoiceOption>,
    },
    /// 变量条件判断积木。
    If {
        id: BlockId,
        variable_key: String,
        op: CompareOp,
        expected: VariableValue,
        then_blocks: Vec<StoryBlock>,
        else_blocks: Vec<StoryBlock>,
    },
    /// 变量赋值积木。
    SetVar {
        id: BlockId,
        variable_key: String,
        value: VariableValue,
    },
    /// 多轨音频播放积木。
    Sound {
        id: BlockId,
        channel: AudioChannel,
        audio_uri: String,
        loop_playback: bool,
    },
}

impl StoryBlock {
    /// 提取任意积木变体的强类型唯一 ID。
    pub fn id(&self) -> &BlockId {
        match self {
            Self::Dialogue { id, .. }
            | Self::Narration { id, .. }
            | Self::Scene { id, .. }
            | Self::CharacterStage { id, .. }
            | Self::Branch { id, .. }
            | Self::If { id, .. }
            | Self::SetVar { id, .. }
            | Self::Sound { id, .. } => id,
        }
    }

    /// 返回该积木类型对应的多语言标题词条键。
    pub fn title_i18n_key(&self) -> &'static str {
        match self {
            Self::Dialogue { .. } => "block.dialogue.title",
            Self::Narration { .. } => "block.narration.title",
            Self::Scene { .. } => "block.scene.title",
            Self::CharacterStage { .. } => "block.character_stage.title",
            Self::Branch { .. } => "block.branch.title",
            Self::If { .. } => "block.if.title",
            Self::SetVar { .. } => "block.set_var.title",
            Self::Sound { .. } => "block.sound.title",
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

/// 存档槽位持久化元数据。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveSlot {
    pub slot_index: u32,
    pub timestamp_utc_ms: u64,
    pub chapter_id: ChapterId,
    pub fragment_id: FragmentId,
    pub block_index: usize,
    pub summary_text: String,
    pub variables: BTreeMap<String, VariableValue>,
}

/// 时间轴演出段元数据定义（播放期间锁定常规推进并在菜单/切后台时整段同步暂停）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerformanceSegment {
    pub id: BlockId,
    pub name: Option<String>,
    pub duration_ms: u32,
}

/// AVG 工程顶层聚合根。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub resolution: Resolution,
    pub initial_variables: BTreeMap<String, VariableValue>,
    pub system_bindings: BTreeMap<SystemSlot, String>,
    pub chapters: Vec<Chapter>,
}

impl Project {
    /// 创建一个最小合法空白工程（用于“新建项目”命令与测试基准）。
    pub fn blank(project_id: impl Into<String>, project_name: impl Into<String>) -> Self {
        let entry_fragment = Fragment {
            id: FragmentId("frag-main".to_owned()),
            name: ENTRY_FRAGMENT_NAME.to_owned(),
            blocks: vec![
                StoryBlock::Scene {
                    id: BlockId("blk-scene-opening".to_owned()),
                    scene_id: "opening".to_owned(),
                    background_uri: "backgrounds/opening.webp".to_owned(),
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

        Self {
            id: project_id.into(),
            name: project_name.into(),
            resolution: Resolution {
                width: 1920,
                height: 1080,
            },
            initial_variables: BTreeMap::new(),
            system_bindings: BTreeMap::new(),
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
    fn blank_project_roundtrips_and_passes_boundary_validation() {
        let project = Project::blank("proj-demo", "Demo");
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
