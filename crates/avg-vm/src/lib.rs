//! 确定性剧本虚拟机（Story VM）与写时复制（COW）Rollback 快照引擎。
//!
//! 设计要点：
//! 1. 变量表采用 `Arc<BTreeMap<String, VariableValue>>` 结构共享：对话、旁白、场景与立绘推进仅增加引用计数，
//!    只有在执行 `SetVar` 时才通过 `Arc::make_mut` 触发写时复制，使 500 步 Rollback 历史占用内存极小且单步快照低于微秒级。
//! 2. 所有指令积木执行均使用穷尽式 `match` 分发，严禁使用 `_ =>` 静默忽略新增指令。

use avg_schema::{
    AudioChannel, BlockId, ChapterId, ChoiceOption, CompareOp, ENTRY_FRAGMENT_NAME, FragmentId,
    Project, SaveSlot, StoryBlock, VariableValue,
};
use avg_stage::StageState;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use thiserror::Error;

/// Rollback 历史栈最大保留步数上限，防止无限游玩撑爆内存。
pub const MAX_ROLLBACK_FRAMES: usize = 500;

/// 虚拟机运行期边界错误。
#[derive(Debug, Error, PartialEq, Eq)]
pub enum VmError {
    /// 指定的目标积木在当前章节中不存在（用于“从此处预览”定点跳转校验）。
    #[error("target block not found: '{0}'")]
    TargetBlockNotFound(String),

    /// 玩家提交的分支选项下标越界或当前并未处于分支等待态。
    #[error("invalid branch choice index: {0}")]
    InvalidBranchChoice(usize),

    /// 存档数据指向的章节或片段在当前工程版本中无法解析。
    #[error("save slot target chapter '{chapter_id}' or fragment '{fragment_id}' not found")]
    SaveTargetNotFound {
        chapter_id: String,
        fragment_id: String,
    },
}

/// 单步可逆回滚帧快照（利用 `Arc` 共享未发生突变的变量表）。
#[derive(Debug, Clone, PartialEq)]
pub struct RollbackFrame {
    pub chapter_index: usize,
    pub fragment_id: FragmentId,
    pub block_index: usize,
    pub variables: Arc<BTreeMap<String, VariableValue>>,
    pub stage: StageState,
    pub pending_choices: Option<Vec<ChoiceOption>>,
}

/// 单次推进后的虚拟机停顿原因，供 UI 或预览器决定下一步交互。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum VmStepOutcome {
    /// 停留在一条需要玩家点击推进的对话或旁白上。
    WaitingForAdvance { block_id: BlockId },
    /// 停留在分支选项弹层，等待玩家做出选择。
    WaitingForChoice {
        block_id: BlockId,
        options: Vec<ChoiceOption>,
    },
    /// 全部章节执行完毕，到达剧本终点。
    Finished,
}

/// 确定性剧本虚拟机实例。
#[derive(Debug)]
pub struct StoryVm {
    project: Arc<Project>,
    chapter_index: usize,
    fragment_id: FragmentId,
    block_index: usize,
    variables: Arc<BTreeMap<String, VariableValue>>,
    stage: StageState,
    pending_choices: Option<Vec<ChoiceOption>>,
    rollback_history: VecDeque<RollbackFrame>,
}

impl StoryVm {
    /// 从工程首章入口 `main` 片段初始化虚拟机。
    pub fn new(project: Arc<Project>) -> Self {
        let first_chapter = &project.chapters[0];
        let entry = first_chapter
            .entry_fragment()
            .expect("boundary-validated chapter must contain main fragment");

        Self {
            variables: Arc::new(project.initial_variables.clone()),
            chapter_index: 0,
            fragment_id: entry.id.clone(),
            block_index: 0,
            stage: StageState::new(),
            pending_choices: None,
            rollback_history: VecDeque::with_capacity(64),
            project,
        }
    }

    /// 获取当前舞台视觉状态只读引用。
    pub fn stage(&self) -> &StageState {
        &self.stage
    }

    /// 获取当前变量表只读视图。
    pub fn variables(&self) -> &BTreeMap<String, VariableValue> {
        &self.variables
    }

    /// 当前可回退的历史步数。
    pub fn rollback_len(&self) -> usize {
        self.rollback_history.len()
    }

    /// 向前推进直到遇到下一个玩家交互停顿点（对话、旁白、分支选项或剧本结束）。
    pub fn step(&mut self) -> VmStepOutcome {
        if let Some(options) = &self.pending_choices {
            let current_block_id = self
                .current_block()
                .map(|b| b.id().clone())
                .unwrap_or_else(|| BlockId(String::new()));
            return VmStepOutcome::WaitingForChoice {
                block_id: current_block_id,
                options: options.clone(),
            };
        }

        self.capture_rollback_frame();

        while let Some(block) = self.current_block().cloned() {
            self.block_index += 1;
            if let Some(outcome) = self.execute_single_block(&block) {
                return outcome;
            }
        }

        // 当前片段执行到底后，若后续仍有章节则自动切入下一章的 main 片段。
        while self.chapter_index + 1 < self.project.chapters.len() {
            self.chapter_index += 1;
            let next_chapter = &self.project.chapters[self.chapter_index];
            let entry = next_chapter
                .entry_fragment()
                .expect("boundary-validated chapter must contain main fragment");
            self.fragment_id = entry.id.clone();
            self.block_index = 0;

            while let Some(block) = self.current_block().cloned() {
                self.block_index += 1;
                if let Some(outcome) = self.execute_single_block(&block) {
                    return outcome;
                }
            }
        }

        VmStepOutcome::Finished
    }

    /// 提交玩家在 `Branch` 停顿点选择的选项下标，跳转至目标片段并继续推进到下一交互点。
    pub fn choose_branch(&mut self, option_index: usize) -> Result<VmStepOutcome, VmError> {
        let Some(options) = self.pending_choices.take() else {
            return Err(VmError::InvalidBranchChoice(option_index));
        };
        let Some(chosen) = options.get(option_index) else {
            self.pending_choices = Some(options);
            return Err(VmError::InvalidBranchChoice(option_index));
        };

        if let Some(flag_key) = &chosen.required_flag {
            let unlocked = matches!(
                self.variables.get(flag_key),
                Some(VariableValue::Bool(true))
            );
            if !unlocked {
                self.pending_choices = Some(options);
                return Err(VmError::InvalidBranchChoice(option_index));
            }
        }

        self.fragment_id = chosen.target_fragment_id.clone();
        self.block_index = 0;
        Ok(self.step())
    }

    /// 时光倒流回退指定步数，精确恢复舞台画面、立绘、BGM 与变量快照。
    pub fn rollback_steps(&mut self, steps: usize) -> usize {
        let mut restored_count = 0;
        for _ in 0..steps {
            let Some(frame) = self.rollback_history.pop_back() else {
                break;
            };
            self.chapter_index = frame.chapter_index;
            self.fragment_id = frame.fragment_id;
            self.block_index = frame.block_index;
            self.variables = frame.variables;
            self.stage = frame.stage;
            self.pending_choices = frame.pending_choices;
            restored_count += 1;
        }
        restored_count
    }

    /// 快速前向模拟至目标积木（用于编辑器右键“从此处开始预览”，毫秒级推演前置背景、立绘与变量）。
    pub fn fast_forward_to_block(&mut self, target_id: &BlockId) -> Result<VmStepOutcome, VmError> {
        let Some((ch_idx, frag_id, target_idx)) = self.locate_block(target_id) else {
            return Err(VmError::TargetBlockNotFound(target_id.0.clone()));
        };

        self.chapter_index = ch_idx;
        self.fragment_id = frag_id;
        self.block_index = 0;
        self.pending_choices = None;
        self.rollback_history.clear();
        self.stage.clear_reusing_capacity();
        self.variables = Arc::new(self.project.initial_variables.clone());

        while self.block_index < target_idx {
            let Some(block) = self.current_block().cloned() else {
                break;
            };
            self.block_index += 1;
            let _ = self.execute_single_block(&block);
        }

        Ok(self.step())
    }

    /// 返回当前所处章节 ID。
    pub fn current_chapter_id(&self) -> &ChapterId {
        &self.project.chapters[self.chapter_index].id
    }

    /// 捕获当前交互停顿点的持久化存档槽位（记录精确剧本游标与已提交变量快照）。
    pub fn capture_save_slot(&self, slot_index: u32, timestamp_utc_ms: u64) -> SaveSlot {
        let summary_text = self
            .stage
            .dialogue
            .as_ref()
            .map(|d| d.text.clone())
            .unwrap_or_default();

        SaveSlot {
            slot_index,
            timestamp_utc_ms,
            chapter_id: self.current_chapter_id().clone(),
            fragment_id: self.fragment_id.clone(),
            block_index: self.block_index.saturating_sub(1),
            summary_text,
            variables: (*self.variables).clone(),
        }
    }

    /// 从持久化存档槽位确定性恢复舞台视觉层、变量快照与当前交互停顿点。
    pub fn restore_save_slot(&mut self, slot: &SaveSlot) -> Result<VmStepOutcome, VmError> {
        let ch_idx = self
            .project
            .chapters
            .iter()
            .position(|c| c.id == slot.chapter_id)
            .ok_or_else(|| VmError::SaveTargetNotFound {
                chapter_id: slot.chapter_id.0.clone(),
                fragment_id: slot.fragment_id.0.clone(),
            })?;

        let has_frag = self.project.chapters[ch_idx]
            .fragments
            .iter()
            .any(|f| f.id == slot.fragment_id);
        if !has_frag {
            return Err(VmError::SaveTargetNotFound {
                chapter_id: slot.chapter_id.0.clone(),
                fragment_id: slot.fragment_id.0.clone(),
            });
        }

        self.chapter_index = ch_idx;
        self.fragment_id = slot.fragment_id.clone();
        self.block_index = 0;
        self.pending_choices = None;
        self.rollback_history.clear();
        self.stage.clear_reusing_capacity();

        // 仅回放存档游标之前的场景、立绘与背景音乐设置以重建舞台，变量表严格以存档值覆盖。
        while self.block_index < slot.block_index {
            let Some(block) = self.current_block().cloned() else {
                break;
            };
            self.block_index += 1;
            match &block {
                StoryBlock::Scene { .. }
                | StoryBlock::CharacterStage { .. }
                | StoryBlock::Sound { .. } => {
                    let _ = self.execute_single_block(&block);
                }
                StoryBlock::Dialogue { .. }
                | StoryBlock::Narration { .. }
                | StoryBlock::Branch { .. }
                | StoryBlock::If { .. }
                | StoryBlock::SetVar { .. } => {}
            }
        }

        self.variables = Arc::new(slot.variables.clone());
        Ok(self.step())
    }

    fn capture_rollback_frame(&mut self) {
        if self.rollback_history.len() >= MAX_ROLLBACK_FRAMES {
            self.rollback_history.pop_front();
        }
        self.rollback_history.push_back(RollbackFrame {
            chapter_index: self.chapter_index,
            fragment_id: self.fragment_id.clone(),
            block_index: self.block_index,
            // 仅克隆 Arc 引用计数指针，零变量表深拷贝。
            variables: Arc::clone(&self.variables),
            stage: self.stage.clone(),
            pending_choices: self.pending_choices.clone(),
        });
    }

    fn execute_single_block(&mut self, block: &StoryBlock) -> Option<VmStepOutcome> {
        match block {
            StoryBlock::Dialogue {
                id, speaker, text, ..
            } => {
                self.stage
                    .set_dialogue_line(Some(speaker.clone()), text.clone());
                self.stage.reveal_all_glyphs();
                Some(VmStepOutcome::WaitingForAdvance {
                    block_id: id.clone(),
                })
            }
            StoryBlock::Narration { id, text } => {
                self.stage.set_dialogue_line(None, text.clone());
                self.stage.reveal_all_glyphs();
                Some(VmStepOutcome::WaitingForAdvance {
                    block_id: id.clone(),
                })
            }
            StoryBlock::Scene {
                scene_id,
                background_uri,
                ..
            } => {
                self.stage.background_scene_id = Some(scene_id.clone());
                self.stage.background_uri = Some(background_uri.clone());
                None
            }
            StoryBlock::CharacterStage {
                character_id,
                portrait_uri,
                x_percent,
                y_percent,
                ..
            } => {
                self.stage
                    .upsert_portrait(character_id, portrait_uri, *x_percent, *y_percent);
                None
            }
            StoryBlock::Branch { id, options } => {
                self.pending_choices = Some(options.clone());
                Some(VmStepOutcome::WaitingForChoice {
                    block_id: id.clone(),
                    options: options.clone(),
                })
            }
            StoryBlock::If {
                variable_key,
                op,
                expected,
                then_blocks,
                else_blocks,
                ..
            } => {
                let matched = evaluate_condition(self.variables.get(variable_key), *op, expected);
                let branch_blocks = if matched { then_blocks } else { else_blocks };
                for nested in branch_blocks {
                    if let Some(outcome) = self.execute_single_block(nested) {
                        return Some(outcome);
                    }
                }
                None
            }
            StoryBlock::SetVar {
                variable_key,
                value,
                ..
            } => {
                // 仅在变量真正被写入时通过 Arc::make_mut 执行写时复制。
                Arc::make_mut(&mut self.variables).insert(variable_key.clone(), value.clone());
                None
            }
            StoryBlock::Sound {
                channel, audio_uri, ..
            } => {
                if *channel == AudioChannel::Bgm {
                    self.stage.active_bgm_uri = Some(audio_uri.clone());
                }
                None
            }
        }
    }

    fn current_block(&self) -> Option<&StoryBlock> {
        let chapter = self.project.chapters.get(self.chapter_index)?;
        let fragment = chapter.fragments.iter().find(|f| {
            f.id == self.fragment_id
                || (self.fragment_id.0.is_empty() && f.name == ENTRY_FRAGMENT_NAME)
        })?;
        fragment.blocks.get(self.block_index)
    }

    fn locate_block(&self, target_id: &BlockId) -> Option<(usize, FragmentId, usize)> {
        for (ch_idx, chapter) in self.project.chapters.iter().enumerate() {
            for fragment in &chapter.fragments {
                for (blk_idx, block) in fragment.blocks.iter().enumerate() {
                    if block.id() == target_id {
                        return Some((ch_idx, fragment.id.clone(), blk_idx));
                    }
                }
            }
        }
        None
    }
}

fn evaluate_condition(
    actual: Option<&VariableValue>,
    op: CompareOp,
    expected: &VariableValue,
) -> bool {
    match (actual, expected) {
        (Some(VariableValue::Int(a)), VariableValue::Int(b)) => match op {
            CompareOp::Eq => a == b,
            CompareOp::Ne => a != b,
            CompareOp::Gt => a > b,
            CompareOp::Gte => a >= b,
            CompareOp::Lt => a < b,
            CompareOp::Lte => a <= b,
        },
        (Some(VariableValue::Float(a)), VariableValue::Float(b)) => match op {
            CompareOp::Eq => (a - b).abs() < f64::EPSILON,
            CompareOp::Ne => (a - b).abs() >= f64::EPSILON,
            CompareOp::Gt => a > b,
            CompareOp::Gte => a >= b,
            CompareOp::Lt => a < b,
            CompareOp::Lte => a <= b,
        },
        (Some(a), b) => match op {
            CompareOp::Eq => a == b,
            CompareOp::Ne => a != b,
            CompareOp::Gt | CompareOp::Gte | CompareOp::Lt | CompareOp::Lte => false,
        },
        (None, _) => matches!(op, CompareOp::Ne),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_step_and_cow_rollback_restores_exact_state() {
        let mut project = Project::blank("p1", "RollbackTest");
        project.chapters[0].fragments[0].blocks = vec![
            StoryBlock::SetVar {
                id: BlockId("b1".to_owned()),
                variable_key: "affection".to_owned(),
                value: VariableValue::Int(10),
            },
            StoryBlock::Dialogue {
                id: BlockId("b2".to_owned()),
                speaker: "Makoto".to_owned(),
                portrait_id: None,
                text: "第一句台词".to_owned(),
                voice_uri: None,
            },
            StoryBlock::SetVar {
                id: BlockId("b3".to_owned()),
                variable_key: "affection".to_owned(),
                value: VariableValue::Int(25),
            },
            StoryBlock::Dialogue {
                id: BlockId("b4".to_owned()),
                speaker: "Makoto".to_owned(),
                portrait_id: None,
                text: "第二句台词".to_owned(),
                voice_uri: None,
            },
        ];

        let mut vm = StoryVm::new(Arc::new(project));
        let first = vm.step();
        assert_eq!(
            first,
            VmStepOutcome::WaitingForAdvance {
                block_id: BlockId("b2".to_owned())
            }
        );
        assert_eq!(
            vm.variables().get("affection"),
            Some(&VariableValue::Int(10))
        );

        let second = vm.step();
        assert_eq!(
            second,
            VmStepOutcome::WaitingForAdvance {
                block_id: BlockId("b4".to_owned())
            }
        );
        assert_eq!(
            vm.variables().get("affection"),
            Some(&VariableValue::Int(25))
        );

        // 单步回滚后必须回到执行第二段推进前的状态（affection == 10，台词回到第一句）。
        assert_eq!(vm.rollback_steps(1), 1);
        assert_eq!(
            vm.variables().get("affection"),
            Some(&VariableValue::Int(10))
        );
        assert_eq!(
            vm.stage().dialogue.as_ref().map(|d| d.text.as_str()),
            Some("第一句台词")
        );

        // 在第一句处存档，继续推进到第二句后读档，必须精确还原至第一句与好感度 10。
        let saved = vm.capture_save_slot(1, 1_700_000_000_000);
        let _ = vm.step();
        assert_eq!(
            vm.variables().get("affection"),
            Some(&VariableValue::Int(25))
        );

        let restored = vm.restore_save_slot(&saved).expect("读档必须成功");
        assert_eq!(
            restored,
            VmStepOutcome::WaitingForAdvance {
                block_id: BlockId("b2".to_owned())
            }
        );
        assert_eq!(
            vm.variables().get("affection"),
            Some(&VariableValue::Int(10))
        );
    }
}
