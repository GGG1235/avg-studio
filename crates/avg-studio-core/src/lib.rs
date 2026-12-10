//! 编辑器无头内核（Headless Studio Core）。
//!
//! 设计要点：
//! 1. 单向指令流（CQRS）：Windows (C#) 与 macOS (Swift) 原生壳仅发送 `EditorCommand`，绝不自行维护工程副本或撤销栈。
//! 2. 增量同步协议（Delta-Only）：编辑指令完成后只返回带修订版本号的局部 `StudioDelta` 补丁。
//! 3. 模块按职责拆分为 `commands`（契约模型）、`export`（`.avgpak` 独立出包流水线）与状态机主模块。

pub mod commands;
mod export;

use avg_i18n::I18nCatalog;
use avg_schema::{
    BlockId, ChapterId, FragmentId, Project, SaveSlot, StoryBlock, parse_project_json,
};
use avg_stage::StageState;
use avg_vm::StoryVm;
pub use commands::{EditorCommand, StudioDelta, StudioDeltaKind, StudioError, StudioSnapshot};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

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
}

/// 无头 Studio 核心状态机。
pub struct StudioCore {
    revision: u64,
    i18n: I18nCatalog,
    project: Project,
    project_root_dir: Option<PathBuf>,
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

        Self {
            revision: 1,
            i18n: I18nCatalog::new(),
            project,
            project_root_dir: None,
            undo_stack: Vec::with_capacity(64),
            redo_stack: Vec::with_capacity(32),
            preview_vm: Some(preview_vm),
            preview_saves: BTreeMap::new(),
            fallback_stage: StageState::new(),
        }
    }

    /// 访问共享多语言词典。
    pub fn i18n(&self) -> &I18nCatalog {
        &self.i18n
    }

    /// 获取供 `wgpu` 硬件视口直接绘制的当前舞台状态只读引用。
    pub fn active_stage(&self) -> &StageState {
        self.preview_vm
            .as_ref()
            .map_or(&self.fallback_stage, StoryVm::stage)
    }

    /// 生成初次窗口挂载所需的完整工作区快照。
    pub fn snapshot(&self) -> StudioSnapshot {
        StudioSnapshot {
            revision: self.revision,
            active_locale: self.i18n.current_locale().to_owned(),
            undo_count: self.undo_stack.len(),
            redo_count: self.redo_stack.len(),
            project: self.project.clone(),
            preview_stage: Some(self.active_stage().clone()),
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
            EditorCommand::ExportStandalonePackage { output_dir } => {
                let pak_path = export::export_standalone_package(
                    &self.project,
                    self.project_root_dir.as_deref(),
                    Path::new(&output_dir),
                )?;
                self.revision += 1;
                StudioDeltaKind::PackageExported {
                    output_dir,
                    pak_path: pak_path.to_string_lossy().into_owned(),
                }
            }
            EditorCommand::SetLocale { locale } => {
                self.i18n.set_locale(&locale)?;
                self.revision += 1;
                StudioDeltaKind::LocaleChanged { locale }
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
            EditorCommand::StartPreviewFromStart => {
                let mut vm = StoryVm::new(Arc::new(self.project.clone()));
                let outcome = vm.step();
                let stage = vm.stage().clone();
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
                let outcome = vm.fast_forward_to_block(&block_id)?;
                let stage = vm.stage().clone();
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
                let stage = vm.stage().clone();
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
                let stage = vm.stage().clone();
                let rollback_depth = vm.rollback_len();
                self.revision += 1;
                StudioDeltaKind::PreviewUpdated {
                    stage,
                    outcome: Some(outcome),
                    rollback_depth,
                }
            }
            EditorCommand::RollbackPreview { steps } => {
                let Some(vm) = &mut self.preview_vm else {
                    return Ok(self.wrap_delta(StudioDeltaKind::NoOp));
                };
                let _ = vm.rollback_steps(steps);
                let stage = vm.stage().clone();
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
                let stage = vm.stage().clone();
                let rollback_depth = vm.rollback_len();
                self.revision += 1;
                StudioDeltaKind::PreviewUpdated {
                    stage,
                    outcome: Some(outcome),
                    rollback_depth,
                }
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

    fn reset_with_project(&mut self, project: Project, root_dir: Option<PathBuf>) {
        let mut vm = StoryVm::new(Arc::new(project.clone()));
        let _ = vm.step();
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
            StoryBlock::Dialogue { text, .. } | StoryBlock::Narration { text, .. } => {
                Ok(std::mem::replace(text, replacement.to_owned()))
            }
            StoryBlock::Scene { .. }
            | StoryBlock::CharacterStage { .. }
            | StoryBlock::Branch { .. }
            | StoryBlock::If { .. }
            | StoryBlock::SetVar { .. }
            | StoryBlock::Sound { .. } => Err(StudioError::BlockNotFound {
                block_id: block_id.0.clone(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use avg_vfs::{AvgpakArchive, standalone_release_master_key};

    #[test]
    fn cqrs_insert_replace_undo_save_and_export_avgpak_end_to_end() {
        let mut core = StudioCore::new();
        let ch_id = ChapterId("ch-01".to_owned());
        let frag_id = FragmentId("frag-main".to_owned());
        let blk_id = BlockId("blk-dlg-1".to_owned());

        let inserted = core
            .dispatch(EditorCommand::InsertBlock {
                chapter_id: ch_id.clone(),
                fragment_id: frag_id.clone(),
                index: 2,
                block: StoryBlock::Dialogue {
                    id: blk_id.clone(),
                    speaker: "Yiye".to_owned(),
                    portrait_id: None,
                    text: "初始台词".to_owned(),
                    voice_uri: None,
                },
            })
            .expect("插入积木必须成功");
        assert_eq!(inserted.undo_count, 1);

        let replaced = core
            .dispatch(EditorCommand::ReplaceBlock {
                chapter_id: ch_id,
                fragment_id: frag_id,
                block: StoryBlock::Dialogue {
                    id: blk_id.clone(),
                    speaker: "Makoto".to_owned(),
                    portrait_id: Some("smile".to_owned()),
                    text: "整块替换后的台词".to_owned(),
                    voice_uri: None,
                },
            })
            .expect("整块替换必须成功");
        assert!(matches!(
            replaced.payload,
            StudioDeltaKind::BlockReplaced { .. }
        ));

        let _ = core
            .dispatch(EditorCommand::Undo)
            .expect("撤销替换必须成功");
        let _ = core
            .dispatch(EditorCommand::Redo)
            .expect("重做替换必须成功");

        // 测试导出独立加密 `.avgpak` 游戏包并直接用播放器密钥流式解包校验 `project.json`。
        let out_dir = std::env::temp_dir().join("avg_studio_export_e2e");
        let export_delta = core
            .dispatch(EditorCommand::ExportStandalonePackage {
                output_dir: out_dir.to_string_lossy().into_owned(),
            })
            .expect("导出加密游戏包必须成功");

        let StudioDeltaKind::PackageExported { pak_path, .. } = export_delta.payload else {
            panic!("预期返回 PackageExported 增量事件");
        };

        let archive = AvgpakArchive::open(Path::new(&pak_path), &standalone_release_master_key())
            .expect("导出包必须可被播放器主密钥验证打开");
        let raw_proj = archive
            .read_file("project.json")
            .expect("必须包含 project.json");
        let parsed =
            parse_project_json(std::str::from_utf8(&raw_proj).unwrap()).expect("导出剧本必须合法");
        assert_eq!(parsed.chapters[0].fragments[0].blocks.len(), 3);

        let _ = fs::remove_dir_all(&out_dir);
    }
}
