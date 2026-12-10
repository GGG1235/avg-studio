//! 编辑器无头内核（Headless Studio Core）。
//!
//! 模块划分：
//! - `commands`：CQRS 编辑指令与增量状态契约。
//! - `default_shell`：11 大系统 UI 槽位 × 4 套官方主题皮肤声明式生成器。
//! - `flow_graph`：BFS 拓扑分层流程图排版与孤立片段/断链静态诊断器。
//! - `inspector`：全局历史输入候选池、实时在场角色推导与 16:9 九宫格锚点表。
//! - `export`：`.avgpak` 加密容器出包流水线。

pub mod commands;
pub mod default_shell;
pub mod diagnostics;
pub mod export;
pub mod flow_graph;
pub mod inspector;
pub mod script_sync;
pub mod steam;
pub mod time_machine;

use avg_ai::align_voice_transcripts;
use avg_audio::BgmLoopMarker;
use avg_database::GameDatabase;
use avg_ext_host::ExtensionHost;
use avg_i18n::I18nCatalog;
use avg_schema::{
    AnchorPoint, BlockId, ChapterId, FragmentId, Project, SaveSlot, StoryBlock, VisualUiThemeId,
    parse_project_json,
};
use avg_stage::StageState;
use avg_vm::StoryVm;
pub use commands::{EditorCommand, StudioDelta, StudioDeltaKind, StudioError, StudioSnapshot};
use default_shell::build_default_shell_documents;
use diagnostics::audit_project_performance;
use flow_graph::{ChapterFlowGraph, analyze_chapter_flow};
use inspector::compute_inspector_assist;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use steam::SteamRuntimeClient;
use time_machine::TimeMachineStore;

/// 内部可逆编辑事务记录。
#[derive(Debug, Clone)]
enum UndoAction {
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
        previous_block: StoryBlock,
    },
    UpdateBlockText {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        block_id: BlockId,
        previous_text: String,
        new_text: String,
    },
    SetTheme {
        previous_theme: VisualUiThemeId,
    },
    MoveBlock {
        chapter_id: ChapterId,
        fragment_id: FragmentId,
        from_index: usize,
        to_index: usize,
    },
}

/// 无头 Studio 核心状态机。
pub struct StudioCore {
    revision: u64,
    i18n: I18nCatalog,
    project: Project,
    project_root_dir: Option<PathBuf>,
    database: GameDatabase,
    bgm_loops: BTreeMap<String, BgmLoopMarker>,
    time_machine: TimeMachineStore,
    extension_host: ExtensionHost,
    undo_stack: Vec<UndoAction>,
    redo_stack: Vec<UndoAction>,
    preview_vm: Option<StoryVm>,
    preview_saves: BTreeMap<u32, SaveSlot>,
    fallback_stage: StageState,
}

impl Default for StudioCore {
    fn default() -> Self {
        Self::new()
    }
}

impl StudioCore {
    /// 初始化 Studio 核心（默认语言 `zh-CN`，内置一份就绪空白工程并预启动首屏预览态）。
    pub fn new() -> Self {
        let project = Project::blank("proj-starter", "Starter Project");
        let mut preview_vm = StoryVm::new(Arc::new(project.clone()));
        let _ = preview_vm.step();

        let time_machine = TimeMachineStore::open_in_memory()
            .expect("in-memory sqlite time machine must initialize");

        Self {
            revision: 1,
            i18n: I18nCatalog::new(),
            project,
            project_root_dir: None,
            database: GameDatabase::with_starter_catalog(),
            bgm_loops: BTreeMap::new(),
            time_machine,
            extension_host: ExtensionHost::new(),
            undo_stack: Vec::with_capacity(64),
            redo_stack: Vec::with_capacity(32),
            preview_vm: Some(preview_vm),
            preview_saves: BTreeMap::new(),
            fallback_stage: StageState::new(),
        }
    }

    pub fn i18n(&self) -> &I18nCatalog {
        &self.i18n
    }

    pub fn active_stage(&self) -> &StageState {
        self.preview_vm
            .as_ref()
            .map_or(&self.fallback_stage, StoryVm::stage)
    }

    /// 返回当前打开工程所在的磁盘根目录（供内嵌 `wgpu` 预览视口直接流式读取 PNG/JPEG/WebP 贴图）。
    pub fn project_root_dir(&self) -> Option<&Path> {
        self.project_root_dir.as_deref()
    }

    /// 生成工作区完整快照（包含自动布局叙事流程图、静态诊断报告、候选池及 11 槽位主题 UI 文档）。
    pub fn snapshot(&self) -> StudioSnapshot {
        let first_chapter = &self.project.chapters[0];
        let flow_graph: ChapterFlowGraph = analyze_chapter_flow(first_chapter, &self.i18n);
        let entry_frag = first_chapter.entry_fragment();
        let inspector_assist = compute_inspector_assist(&self.project, entry_frag, None);
        let slot_documents = build_default_shell_documents(self.project.active_theme);
        let snapshots = self.time_machine.list_snapshots().unwrap_or_default();

        StudioSnapshot {
            revision: self.revision,
            active_locale: self.i18n.current_locale().to_owned(),
            undo_count: self.undo_stack.len(),
            redo_count: self.redo_stack.len(),
            project: self.project.clone(),
            preview_stage: Some(self.active_stage().clone()),
            flow_graph,
            inspector_assist,
            slot_documents,
            database: self.database.clone(),
            snapshots,
        }
    }

    /// 执行一条 `EditorCommand` 并返回增量 `StudioDelta`。
    pub fn dispatch(&mut self, command: EditorCommand) -> Result<StudioDelta, StudioError> {
        let payload = match command {
            EditorCommand::CreateBlankProject {
                project_id,
                project_name,
            } => {
                self.reset_with_project(Project::blank(&project_id, &project_name), None);
                StudioDeltaKind::ProjectReloaded {
                    project_id,
                    project_name,
                }
            }
            EditorCommand::LoadProjectJson { raw_json } => {
                let parsed = parse_project_json(&raw_json)?;
                let project_id = parsed.id.clone();
                let project_name = parsed.name.clone();
                self.reset_with_project(parsed, None);
                StudioDeltaKind::ProjectReloaded {
                    project_id,
                    project_name,
                }
            }
            EditorCommand::OpenProjectFile { path } => {
                let file_path = PathBuf::from(&path);
                let raw_json = fs::read_to_string(&file_path)?;
                let parsed = parse_project_json(&raw_json)?;
                let project_id = parsed.id.clone();
                let project_name = parsed.name.clone();
                let root_dir = file_path.parent().map(Path::to_path_buf);
                self.reset_with_project(parsed, root_dir);
                StudioDeltaKind::ProjectReloaded {
                    project_id,
                    project_name,
                }
            }
            EditorCommand::SaveProjectFile { path } => {
                let file_path = PathBuf::from(&path);
                if let Some(parent) = file_path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    fs::create_dir_all(parent)?;
                    self.project_root_dir = Some(parent.to_path_buf());
                }
                let formatted = serde_json::to_string_pretty(&self.project)
                    .map_err(|err| std::io::Error::other(err.to_string()))?;
                fs::write(&file_path, formatted)?;
                self.revision += 1;
                StudioDeltaKind::ProjectSaved { path }
            }
            EditorCommand::CreateFragment { chapter_id, name } => {
                let Some(chapter) = self
                    .project
                    .chapters
                    .iter_mut()
                    .find(|c| c.id == chapter_id)
                else {
                    return Err(StudioError::FragmentNotFound {
                        chapter_id: chapter_id.0,
                        fragment_id: name,
                    });
                };
                let mut counter = chapter.fragments.len() + 1;
                let mut new_id = FragmentId(format!("frag_{counter:02}"));
                while chapter.fragments.iter().any(|f| f.id == new_id) {
                    counter += 1;
                    new_id = FragmentId(format!("frag_{counter:02}"));
                }
                let trimmed = name.trim();
                let frag_name = if trimmed.is_empty() {
                    format!("route_{counter:02}")
                } else {
                    trimmed.to_owned()
                };
                let starter_block = StoryBlock::Narration {
                    id: BlockId(format!("blk_{}_start", new_id.0)),
                    text: "...".to_owned(),
                };
                chapter.fragments.push(avg_schema::Fragment {
                    id: new_id,
                    name: frag_name,
                    blocks: vec![starter_block],
                });
                self.revision += 1;
                StudioDeltaKind::ProjectReloaded {
                    project_id: self.project.id.clone(),
                    project_name: self.project.name.clone(),
                }
            }
            EditorCommand::ExportStandalonePackage { output_dir, target } => {
                let pak_path = export::export_standalone_package(
                    &self.project,
                    self.project_root_dir.as_deref(),
                    Path::new(&output_dir),
                    target,
                )?;
                self.revision += 1;
                StudioDeltaKind::PackageExported {
                    output_dir,
                    pak_path: pak_path.to_string_lossy().into_owned(),
                }
            }
            EditorCommand::SetLocale { locale } => {
                self.i18n.set_locale(&locale)?;
                if let Some(vm) = &mut self.preview_vm {
                    vm.set_active_locale(&locale);
                }
                self.revision += 1;
                StudioDeltaKind::LocaleChanged { locale }
            }
            EditorCommand::SetProjectTheme { theme } => {
                let previous_theme = self.project.active_theme;
                self.apply_theme(theme);
                self.undo_stack
                    .push(UndoAction::SetTheme { previous_theme });
                self.redo_stack.clear();
                self.revision += 1;
                StudioDeltaKind::ThemeChanged { theme }
            }
            EditorCommand::UpdateInGameUiSkin { skin } => {
                self.project.ui_skin = skin.clone();
                if let Some(vm) = &mut self.preview_vm {
                    vm.stage_mut().ui_skin = skin.clone();
                }
                self.fallback_stage.ui_skin = skin;
                let stage = Box::new(self.active_stage().clone());
                let rollback_depth = self.preview_vm.as_ref().map_or(0, StoryVm::rollback_len);
                self.revision += 1;
                StudioDeltaKind::PreviewUpdated {
                    stage,
                    outcome: None,
                    rollback_depth,
                }
            }
            EditorCommand::SetBlockTranslation { key, locale, text } => {
                self.project.set_localized_text(&locale, &key, text);
                let mut vm = StoryVm::new(Arc::new(self.project.clone()));
                vm.set_active_locale(self.i18n.current_locale());
                let outcome = vm
                    .fast_forward_to_block(&BlockId(key.clone()))
                    .unwrap_or_else(|_| vm.step());
                let stage = Box::new(vm.stage().clone());
                let rollback_depth = vm.rollback_len();
                self.preview_vm = Some(vm);
                self.revision += 1;
                StudioDeltaKind::PreviewUpdated {
                    stage,
                    outcome: Some(outcome),
                    rollback_depth,
                }
            }
            EditorCommand::InsertBlock {
                chapter_id,
                fragment_id,
                index,
                block,
            } => {
                let inserted_idx =
                    self.apply_insert_block(&chapter_id, &fragment_id, index, block.clone())?;
                self.undo_stack.push(UndoAction::RemoveBlock {
                    chapter_id: chapter_id.clone(),
                    fragment_id: fragment_id.clone(),
                    block_id: block.id().clone(),
                });
                self.redo_stack.clear();
                self.revision += 1;
                StudioDeltaKind::BlockInserted {
                    chapter_id,
                    fragment_id,
                    index: inserted_idx,
                    block,
                }
            }
            EditorCommand::RemoveBlock {
                chapter_id,
                fragment_id,
                block_id,
            } => {
                let (removed_idx, removed_block) =
                    self.apply_remove_block(&chapter_id, &fragment_id, &block_id)?;
                self.undo_stack.push(UndoAction::InsertBlock {
                    chapter_id: chapter_id.clone(),
                    fragment_id: fragment_id.clone(),
                    index: removed_idx,
                    block: removed_block,
                });
                self.redo_stack.clear();
                self.revision += 1;
                StudioDeltaKind::BlockRemoved {
                    chapter_id,
                    fragment_id,
                    block_id,
                }
            }
            EditorCommand::ReplaceBlock {
                chapter_id,
                fragment_id,
                block,
            } => {
                let previous_block =
                    self.apply_replace_block(&chapter_id, &fragment_id, block.clone())?;
                self.undo_stack.push(UndoAction::ReplaceBlock {
                    chapter_id: chapter_id.clone(),
                    fragment_id: fragment_id.clone(),
                    previous_block,
                });
                self.redo_stack.clear();
                self.revision += 1;
                StudioDeltaKind::BlockReplaced {
                    chapter_id,
                    fragment_id,
                    block,
                }
            }
            EditorCommand::UpdateBlockText {
                chapter_id,
                fragment_id,
                block_id,
                new_text,
            } => {
                let previous_text =
                    self.apply_update_block_text(&chapter_id, &fragment_id, &block_id, &new_text)?;
                self.undo_stack.push(UndoAction::UpdateBlockText {
                    chapter_id,
                    fragment_id,
                    block_id: block_id.clone(),
                    previous_text,
                    new_text: new_text.clone(),
                });
                self.redo_stack.clear();
                self.revision += 1;
                StudioDeltaKind::BlockTextUpdated { block_id, new_text }
            }
            EditorCommand::ApplyAnchorPreset {
                chapter_id,
                fragment_id,
                block_id,
                anchor,
            } => {
                let (previous_block, updated_block) =
                    self.apply_anchor_to_block(&chapter_id, &fragment_id, &block_id, anchor)?;
                self.undo_stack.push(UndoAction::ReplaceBlock {
                    chapter_id: chapter_id.clone(),
                    fragment_id: fragment_id.clone(),
                    previous_block,
                });
                self.redo_stack.clear();
                self.revision += 1;
                StudioDeltaKind::BlockReplaced {
                    chapter_id,
                    fragment_id,
                    block: updated_block,
                }
            }
            EditorCommand::ApplyStageMatrix {
                chapter_id,
                fragment_id,
                block_id,
                x_percent,
                y_percent,
                scale,
            } => {
                let fragment = self.find_fragment_mut(&chapter_id, &fragment_id)?;
                let target = fragment
                    .blocks
                    .iter_mut()
                    .find(|b| b.id() == &block_id)
                    .ok_or_else(|| StudioError::BlockNotFound {
                        block_id: block_id.0.clone(),
                    })?;
                let previous_block = target.clone();
                match target {
                    StoryBlock::CharacterStage {
                        x_percent: bx,
                        y_percent: by,
                        scale: bs,
                        ..
                    } => {
                        *bx = x_percent.clamp(0.0, 100.0);
                        *by = y_percent.clamp(0.0, 100.0);
                        *bs = scale.clamp(0.3, 2.5);
                    }
                    StoryBlock::FloatingText {
                        x_percent: bx,
                        y_percent: by,
                        ..
                    } => {
                        *bx = x_percent.clamp(0.0, 100.0);
                        *by = y_percent.clamp(0.0, 100.0);
                    }
                    _ => {}
                }
                let updated_block = target.clone();
                self.undo_stack.push(UndoAction::ReplaceBlock {
                    chapter_id: chapter_id.clone(),
                    fragment_id: fragment_id.clone(),
                    previous_block,
                });
                self.redo_stack.clear();
                // 同步刷新当前预览舞台，令 3x5 矩阵点击立即可见
                let mut vm = StoryVm::new(Arc::new(self.project.clone()));
                if vm.fast_forward_to_block(&block_id).is_ok() {
                    self.preview_vm = Some(vm);
                }
                self.revision += 1;
                StudioDeltaKind::BlockReplaced {
                    chapter_id,
                    fragment_id,
                    block: updated_block,
                }
            }
            EditorCommand::MoveBlock {
                chapter_id,
                fragment_id,
                block_id,
                delta,
            } => {
                let fragment = self.find_fragment_mut(&chapter_id, &fragment_id)?;
                let current_idx = fragment
                    .blocks
                    .iter()
                    .position(|b| b.id() == &block_id)
                    .ok_or_else(|| StudioError::BlockNotFound {
                        block_id: block_id.0.clone(),
                    })?;
                let max_idx = fragment.blocks.len().saturating_sub(1);
                let target_idx =
                    (current_idx as i64 + i64::from(delta)).clamp(0, max_idx as i64) as usize;
                let moved = fragment.blocks.remove(current_idx);
                fragment.blocks.insert(target_idx, moved.clone());
                if current_idx != target_idx {
                    self.undo_stack.push(UndoAction::MoveBlock {
                        chapter_id: chapter_id.clone(),
                        fragment_id: fragment_id.clone(),
                        from_index: current_idx,
                        to_index: target_idx,
                    });
                    self.redo_stack.clear();
                }
                self.revision += 1;
                StudioDeltaKind::BlockReplaced {
                    chapter_id,
                    fragment_id,
                    block: moved,
                }
            }
            EditorCommand::SetPreviewCameraFilter {
                zoom,
                vignette,
                bloom,
                saturation,
                temperature,
            } => {
                let vm = self
                    .preview_vm
                    .get_or_insert_with(|| StoryVm::new(Arc::new(self.project.clone())));
                let stage_mut = vm.stage_mut();
                stage_mut.camera_zoom = zoom.clamp(0.5, 2.0);
                stage_mut.camera_filters.vignette = vignette.clamp(0.0, 1.0);
                stage_mut.camera_filters.bloom = bloom.clamp(0.0, 1.0);
                stage_mut.camera_filters.saturation = saturation.clamp(0.0, 2.0);
                stage_mut.camera_filters.temperature = temperature.clamp(-1.0, 1.0);
                let stage = Box::new(stage_mut.clone());
                let rollback_depth = vm.rollback_len();
                self.revision += 1;
                StudioDeltaKind::PreviewUpdated {
                    stage,
                    outcome: None,
                    rollback_depth,
                }
            }
            EditorCommand::StartPreviewFromStart => {
                let mut vm = StoryVm::new(Arc::new(self.project.clone()));
                vm.set_active_locale(self.i18n.current_locale());
                let outcome = vm.step();
                let stage = Box::new(vm.stage().clone());
                let rollback_depth = vm.rollback_len();
                self.preview_vm = Some(vm);
                self.revision += 1;
                StudioDeltaKind::PreviewUpdated {
                    stage,
                    outcome: Some(outcome),
                    rollback_depth,
                }
            }
            EditorCommand::StartPreviewAtBlock { block_id } => {
                let mut vm = StoryVm::new(Arc::new(self.project.clone()));
                vm.set_active_locale(self.i18n.current_locale());
                let outcome = vm.fast_forward_to_block(&block_id)?;
                let stage = Box::new(vm.stage().clone());
                let rollback_depth = vm.rollback_len();
                self.preview_vm = Some(vm);
                self.revision += 1;
                StudioDeltaKind::PreviewUpdated {
                    stage,
                    outcome: Some(outcome),
                    rollback_depth,
                }
            }
            EditorCommand::StepPreview => {
                let vm = self
                    .preview_vm
                    .get_or_insert_with(|| StoryVm::new(Arc::new(self.project.clone())));
                let outcome = vm.step();
                let stage = Box::new(vm.stage().clone());
                let rollback_depth = vm.rollback_len();
                self.revision += 1;
                StudioDeltaKind::PreviewUpdated {
                    stage,
                    outcome: Some(outcome),
                    rollback_depth,
                }
            }
            EditorCommand::ChoosePreviewBranch { option_index } => {
                let vm = self
                    .preview_vm
                    .get_or_insert_with(|| StoryVm::new(Arc::new(self.project.clone())));
                let outcome = vm.choose_branch(option_index)?;
                let stage = Box::new(vm.stage().clone());
                let rollback_depth = vm.rollback_len();
                self.revision += 1;
                StudioDeltaKind::PreviewUpdated {
                    stage,
                    outcome: Some(outcome),
                    rollback_depth,
                }
            }
            EditorCommand::TickPreviewTimeline { delta_ms } => {
                let Some(vm) = &mut self.preview_vm else {
                    return Ok(self.wrap_delta(StudioDeltaKind::NoOp));
                };
                let _ = vm.tick_performance(delta_ms);
                let stage = Box::new(vm.stage().clone());
                let rollback_depth = vm.rollback_len();
                self.revision += 1;
                StudioDeltaKind::PreviewUpdated {
                    stage,
                    outcome: None,
                    rollback_depth,
                }
            }
            EditorCommand::SetPreviewPaused { paused } => {
                let Some(vm) = &mut self.preview_vm else {
                    return Ok(self.wrap_delta(StudioDeltaKind::NoOp));
                };
                vm.set_performance_paused(paused);
                let stage = Box::new(vm.stage().clone());
                let rollback_depth = vm.rollback_len();
                self.revision += 1;
                StudioDeltaKind::PreviewUpdated {
                    stage,
                    outcome: None,
                    rollback_depth,
                }
            }
            EditorCommand::RollbackPreview { steps } => {
                let Some(vm) = &mut self.preview_vm else {
                    return Ok(self.wrap_delta(StudioDeltaKind::NoOp));
                };
                let _ = vm.rollback_steps(steps);
                let stage = Box::new(vm.stage().clone());
                let rollback_depth = vm.rollback_len();
                self.revision += 1;
                StudioDeltaKind::PreviewUpdated {
                    stage,
                    outcome: None,
                    rollback_depth,
                }
            }
            EditorCommand::SavePreviewSlot { slot_index } => {
                let vm = self
                    .preview_vm
                    .get_or_insert_with(|| StoryVm::new(Arc::new(self.project.clone())));
                let now_ms = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as u64);
                let slot = vm.capture_save_slot(slot_index, now_ms);
                self.preview_saves.insert(slot_index, slot.clone());
                self.revision += 1;
                StudioDeltaKind::SaveSlotCaptured { slot }
            }
            EditorCommand::LoadPreviewSlot { slot_index } => {
                let slot = self
                    .preview_saves
                    .get(&slot_index)
                    .cloned()
                    .ok_or(StudioError::SaveSlotEmpty { slot_index })?;
                let vm = self
                    .preview_vm
                    .get_or_insert_with(|| StoryVm::new(Arc::new(self.project.clone())));
                let outcome = vm.restore_save_slot(&slot)?;
                let stage = Box::new(vm.stage().clone());
                let rollback_depth = vm.rollback_len();
                self.revision += 1;
                StudioDeltaKind::PreviewUpdated {
                    stage,
                    outcome: Some(outcome),
                    rollback_depth,
                }
            }
            EditorCommand::CreateTimeMachineSnapshot { label } => {
                let now_ms = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as u64);
                let meta = self.time_machine.record_snapshot(
                    &label,
                    now_ms,
                    &self.project,
                    &self.database,
                )?;
                self.revision += 1;
                StudioDeltaKind::TimeMachineSnapshotCreated { meta }
            }
            EditorCommand::RestoreTimeMachineSnapshot { snapshot_id } => {
                let (restored_project, restored_db) =
                    self.time_machine.restore_snapshot(snapshot_id)?;
                let project_id = restored_project.id.clone();
                let project_name = restored_project.name.clone();
                self.database = restored_db;
                self.reset_with_project(restored_project, self.project_root_dir.clone());
                StudioDeltaKind::ProjectReloaded {
                    project_id,
                    project_name,
                }
            }
            EditorCommand::ExportScriptCsv { path } => {
                let csv = script_sync::export_project_to_csv(&self.project);
                let rows = csv.lines().count().saturating_sub(1);
                fs::write(&path, csv)?;
                self.revision += 1;
                StudioDeltaKind::ScriptSyncCompleted {
                    path,
                    affected_rows: rows,
                }
            }
            EditorCommand::ImportScriptCsv { path } => {
                let raw_csv = fs::read_to_string(&path)?;
                let affected_rows =
                    script_sync::import_csv_into_project(&mut self.project, &raw_csv);
                self.revision += 1;
                StudioDeltaKind::ScriptSyncCompleted {
                    path,
                    affected_rows,
                }
            }
            EditorCommand::ExportScriptMarkdown { path } => {
                let md = script_sync::export_project_to_markdown(&self.project);
                let lines = md.lines().count();
                fs::write(&path, md)?;
                self.revision += 1;
                StudioDeltaKind::ScriptSyncCompleted {
                    path,
                    affected_rows: lines,
                }
            }
            EditorCommand::UpsertDatabaseRow { collection_id, row } => {
                let row_id = row.id.clone();
                self.database.upsert_row(&collection_id, row)?;
                self.revision += 1;
                StudioDeltaKind::DatabaseRowUpserted {
                    collection_id,
                    row_id,
                }
            }
            EditorCommand::AutoAlignVoices {
                chapter_id,
                transcripts,
            } => {
                let chapter = self
                    .project
                    .chapters
                    .iter()
                    .find(|c| c.id == chapter_id)
                    .ok_or_else(|| StudioError::FragmentNotFound {
                        chapter_id: chapter_id.0.clone(),
                        fragment_id: "main".to_owned(),
                    })?;
                let proposals = align_voice_transcripts(chapter, &transcripts, 0.5);
                self.revision += 1;
                StudioDeltaKind::VoiceAlignmentComputed { proposals }
            }
            EditorCommand::SetBgmLoopMarker { marker } => {
                self.bgm_loops
                    .insert(marker.audio_uri.clone(), marker.clone());
                self.revision += 1;
                StudioDeltaKind::BgmLoopMarkerUpdated { marker }
            }
            EditorCommand::UpdateSteamConfig { config } => {
                SteamRuntimeClient::validate_config(&config)
                    .map_err(StudioError::InvalidSteamConfig)?;
                self.project.steam = config.clone();
                self.revision += 1;
                StudioDeltaKind::SteamConfigUpdated { config }
            }
            EditorCommand::RegisterExtensionManifest { manifest } => {
                let extension_id = manifest.id.clone();
                self.extension_host.register_manifest(manifest)?;
                self.revision += 1;
                StudioDeltaKind::ExtensionRegistered { extension_id }
            }
            EditorCommand::RunPerformanceAudit => {
                let report =
                    audit_project_performance(&self.project, self.project_root_dir.as_deref());
                self.revision += 1;
                StudioDeltaKind::PerformanceAuditCompleted { report }
            }
            EditorCommand::Undo => {
                let Some(action) = self.undo_stack.pop() else {
                    return Ok(self.wrap_delta(StudioDeltaKind::NoOp));
                };
                let (inverse, delta_kind) = self.execute_undo_action(action)?;
                self.redo_stack.push(inverse);
                self.revision += 1;
                delta_kind
            }
            EditorCommand::Redo => {
                let Some(action) = self.redo_stack.pop() else {
                    return Ok(self.wrap_delta(StudioDeltaKind::NoOp));
                };
                let (inverse, delta_kind) = self.execute_undo_action(action)?;
                self.undo_stack.push(inverse);
                self.revision += 1;
                delta_kind
            }
        };

        Ok(self.wrap_delta(payload))
    }

    fn apply_theme(&mut self, theme: VisualUiThemeId) {
        self.project.active_theme = theme;
        self.fallback_stage.active_theme = theme;
        if let Some(vm) = &mut self.preview_vm {
            vm.stage_mut().active_theme = theme;
        }
    }

    fn reset_with_project(&mut self, project: Project, root_dir: Option<PathBuf>) {
        let mut vm = StoryVm::new(Arc::new(project.clone()));
        let _ = vm.step();
        self.fallback_stage.active_theme = project.active_theme;
        self.project = project;
        self.project_root_dir = root_dir;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.preview_saves.clear();
        self.preview_vm = Some(vm);
        self.revision += 1;
    }

    fn wrap_delta(&self, payload: StudioDeltaKind) -> StudioDelta {
        StudioDelta {
            revision: self.revision,
            active_locale: self.i18n.current_locale().to_owned(),
            undo_count: self.undo_stack.len(),
            redo_count: self.redo_stack.len(),
            payload,
        }
    }

    fn execute_undo_action(
        &mut self,
        action: UndoAction,
    ) -> Result<(UndoAction, StudioDeltaKind), StudioError> {
        match action {
            UndoAction::InsertBlock {
                chapter_id,
                fragment_id,
                index,
                block,
            } => {
                let inserted_idx =
                    self.apply_insert_block(&chapter_id, &fragment_id, index, block.clone())?;
                let inverse = UndoAction::RemoveBlock {
                    chapter_id: chapter_id.clone(),
                    fragment_id: fragment_id.clone(),
                    block_id: block.id().clone(),
                };
                Ok((
                    inverse,
                    StudioDeltaKind::BlockInserted {
                        chapter_id,
                        fragment_id,
                        index: inserted_idx,
                        block,
                    },
                ))
            }
            UndoAction::RemoveBlock {
                chapter_id,
                fragment_id,
                block_id,
            } => {
                let (removed_idx, removed_block) =
                    self.apply_remove_block(&chapter_id, &fragment_id, &block_id)?;
                let inverse = UndoAction::InsertBlock {
                    chapter_id: chapter_id.clone(),
                    fragment_id: fragment_id.clone(),
                    index: removed_idx,
                    block: removed_block,
                };
                Ok((
                    inverse,
                    StudioDeltaKind::BlockRemoved {
                        chapter_id,
                        fragment_id,
                        block_id,
                    },
                ))
            }
            UndoAction::ReplaceBlock {
                chapter_id,
                fragment_id,
                previous_block,
            } => {
                let replaced =
                    self.apply_replace_block(&chapter_id, &fragment_id, previous_block.clone())?;
                let inverse = UndoAction::ReplaceBlock {
                    chapter_id: chapter_id.clone(),
                    fragment_id: fragment_id.clone(),
                    previous_block: replaced,
                };
                Ok((
                    inverse,
                    StudioDeltaKind::BlockReplaced {
                        chapter_id,
                        fragment_id,
                        block: previous_block,
                    },
                ))
            }
            UndoAction::UpdateBlockText {
                chapter_id,
                fragment_id,
                block_id,
                previous_text,
                new_text,
            } => {
                let _ = self.apply_update_block_text(
                    &chapter_id,
                    &fragment_id,
                    &block_id,
                    &previous_text,
                )?;
                let inverse = UndoAction::UpdateBlockText {
                    chapter_id,
                    fragment_id,
                    block_id: block_id.clone(),
                    previous_text: new_text,
                    new_text: previous_text.clone(),
                };
                Ok((
                    inverse,
                    StudioDeltaKind::BlockTextUpdated {
                        block_id,
                        new_text: previous_text,
                    },
                ))
            }
            UndoAction::SetTheme { previous_theme } => {
                let current_theme = self.project.active_theme;
                self.apply_theme(previous_theme);
                Ok((
                    UndoAction::SetTheme {
                        previous_theme: current_theme,
                    },
                    StudioDeltaKind::ThemeChanged {
                        theme: previous_theme,
                    },
                ))
            }
            UndoAction::MoveBlock {
                chapter_id,
                fragment_id,
                from_index,
                to_index,
            } => {
                let fragment = self.find_fragment_mut(&chapter_id, &fragment_id)?;
                let moved = fragment.blocks.remove(to_index);
                fragment.blocks.insert(from_index, moved.clone());
                Ok((
                    UndoAction::MoveBlock {
                        chapter_id: chapter_id.clone(),
                        fragment_id: fragment_id.clone(),
                        from_index: to_index,
                        to_index: from_index,
                    },
                    StudioDeltaKind::BlockReplaced {
                        chapter_id,
                        fragment_id,
                        block: moved,
                    },
                ))
            }
        }
    }

    fn find_fragment_mut(
        &mut self,
        chapter_id: &ChapterId,
        fragment_id: &FragmentId,
    ) -> Result<&mut avg_schema::Fragment, StudioError> {
        let chapter = self
            .project
            .chapters
            .iter_mut()
            .find(|c| &c.id == chapter_id)
            .ok_or_else(|| StudioError::FragmentNotFound {
                chapter_id: chapter_id.0.clone(),
                fragment_id: fragment_id.0.clone(),
            })?;

        chapter
            .fragments
            .iter_mut()
            .find(|f| &f.id == fragment_id)
            .ok_or_else(|| StudioError::FragmentNotFound {
                chapter_id: chapter_id.0.clone(),
                fragment_id: fragment_id.0.clone(),
            })
    }

    fn apply_insert_block(
        &mut self,
        chapter_id: &ChapterId,
        fragment_id: &FragmentId,
        index: usize,
        block: StoryBlock,
    ) -> Result<usize, StudioError> {
        let fragment = self.find_fragment_mut(chapter_id, fragment_id)?;
        let clamped_idx = index.min(fragment.blocks.len());
        fragment.blocks.insert(clamped_idx, block);
        Ok(clamped_idx)
    }

    fn apply_remove_block(
        &mut self,
        chapter_id: &ChapterId,
        fragment_id: &FragmentId,
        block_id: &BlockId,
    ) -> Result<(usize, StoryBlock), StudioError> {
        let fragment = self.find_fragment_mut(chapter_id, fragment_id)?;
        let pos = fragment
            .blocks
            .iter()
            .position(|b| b.id() == block_id)
            .ok_or_else(|| StudioError::BlockNotFound {
                block_id: block_id.0.clone(),
            })?;
        Ok((pos, fragment.blocks.remove(pos)))
    }

    fn apply_replace_block(
        &mut self,
        chapter_id: &ChapterId,
        fragment_id: &FragmentId,
        replacement: StoryBlock,
    ) -> Result<StoryBlock, StudioError> {
        let fragment = self.find_fragment_mut(chapter_id, fragment_id)?;
        let target_id = replacement.id();
        let slot = fragment
            .blocks
            .iter_mut()
            .find(|b| b.id() == target_id)
            .ok_or_else(|| StudioError::BlockNotFound {
                block_id: target_id.0.clone(),
            })?;
        Ok(std::mem::replace(slot, replacement))
    }

    fn apply_anchor_to_block(
        &mut self,
        chapter_id: &ChapterId,
        fragment_id: &FragmentId,
        block_id: &BlockId,
        new_anchor: AnchorPoint,
    ) -> Result<(StoryBlock, StoryBlock), StudioError> {
        let fragment = self.find_fragment_mut(chapter_id, fragment_id)?;
        let slot = fragment
            .blocks
            .iter_mut()
            .find(|b| b.id() == block_id)
            .ok_or_else(|| StudioError::BlockNotFound {
                block_id: block_id.0.clone(),
            })?;

        let prev = slot.clone();
        let (px, py) = new_anchor.preset_percent();
        match slot {
            StoryBlock::CharacterStage {
                anchor,
                x_percent,
                y_percent,
                ..
            } => {
                *anchor = new_anchor;
                *x_percent = px;
                *y_percent = py;
            }
            StoryBlock::FloatingText {
                x_percent,
                y_percent,
                ..
            } => {
                *x_percent = px;
                *y_percent = py;
            }
            StoryBlock::Dialogue { .. }
            | StoryBlock::Narration { .. }
            | StoryBlock::SwitchDialogueStyle { .. }
            | StoryBlock::Comment { .. }
            | StoryBlock::Scene { .. }
            | StoryBlock::DestroyScene { .. }
            | StoryBlock::RemoveCharacter { .. }
            | StoryBlock::AnimateSprite { .. }
            | StoryBlock::PortraitStyleRule { .. }
            | StoryBlock::Camera { .. }
            | StoryBlock::ResetCamera { .. }
            | StoryBlock::Curtain { .. }
            | StoryBlock::Particle { .. }
            | StoryBlock::Sound { .. }
            | StoryBlock::StopSound { .. }
            | StoryBlock::Video { .. }
            | StoryBlock::StopVideo { .. }
            | StoryBlock::Branch { .. }
            | StoryBlock::If { .. }
            | StoryBlock::SetVar { .. }
            | StoryBlock::Wait { .. }
            | StoryBlock::CallFragment { .. }
            | StoryBlock::ReturnToEntry { .. }
            | StoryBlock::PerformanceSegment { .. }
            | StoryBlock::ShowExtensionUi { .. }
            | StoryBlock::CallExtensionFunction { .. } => {
                return Err(StudioError::BlockNotFound {
                    block_id: block_id.0.clone(),
                });
            }
        }
        Ok((prev, slot.clone()))
    }

    fn apply_update_block_text(
        &mut self,
        chapter_id: &ChapterId,
        fragment_id: &FragmentId,
        block_id: &BlockId,
        replacement: &str,
    ) -> Result<String, StudioError> {
        let fragment = self.find_fragment_mut(chapter_id, fragment_id)?;
        let block = fragment
            .blocks
            .iter_mut()
            .find(|b| b.id() == block_id)
            .ok_or_else(|| StudioError::BlockNotFound {
                block_id: block_id.0.clone(),
            })?;

        match block {
            StoryBlock::Dialogue { text, .. }
            | StoryBlock::Narration { text, .. }
            | StoryBlock::FloatingText { text, .. } => {
                Ok(std::mem::replace(text, replacement.to_owned()))
            }
            StoryBlock::Comment { note, .. } => Ok(std::mem::replace(note, replacement.to_owned())),
            StoryBlock::SwitchDialogueStyle { .. }
            | StoryBlock::Scene { .. }
            | StoryBlock::DestroyScene { .. }
            | StoryBlock::CharacterStage { .. }
            | StoryBlock::RemoveCharacter { .. }
            | StoryBlock::AnimateSprite { .. }
            | StoryBlock::PortraitStyleRule { .. }
            | StoryBlock::Camera { .. }
            | StoryBlock::ResetCamera { .. }
            | StoryBlock::Curtain { .. }
            | StoryBlock::Particle { .. }
            | StoryBlock::Sound { .. }
            | StoryBlock::StopSound { .. }
            | StoryBlock::Video { .. }
            | StoryBlock::StopVideo { .. }
            | StoryBlock::Branch { .. }
            | StoryBlock::If { .. }
            | StoryBlock::SetVar { .. }
            | StoryBlock::Wait { .. }
            | StoryBlock::CallFragment { .. }
            | StoryBlock::ReturnToEntry { .. }
            | StoryBlock::PerformanceSegment { .. }
            | StoryBlock::ShowExtensionUi { .. }
            | StoryBlock::CallExtensionFunction { .. } => Err(StudioError::BlockNotFound {
                block_id: block_id.0.clone(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use avg_schema::Fragment;
    use avg_vfs::{AvgpakArchive, standalone_release_master_key};

    #[test]
    fn m2_flow_graph_diagnostics_theme_slots_and_export_work_end_to_end() {
        let mut core = StudioCore::new();
        let ch_id = ChapterId("ch-01".to_owned());
        let frag_id = FragmentId("frag-main".to_owned());

        // 插入引用断链片段的调用与孤立片段，验证静态诊断与双语本地化输出。
        let _ = core
            .dispatch(EditorCommand::InsertBlock {
                chapter_id: ch_id.clone(),
                fragment_id: frag_id,
                index: 2,
                block: StoryBlock::CallFragment {
                    id: BlockId("blk-broken-call".to_owned()),
                    target_fragment_id: FragmentId("frag-non-existent".to_owned()),
                },
            })
            .unwrap();
        core.project.chapters[0].fragments.push(Fragment {
            id: FragmentId("frag-orphan".to_owned()),
            name: "HiddenEnding".to_owned(),
            blocks: Vec::new(),
        });

        let _ = core
            .dispatch(EditorCommand::SetProjectTheme {
                theme: VisualUiThemeId::CampusNotes,
            })
            .unwrap();

        let snap = core.snapshot();
        assert_eq!(snap.slot_documents.len(), 11);
        assert_eq!(snap.project.active_theme, VisualUiThemeId::CampusNotes);
        assert!(snap.flow_graph.nodes.iter().any(|n| n.is_orphan));
        assert!(snap.flow_graph.edges.iter().any(|e| e.is_broken));
        assert!(snap.flow_graph.diagnostics.len() >= 2);

        let out_dir = std::env::temp_dir().join("avg_studio_m2_export_e2e");
        let export_delta = core
            .dispatch(EditorCommand::ExportStandalonePackage {
                output_dir: out_dir.to_string_lossy().into_owned(),
                target: export::ExportTarget::WindowsDesktop,
            })
            .unwrap();
        let StudioDeltaKind::PackageExported { pak_path, .. } = export_delta.payload else {
            panic!("预期返回 PackageExported");
        };

        let archive =
            AvgpakArchive::open(Path::new(&pak_path), &standalone_release_master_key()).unwrap();
        assert!(archive.contains("project.json"));
        assert!(archive.contains("ui/slots/title.json"));
        assert!(archive.contains("ui/slots/history.json"));

        let _ = fs::remove_dir_all(&out_dir);
    }
}
