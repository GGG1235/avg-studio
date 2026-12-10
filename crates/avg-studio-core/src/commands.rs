//! 双端原生壳与无头 Studio 核心之间的 CQRS 指令契约与增量状态类型。

use avg_i18n::I18nError;
use avg_schema::{BlockId, ChapterId, FragmentId, Project, SaveSlot, SchemaError, StoryBlock};
use avg_stage::StageState;
use avg_vfs::VfsError;
use avg_vm::{VmError, VmStepOutcome};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// 编辑器内核操作错误。
#[derive(Debug, Error)]
pub enum StudioError {
    #[error(transparent)]
    I18n(#[from] I18nError),

    #[error(transparent)]
    Schema(#[from] SchemaError),

    #[error(transparent)]
    Vm(#[from] VmError),

    #[error(transparent)]
    Vfs(#[from] VfsError),

    #[error("project file io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("target fragment '{fragment_id}' not found in chapter '{chapter_id}'")]
    FragmentNotFound {
        chapter_id: String,
        fragment_id: String,
    },

    #[error("target block '{block_id}' not found")]
    BlockNotFound { block_id: String },

    #[error("save slot {slot_index} is empty")]
    SaveSlotEmpty { slot_index: u32 },
}

/// 双端原生壳向 Rust 内核发送的单向编辑与控制指令。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum EditorCommand {
    /// 创建空白工程并清空撤销历史。
    CreateBlankProject {
        project_id: String,
        project_name: String,
    },
    /// 从原始 JSON 字符串加载并校验外部工程。
    LoadProjectJson { raw_json: String },
    /// 从本地磁盘路径打开并校验 `project.json` 工程文件。
    OpenProjectFile { path: String },
    /// 将当前工程序列化保存到本地磁盘路径。
    SaveProjectFile { path: String },
    /// 将当前工程及关联本地素材打包导出为独立加密 `.avgpak` 游戏目录。
    ExportStandalonePackage { output_dir: String },
    /// 运行时热切换编辑器界面语言（如 `zh-CN` <-> `en-US`）。
    SetLocale { locale: String },
    /// 在指定章节片段的给定位置插入一块指令积木。
    InsertBlock {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        index: usize,
        block: StoryBlock,
    },
    /// 删除指定积木块。
    RemoveBlock {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        block_id: BlockId,
    },
    /// 在智能检查器中整块替换更新任意类型积木的完整属性（支持全部 8 种 M1 积木类型）。
    ReplaceBlock {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        block: StoryBlock,
    },
    /// 更新对话或旁白积木的正文内容（高频输入场景）。
    UpdateBlockText {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        block_id: BlockId,
        new_text: String,
    },
    /// 从工程起点启动实时舞台预览。
    StartPreviewFromStart,
    /// 从选中的目标积木快速前向模拟并启动预览。
    StartPreviewAtBlock { block_id: BlockId },
    /// 推进一次实时预览舞台。
    StepPreview,
    /// 在实时预览中响应玩家的分支选项点击。
    ChoosePreviewBranch { option_index: usize },
    /// 在实时预览中单步或多步回滚（Rollback）。
    RollbackPreview { steps: usize },
    /// 在预览态保存当前进度到指定槽位。
    SavePreviewSlot { slot_index: u32 },
    /// 在预览态读取指定存档槽位并恢复舞台与变量。
    LoadPreviewSlot { slot_index: u32 },
    /// 撤销上一步可逆编辑事务。
    Undo,
    /// 重做上一步已撤销的编辑事务。
    Redo,
}

/// 返回给原生 UI 壳的细粒度局部变更载荷（避免每次敲字全量序列化工程）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StudioDeltaKind {
    /// 整个工程已被替换（新建或打开工程后触发一次全量列表刷新）。
    ProjectReloaded {
        project_id: String,
        project_name: String,
    },
    /// 工程已成功写入磁盘路径。
    ProjectSaved { path: String },
    /// 独立加密游戏包导出完毕。
    PackageExported {
        output_dir: String,
        pak_path: String,
    },
    /// 激活语言已切换，原生壳应立即刷新菜单、工具栏与检查器词条。
    LocaleChanged { locale: String },
    /// 单个积木被插入。
    BlockInserted {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        index: usize,
        block: StoryBlock,
    },
    /// 单个积木被移除。
    BlockRemoved {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        block_id: BlockId,
    },
    /// 单个积木完整属性已在检查器中替换。
    BlockReplaced {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        block: StoryBlock,
    },
    /// 单个积木正文已局部更新。
    BlockTextUpdated { block_id: BlockId, new_text: String },
    /// 实时预览舞台状态已推进、分支跳转、读档或回滚。
    PreviewUpdated {
        stage: StageState,
        outcome: Option<VmStepOutcome>,
        rollback_depth: usize,
    },
    /// 预览态存档槽位已写入。
    SaveSlotCaptured { slot: SaveSlot },
    /// 当前无剩余可撤销或可重做记录。
    NoOp,
}

/// 每次指令执行后返回给原生壳的增量响应信封。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudioDelta {
    pub revision: u64,
    pub active_locale: String,
    pub undo_count: usize,
    pub redo_count: usize,
    pub payload: StudioDeltaKind,
}

/// 用于初次挂载窗口或重打开工程时的工作区概览快照。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudioSnapshot {
    pub revision: u64,
    pub active_locale: String,
    pub undo_count: usize,
    pub redo_count: usize,
    pub project: Project,
    pub preview_stage: Option<StageState>,
}
