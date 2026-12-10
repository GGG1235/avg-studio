//! 编辑器无头内核（Headless Studio Core）。
//!
//! 设计要点：
//! 1. 单向指令流（CQRS）：Windows (C#) 与 macOS (Swift) 原生壳仅发送 `EditorCommand`，绝不自行维护工程副本或撤销栈。
//! 2. 增量同步协议（Delta-Only）：编辑指令完成后只返回带修订版本号的局部 `StudioDelta` 补丁，杜绝每次按键跨 FFI 全量序列化整部工程。
//! 3. 所有指令分发采用穷尽式 `match`，保证新增任何指令时编译器强制检查正逆事务与增量事件。

use avg_i18n::{I18nCatalog, I18nError};
use avg_schema::{
    BlockId, ChapterId, FragmentId, Project, SchemaError, StoryBlock, parse_project_json,
};
use avg_stage::StageState;
use avg_vm::{StoryVm, VmError, VmStepOutcome};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use thiserror::Error;

/// 编辑器内核操作错误。
#[derive(Debug, Error, PartialEq, Eq)]
pub enum StudioError {
    #[error(transparent)]
    I18n(#[from] I18nError),

    #[error(transparent)]
    Schema(#[from] SchemaError),

    #[error(transparent)]
    Vm(#[from] VmError),

    /// 目标章节或片段在当前工程中不存在。
    #[error("target fragment '{fragment_id}' not found in chapter '{chapter_id}'")]
    FragmentNotFound {
        chapter_id: String,
        fragment_id: String,
    },

    /// 目标指令积木在指定片段中不存在。
    #[error("target block '{block_id}' not found")]
    BlockNotFound { block_id: String },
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
    /// 更新对话或旁白积木的正文内容（高频输入场景，仅产生单块增量补丁）。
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
    /// 在实时预览中单步或多步回滚（Rollback）。
    RollbackPreview { steps: usize },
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
    /// 单个积木正文已局部更新。
    BlockTextUpdated { block_id: BlockId, new_text: String },
    /// 实时预览舞台状态已推进或回滚。
    PreviewUpdated {
        stage: StageState,
        outcome: Option<VmStepOutcome>,
        rollback_depth: usize,
    },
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

/// 用于初次挂载窗口时的轻量工作区概览快照。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StudioSnapshot {
    pub revision: u64,
    pub active_locale: String,
    pub undo_count: usize,
    pub redo_count: usize,
    pub project: Project,
    pub preview_stage: Option<StageState>,
}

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
    undo_stack: Vec<UndoAction>,
    redo_stack: Vec<UndoAction>,
    preview_vm: Option<StoryVm>,
}

impl Default for StudioCore {
    fn default() -> Self {
        Self::new()
    }
}

impl StudioCore {
    /// 初始化 Studio 核心（默认语言 `zh-CN`，内置一份就绪空白工程）。
    pub fn new() -> Self {
        Self {
            revision: 1,
            i18n: I18nCatalog::new(),
            project: Project::blank("proj-starter", "Starter Project"),
            undo_stack: Vec::with_capacity(64),
            redo_stack: Vec::with_capacity(32),
            preview_vm: None,
        }
    }

    /// 访问共享多语言词典。
    pub fn i18n(&self) -> &I18nCatalog {
        &self.i18n
    }

    /// 生成初次窗口挂载所需的完整工作区快照。
    pub fn snapshot(&self) -> StudioSnapshot {
        StudioSnapshot {
            revision: self.revision,
            active_locale: self.i18n.current_locale().to_owned(),
            undo_count: self.undo_stack.len(),
            redo_count: self.redo_stack.len(),
            project: self.project.clone(),
            preview_stage: self.preview_vm.as_ref().map(|vm| vm.stage().clone()),
        }
    }

    /// 执行一条 `EditorCommand` 并返回增量 `StudioDelta`。
    pub fn dispatch(&mut self, command: EditorCommand) -> Result<StudioDelta, StudioError> {
        let payload = match command {
            EditorCommand::CreateBlankProject {
                project_id,
                project_name,
            } => {
                self.project = Project::blank(&project_id, &project_name);
                self.undo_stack.clear();
                self.redo_stack.clear();
                self.preview_vm = None;
                self.revision += 1;
                StudioDeltaKind::ProjectReloaded {
                    project_id,
                    project_name,
                }
            }
            EditorCommand::LoadProjectJson { raw_json } => {
                let parsed = parse_project_json(&raw_json)?;
                let project_id = parsed.id.clone();
                let project_name = parsed.name.clone();
                self.project = parsed;
                self.undo_stack.clear();
                self.redo_stack.clear();
                self.preview_vm = None;
                self.revision += 1;
                StudioDeltaKind::ProjectReloaded {
                    project_id,
                    project_name,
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
                let delta = StudioDeltaKind::BlockInserted {
                    chapter_id,
                    fragment_id,
                    index: inserted_idx,
                    block,
                };
                Ok((inverse, delta))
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
                let delta = StudioDeltaKind::BlockRemoved {
                    chapter_id,
                    fragment_id,
                    block_id,
                };
                Ok((inverse, delta))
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
                let delta = StudioDeltaKind::BlockTextUpdated {
                    block_id,
                    new_text: previous_text,
                };
                Ok((inverse, delta))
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
        let removed = fragment.blocks.remove(pos);
        Ok((pos, removed))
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
                let old = std::mem::replace(text, replacement.to_owned());
                Ok(old)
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

    #[test]
    fn cqrs_insert_update_and_undo_redo_emit_incremental_deltas() {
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

        let updated = core
            .dispatch(EditorCommand::UpdateBlockText {
                chapter_id: ch_id,
                fragment_id: frag_id,
                block_id: blk_id.clone(),
                new_text: "修改后的台词".to_owned(),
            })
            .expect("修改台词必须成功");
        assert_eq!(
            updated.payload,
            StudioDeltaKind::BlockTextUpdated {
                block_id: blk_id.clone(),
                new_text: "修改后的台词".to_owned(),
            }
        );

        let undone = core.dispatch(EditorCommand::Undo).expect("撤销必须成功");
        assert_eq!(
            undone.payload,
            StudioDeltaKind::BlockTextUpdated {
                block_id: blk_id.clone(),
                new_text: "初始台词".to_owned(),
            }
        );

        let redone = core.dispatch(EditorCommand::Redo).expect("重做必须成功");
        assert_eq!(
            redone.payload,
            StudioDeltaKind::BlockTextUpdated {
                block_id: blk_id,
                new_text: "修改后的台词".to_owned(),
            }
        );
    }
}
