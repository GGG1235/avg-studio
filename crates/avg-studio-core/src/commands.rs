//! 双端原生壳与无头 Studio 核心之间的 CQRS 指令契约与增量状态类型。

use crate::diagnostics::PerformanceAuditReport;
use crate::export::ExportTarget;
use crate::flow_graph::ChapterFlowGraph;
use crate::inspector::InspectorAssistContext;
use crate::time_machine::{SnapshotMeta, TimeMachineError};
use avg_ai::{VoiceAlignmentProposal, VoiceTranscriptInput};
use avg_audio::BgmLoopMarker;
use avg_database::{DatabaseError, DatabaseRow, GameDatabase};
use avg_ext_host::{ExtensionError, ExtensionManifest};
use avg_i18n::I18nError;
use avg_schema::{
    AnchorPoint, BlockId, ChapterId, FragmentId, InGameUiSkin, Project, SaveSlot, SchemaError,
    SteamConfig, StoryBlock, VisualUiDocument, VisualUiThemeId,
};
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

    #[error(transparent)]
    Database(#[from] DatabaseError),

    #[error(transparent)]
    TimeMachine(#[from] TimeMachineError),

    #[error(transparent)]
    Extension(#[from] ExtensionError),

    #[error("invalid steam config: {0}")]
    InvalidSteamConfig(String),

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
    CreateBlankProject {
        project_id: String,
        project_name: String,
    },
    LoadProjectJson {
        raw_json: String,
    },
    OpenProjectFile {
        path: String,
    },
    SaveProjectFile {
        path: String,
    },
    /// 在指定章节内新建一个空白剧情片段（预置一条对白积木，便于零代码作者创建分支路线与结局）。
    CreateFragment {
        chapter_id: ChapterId,
        name: String,
    },
    ExportStandalonePackage {
        output_dir: String,
        #[serde(default)]
        target: ExportTarget,
    },
    SetLocale {
        locale: String,
    },
    /// 一键切换全部 11 个系统 UI 槽位与舞台预览的 Visual UI 主题皮肤。
    SetProjectTheme {
        theme: VisualUiThemeId,
    },
    /// 实时自定义并持久化游戏内 UI 皮肤（强调色、对话框底色/透明度、圆角半径与底部 HUD 显隐）。
    UpdateInGameUiSkin {
        skin: InGameUiSkin,
    },
    /// 为指定积木（或分支选项 `block_id#opt0`）写入/清空特定语言下的剧本译文。
    SetBlockTranslation {
        key: String,
        locale: String,
        text: String,
    },
    InsertBlock {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        index: usize,
        block: StoryBlock,
    },
    RemoveBlock {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        block_id: BlockId,
    },
    ReplaceBlock {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        block: StoryBlock,
    },
    UpdateBlockText {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        block_id: BlockId,
        new_text: String,
    },
    /// 将 16:9 九宫格锚点快捷坐标应用到立绘上场或漂浮文字积木。
    ApplyAnchorPreset {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        block_id: BlockId,
        anchor: AnchorPoint,
    },
    /// 将 3×5 距离（远 72% / 中 100% / 近 130%）× 舞台水平站位矩阵应用到立绘积木（支持撤销/重做）。
    ApplyStageMatrix {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        block_id: BlockId,
        x_percent: f32,
        y_percent: f32,
        scale: f32,
    },
    /// 在同一剧本片段内调整指令积木顺序（支持撤销/重做）。
    MoveBlock {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        block_id: BlockId,
        delta: i32,
    },
    /// 实时调节当前预览舞台的 GPU 镜头缩放与滤镜参数（用于编辑器暗黑滑块实时调色预览）。
    SetPreviewCameraFilter {
        zoom: f32,
        vignette: f32,
        bloom: f32,
        saturation: f32,
        temperature: f32,
    },
    StartPreviewFromStart,
    StartPreviewAtBlock {
        block_id: BlockId,
    },
    StepPreview,
    ChoosePreviewBranch {
        option_index: usize,
    },
    /// 推进正在运行的时间轴演出段。
    TickPreviewTimeline {
        delta_ms: u32,
    },
    /// 暂停或恢复时间轴演出段（菜单打开或窗口最小化时触发）。
    SetPreviewPaused {
        paused: bool,
    },
    RollbackPreview {
        steps: usize,
    },
    SavePreviewSlot {
        slot_index: u32,
    },
    LoadPreviewSlot {
        slot_index: u32,
    },
    CreateTimeMachineSnapshot {
        label: String,
    },
    RestoreTimeMachineSnapshot {
        snapshot_id: i64,
    },
    ExportScriptCsv {
        path: String,
    },
    ImportScriptCsv {
        path: String,
    },
    ExportScriptMarkdown {
        path: String,
    },
    UpsertDatabaseRow {
        collection_id: String,
        row: DatabaseRow,
    },
    AutoAlignVoices {
        chapter_id: ChapterId,
        transcripts: Vec<VoiceTranscriptInput>,
    },
    SetBgmLoopMarker {
        marker: BgmLoopMarker,
    },
    /// 更新工程级 Steamworks 商业发行配置并做 App ID 合法性校验。
    UpdateSteamConfig {
        config: SteamConfig,
    },
    /// 校验并注册第三方沙箱扩展清单（强制命名空间隔离）。
    RegisterExtensionManifest {
        manifest: ExtensionManifest,
    },
    /// 执行静态显存（VRAM）预算与缺失磁盘素材诊断。
    RunPerformanceAudit,
    Undo,
    Redo,
}

/// 返回给原生 UI 壳的细粒度局部变更载荷。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StudioDeltaKind {
    ProjectReloaded {
        project_id: String,
        project_name: String,
    },
    ProjectSaved {
        path: String,
    },
    PackageExported {
        output_dir: String,
        pak_path: String,
    },
    LocaleChanged {
        locale: String,
    },
    ThemeChanged {
        theme: VisualUiThemeId,
    },
    BlockInserted {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        index: usize,
        block: StoryBlock,
    },
    BlockRemoved {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        block_id: BlockId,
    },
    BlockReplaced {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        block: StoryBlock,
    },
    BlockTextUpdated {
        block_id: BlockId,
        new_text: String,
    },
    PreviewUpdated {
        stage: Box<StageState>,
        outcome: Option<VmStepOutcome>,
        rollback_depth: usize,
    },
    SaveSlotCaptured {
        slot: SaveSlot,
    },
    TimeMachineSnapshotCreated {
        meta: SnapshotMeta,
    },
    ScriptSyncCompleted {
        path: String,
        affected_rows: usize,
    },
    DatabaseRowUpserted {
        collection_id: String,
        row_id: String,
    },
    VoiceAlignmentComputed {
        proposals: Vec<VoiceAlignmentProposal>,
    },
    BgmLoopMarkerUpdated {
        marker: BgmLoopMarker,
    },
    SteamConfigUpdated {
        config: SteamConfig,
    },
    ExtensionRegistered {
        extension_id: String,
    },
    PerformanceAuditCompleted {
        report: PerformanceAuditReport,
    },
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

/// 用于初次挂载窗口或重打开工程时的工作区概览快照（附带流程图、智能候选池与 11 槽位 UI 文档）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudioSnapshot {
    pub revision: u64,
    pub active_locale: String,
    pub undo_count: usize,
    pub redo_count: usize,
    pub project: Project,
    pub preview_stage: Option<StageState>,
    pub flow_graph: ChapterFlowGraph,
    pub inspector_assist: InspectorAssistContext,
    pub slot_documents: Vec<VisualUiDocument>,
    pub database: GameDatabase,
    pub snapshots: Vec<SnapshotMeta>,
}
