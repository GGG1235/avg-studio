//! 确定性剧本虚拟机（Story VM）、子片段调用栈、时间轴演出段与写时复制（COW）Rollback 引擎。
//!
//! 设计要点：
//! 1. 变量表采用 `Arc<BTreeMap<String, VariableValue>>` 结构共享，常规推进零变量表深拷贝。
//! 2. 完整实现 `CallFragment` 可序列化子例程调用栈与 `PerformanceSegment` 时间轴演出段（菜单/切后台时整段锁定暂停）。
//! 3. 所有 28 种指令积木采用穷尽式 `match` 分发，严禁使用 `_ =>` 兜底。

pub mod lookahead;

use avg_schema::{
    AudioChannel, BlockId, ChapterId, ChoiceOption, CompareOp, ENTRY_FRAGMENT_NAME,
    FragmentCallFrame, FragmentId, PerformanceSegment, Project, SaveSlot, StoryBlock,
    TimelineKeyframe, VariableValue,
};
use avg_stage::{
    ActiveChoiceButton, ActiveFloatingText, BacklogEntry, ProgressTreeNode, StageState,
};
pub use lookahead::{DEFAULT_LOOKAHEAD_BLOCKS, collect_lookahead_assets};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use thiserror::Error;

/// Rollback 历史栈最大保留步数上限。
pub const MAX_ROLLBACK_FRAMES: usize = 500;

/// 虚拟机运行期边界错误。
#[derive(Debug, Error, PartialEq, Eq)]
pub enum VmError {
    #[error("target block not found: '{0}'")]
    TargetBlockNotFound(String),

    #[error("invalid branch choice index: {0}")]
    InvalidBranchChoice(usize),

    #[error("save slot target chapter '{chapter_id}' or fragment '{fragment_id}' not found")]
    SaveTargetNotFound {
        chapter_id: String,
        fragment_id: String,
    },

    #[error("progress tree fragment '{0}' has not been visited yet")]
    FragmentLocked(String),
}

/// 跨周目持久化的全局已读进度与剧情进度树解锁状态（柚子社 Flowchart 底座）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalPlayProgress {
    pub visited_blocks: BTreeSet<BlockId>,
    pub visited_fragments: BTreeSet<FragmentId>,
}

/// 单步可逆回滚帧快照（包含 `CallFragment` 调用栈与 COW 变量引用）。
#[derive(Debug, Clone, PartialEq)]
pub struct RollbackFrame {
    pub chapter_index: usize,
    pub fragment_id: FragmentId,
    pub block_index: usize,
    pub call_stack: Vec<FragmentCallFrame>,
    pub variables: Arc<BTreeMap<String, VariableValue>>,
    pub stage: StageState,
    pub pending_choices: Option<Vec<ChoiceOption>>,
}

/// 单次推进后的虚拟机停顿原因。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum VmStepOutcome {
    WaitingForAdvance {
        block_id: BlockId,
    },
    WaitingForChoice {
        block_id: BlockId,
        options: Vec<ChoiceOption>,
    },
    PlayingPerformance {
        segment: PerformanceSegment,
    },
    ReturnedToTitle,
    Finished,
}

#[derive(Debug, Clone)]
struct RunningTimeline {
    segment: PerformanceSegment,
    keyframes: Vec<TimelineKeyframe>,
    next_keyframe_index: usize,
}

/// 确定性剧本虚拟机实例。
#[derive(Debug)]
pub struct StoryVm {
    project: Arc<Project>,
    chapter_index: usize,
    fragment_id: FragmentId,
    block_index: usize,
    call_stack: Vec<FragmentCallFrame>,
    variables: Arc<BTreeMap<String, VariableValue>>,
    global_variables: BTreeMap<String, VariableValue>,
    stage: StageState,
    pending_choices: Option<Vec<ChoiceOption>>,
    running_timeline: Option<RunningTimeline>,
    rollback_history: VecDeque<RollbackFrame>,
    visited_blocks: BTreeSet<BlockId>,
    visited_fragments: BTreeSet<FragmentId>,
    dialogue_history: VecDeque<BacklogEntry>,
    active_locale: String,
    active_dialogue_block_id: Option<String>,
    active_dialogue_fallback: Option<String>,
    active_branch_block_id: Option<String>,
}

impl StoryVm {
    /// 从工程首章入口 `main` 片段初始化虚拟机。
    pub fn new(project: Arc<Project>) -> Self {
        let first_chapter = &project.chapters[0];
        let entry = first_chapter
            .entry_fragment()
            .expect("boundary-validated chapter must contain main fragment");
        let mut stage = StageState::new();
        stage.active_theme = project.active_theme;
        stage.ui_skin = project.ui_skin.clone();

        let mut visited_fragments = BTreeSet::new();
        visited_fragments.insert(entry.id.clone());

        Self {
            variables: Arc::new(project.initial_variables.clone()),
            global_variables: BTreeMap::new(),
            chapter_index: 0,
            fragment_id: entry.id.clone(),
            block_index: 0,
            call_stack: Vec::new(),
            stage,
            pending_choices: None,
            running_timeline: None,
            rollback_history: VecDeque::with_capacity(64),
            visited_blocks: BTreeSet::new(),
            visited_fragments,
            dialogue_history: VecDeque::with_capacity(64),
            active_locale: "zh-CN".to_owned(),
            active_dialogue_block_id: None,
            active_dialogue_fallback: None,
            active_branch_block_id: None,
            project,
        }
    }

    /// 运行时热切换剧本显示语言，并即时刷新当前舞台上的台词与选项文本。
    pub fn set_active_locale(&mut self, locale: impl Into<String>) {
        self.active_locale = locale.into();
        if let (Some(blk_id), Some(fallback)) = (
            self.active_dialogue_block_id.as_deref(),
            self.active_dialogue_fallback.as_deref(),
        ) {
            let localized = self
                .project
                .resolve_localized_text(&self.active_locale, blk_id, fallback)
                .to_owned();
            let speaker = self.stage.dialogue.as_ref().and_then(|d| d.speaker.clone());
            self.stage.set_dialogue_line(speaker, localized);
            self.stage.reveal_all_glyphs();
        }
        if let (Some(branch_id), Some(opts)) = (
            self.active_branch_block_id.as_deref(),
            self.pending_choices.as_ref(),
        ) {
            for (idx, (btn, opt)) in self
                .stage
                .active_choices
                .iter_mut()
                .zip(opts.iter())
                .enumerate()
            {
                let key = format!("{branch_id}#opt{idx}");
                btn.label = self
                    .project
                    .resolve_localized_text(&self.active_locale, &key, &opt.label)
                    .to_owned();
            }
        }
    }

    pub fn stage(&self) -> &StageState {
        &self.stage
    }

    pub fn stage_mut(&mut self) -> &mut StageState {
        &mut self.stage
    }

    pub fn variables(&self) -> &BTreeMap<String, VariableValue> {
        &self.variables
    }

    pub fn rollback_len(&self) -> usize {
        self.rollback_history.len()
    }

    /// 获取当前已累计的历史对话记录（供局内 Backlog 历史回看弹层展示，最多保留 200 条）。
    pub fn dialogue_history(&self) -> &VecDeque<BacklogEntry> {
        &self.dialogue_history
    }

    /// 判断当前游标处的下一条积木是否已在历史周目中读过（用于“仅快进已读”逻辑）。
    pub fn is_next_block_read(&self) -> bool {
        self.current_block()
            .is_some_and(|blk| self.visited_blocks.contains(blk.id()))
    }

    /// 导出可落盘的全局已读记录与剧情进度树解锁状态。
    pub fn global_progress(&self) -> GlobalPlayProgress {
        GlobalPlayProgress {
            visited_blocks: self.visited_blocks.clone(),
            visited_fragments: self.visited_fragments.clone(),
        }
    }

    /// 启动时合并加载玩家历史周目的已读记录与进度树解锁状态。
    pub fn merge_global_progress(&mut self, progress: GlobalPlayProgress) {
        self.visited_blocks.extend(progress.visited_blocks);
        self.visited_fragments.extend(progress.visited_fragments);
    }

    /// 为当前章节生成柚子社风格的局内剧情进度树节点（BFS 自动按深度与行排布，未探索节点以 `locked_label` 隐藏剧透）。
    pub fn build_progress_tree_nodes(&self, locked_label: &str) -> Vec<ProgressTreeNode> {
        let Some(chapter) = self.project.chapters.get(self.chapter_index) else {
            return Vec::new();
        };
        let Some(entry) = chapter.entry_fragment() else {
            return Vec::new();
        };

        let mut seen = BTreeSet::new();
        let mut queue: VecDeque<(FragmentId, usize, Option<usize>)> = VecDeque::new();
        let mut depth_rows: BTreeMap<usize, usize> = BTreeMap::new();
        let mut nodes: Vec<ProgressTreeNode> = Vec::new();

        seen.insert(entry.id.clone());
        queue.push_back((entry.id.clone(), 0, None));

        while let Some((fid, depth, parent_idx)) = queue.pop_front() {
            let Some(frag) = chapter.fragments.iter().find(|f| f.id == fid) else {
                continue;
            };
            let row = *depth_rows.entry(depth).or_insert(0);
            *depth_rows.get_mut(&depth).expect("depth row exists") += 1;

            let visited = self.visited_fragments.contains(&fid);
            let is_current = self.fragment_id == fid;
            let label = if visited {
                frag.name.clone()
            } else {
                locked_label.to_owned()
            };

            let my_idx = nodes.len();
            nodes.push(ProgressTreeNode {
                fragment_id: fid.0.clone(),
                label,
                depth,
                row,
                parent_index: parent_idx,
                visited,
                is_current,
            });

            // 沿 Branch 与 CallFragment 收集子节点
            for blk in &frag.blocks {
                match blk {
                    StoryBlock::Branch { options, .. } => {
                        for opt in options {
                            if seen.insert(opt.target_fragment_id.clone()) {
                                queue.push_back((
                                    opt.target_fragment_id.clone(),
                                    depth + 1,
                                    Some(my_idx),
                                ));
                            }
                        }
                    }
                    StoryBlock::CallFragment {
                        target_fragment_id, ..
                    } if seen.insert(target_fragment_id.clone()) => {
                        queue.push_back((target_fragment_id.clone(), depth + 1, Some(my_idx)));
                    }
                    _ => {}
                }
            }
        }

        nodes
    }

    /// 柚子社风格剧情进度树时空跳转：点击任意已到达过的节点直接跳转至该片段开头重新体验分支。
    pub fn jump_to_visited_fragment(
        &mut self,
        target: &FragmentId,
    ) -> Result<VmStepOutcome, VmError> {
        if !self.visited_fragments.contains(target) {
            return Err(VmError::FragmentLocked(target.0.clone()));
        }
        let has_frag = self.project.chapters[self.chapter_index]
            .fragments
            .iter()
            .any(|f| f.id == *target);
        if !has_frag {
            return Err(VmError::SaveTargetNotFound {
                chapter_id: self.project.chapters[self.chapter_index].id.0.clone(),
                fragment_id: target.0.clone(),
            });
        }

        self.capture_rollback_frame();
        self.fragment_id = target.clone();
        self.block_index = 0;
        self.call_stack.clear();
        self.pending_choices = None;
        self.running_timeline = None;
        self.stage.active_choices.clear();
        self.stage.hovered_choice = None;
        Ok(self.step())
    }

    /// 获取当前游标向后前瞻的待预加载素材路径列表（覆盖分支选项与条件分叉）。
    pub fn lookahead_assets(&self) -> Vec<String> {
        collect_lookahead_assets(
            &self.project,
            self.chapter_index,
            &self.fragment_id,
            self.block_index,
            DEFAULT_LOOKAHEAD_BLOCKS,
        )
    }

    /// 菜单打开、窗口最小化或 Steam Overlay 弹出时暂停/恢复当前正在播放的时间轴演出段。
    pub fn set_performance_paused(&mut self, paused: bool) {
        if let Some(tl) = &mut self.running_timeline {
            tl.segment.paused = paused;
            self.stage.active_performance = Some(tl.segment.clone());
        }
    }

    /// 按帧推进时间轴演出段计时并触发到期关键帧；演出播完后自动解除锁定。
    pub fn tick_performance(&mut self, delta_ms: u32) -> bool {
        let Some(mut tl) = self.running_timeline.take() else {
            return false;
        };
        if tl.segment.paused {
            self.running_timeline = Some(tl);
            return true;
        }

        tl.segment.elapsed_ms = (tl.segment.elapsed_ms + delta_ms).min(tl.segment.duration_ms);
        while let Some(kf) = tl.keyframes.get(tl.next_keyframe_index) {
            if kf.offset_ms > tl.segment.elapsed_ms {
                break;
            }
            let action = (*kf.action).clone();
            tl.next_keyframe_index += 1;
            let _ = self.execute_single_block(&action);
        }

        if tl.segment.elapsed_ms >= tl.segment.duration_ms {
            self.stage.active_performance = None;
            return false;
        }

        self.stage.active_performance = Some(tl.segment.clone());
        self.running_timeline = Some(tl);
        true
    }

    /// 向前推进直到遇到下一个玩家交互停顿点；演出段激活期间拒绝手动推进。
    pub fn step(&mut self) -> VmStepOutcome {
        if let Some(tl) = &self.running_timeline {
            return VmStepOutcome::PlayingPerformance {
                segment: tl.segment.clone(),
            };
        }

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

        loop {
            while let Some(block) = self.current_block().cloned() {
                self.block_index += 1;
                self.visited_blocks.insert(block.id().clone());
                self.visited_fragments.insert(self.fragment_id.clone());
                if let Some(outcome) = self.execute_single_block(&block) {
                    return outcome;
                }
            }

            // 若当前处于 `CallFragment` 子片段调用中，执行完毕后自动弹出返回帧回到父片段断点。
            if let Some(return_frame) = self.call_stack.pop() {
                self.chapter_index = return_frame.return_chapter_index;
                self.fragment_id = return_frame.return_fragment_id;
                self.block_index = return_frame.return_block_index;
                continue;
            }

            if self.chapter_index + 1 < self.project.chapters.len() {
                self.chapter_index += 1;
                let next_chapter = &self.project.chapters[self.chapter_index];
                let entry = next_chapter
                    .entry_fragment()
                    .expect("boundary-validated chapter must contain main fragment");
                self.fragment_id = entry.id.clone();
                self.block_index = 0;
                continue;
            }

            return VmStepOutcome::Finished;
        }
    }

    /// 提交玩家在 `Branch` 停顿点选择的选项下标。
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

        self.stage.active_choices.clear();
        self.stage.hovered_choice = None;
        self.fragment_id = chosen.target_fragment_id.clone();
        self.visited_fragments.insert(self.fragment_id.clone());
        self.block_index = 0;
        Ok(self.step())
    }

    /// 时光倒流回退指定步数，精确恢复舞台画面、调用栈与变量快照。
    pub fn rollback_steps(&mut self, steps: usize) -> usize {
        let mut restored_count = 0;
        for _ in 0..steps {
            let Some(frame) = self.rollback_history.pop_back() else {
                break;
            };
            self.chapter_index = frame.chapter_index;
            self.fragment_id = frame.fragment_id;
            self.block_index = frame.block_index;
            self.call_stack = frame.call_stack;
            self.variables = frame.variables;
            self.stage = frame.stage;
            self.pending_choices = frame.pending_choices;
            self.running_timeline = None;
            restored_count += 1;
        }
        restored_count
    }

    /// 快速前向模拟至目标积木。
    pub fn fast_forward_to_block(&mut self, target_id: &BlockId) -> Result<VmStepOutcome, VmError> {
        let Some((ch_idx, frag_id, target_idx)) = self.locate_block(target_id) else {
            return Err(VmError::TargetBlockNotFound(target_id.0.clone()));
        };

        self.chapter_index = ch_idx;
        self.fragment_id = frag_id;
        self.block_index = 0;
        self.call_stack.clear();
        self.pending_choices = None;
        self.running_timeline = None;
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

    pub fn current_chapter_id(&self) -> &ChapterId {
        &self.project.chapters[self.chapter_index].id
    }

    /// 捕获包含子片段调用栈的持久化存档槽位。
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
            call_stack: self.call_stack.clone(),
            summary_text,
            variables: (*self.variables).clone(),
        }
    }

    /// 从存档槽位确定性恢复舞台、调用栈与变量快照。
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
        self.call_stack = slot.call_stack.clone();
        self.pending_choices = None;
        self.running_timeline = None;
        self.rollback_history.clear();
        self.stage.clear_reusing_capacity();

        while self.block_index < slot.block_index {
            let Some(block) = self.current_block().cloned() else {
                break;
            };
            self.block_index += 1;
            if is_visual_setup_block(&block) {
                let _ = self.execute_single_block(&block);
            }
        }

        self.variables = Arc::new(slot.variables.clone());
        Ok(self.step())
    }

    fn push_dialogue_history(&mut self, speaker: Option<String>, text: String) {
        if self.dialogue_history.len() >= 200 {
            self.dialogue_history.pop_front();
        }
        self.dialogue_history
            .push_back(BacklogEntry { speaker, text });
    }

    fn capture_rollback_frame(&mut self) {
        if self.rollback_history.len() >= MAX_ROLLBACK_FRAMES {
            self.rollback_history.pop_front();
        }
        self.rollback_history.push_back(RollbackFrame {
            chapter_index: self.chapter_index,
            fragment_id: self.fragment_id.clone(),
            block_index: self.block_index,
            call_stack: self.call_stack.clone(),
            variables: Arc::clone(&self.variables),
            stage: self.stage.clone(),
            pending_choices: self.pending_choices.clone(),
        });
    }

    fn execute_single_block(&mut self, block: &StoryBlock) -> Option<VmStepOutcome> {
        match block {
            StoryBlock::Dialogue {
                id,
                speaker,
                text,
                voice_uri,
                ..
            } => {
                let localized = self
                    .project
                    .resolve_localized_text(&self.active_locale, &id.0, text)
                    .to_owned();
                self.active_dialogue_block_id = Some(id.0.clone());
                self.active_dialogue_fallback = Some(text.clone());
                self.push_dialogue_history(Some(speaker.clone()), localized.clone());
                self.stage
                    .set_dialogue_line(Some(speaker.clone()), localized);
                self.stage.reveal_all_glyphs();
                if let Some(v_uri) = voice_uri
                    && !v_uri.is_empty()
                {
                    self.stage.pending_voice_uri = Some(v_uri.clone());
                    self.stage.audio_cue_seq = self.stage.audio_cue_seq.wrapping_add(1);
                }
                Some(VmStepOutcome::WaitingForAdvance {
                    block_id: id.clone(),
                })
            }
            StoryBlock::Narration { id, text } => {
                let localized = self
                    .project
                    .resolve_localized_text(&self.active_locale, &id.0, text)
                    .to_owned();
                self.active_dialogue_block_id = Some(id.0.clone());
                self.active_dialogue_fallback = Some(text.clone());
                self.push_dialogue_history(None, localized.clone());
                self.stage.set_dialogue_line(None, localized);
                self.stage.reveal_all_glyphs();
                Some(VmStepOutcome::WaitingForAdvance {
                    block_id: id.clone(),
                })
            }
            StoryBlock::FloatingText {
                id,
                text,
                x_percent,
                y_percent,
                ..
            } => {
                let localized = self
                    .project
                    .resolve_localized_text(&self.active_locale, &id.0, text)
                    .to_owned();
                self.stage.floating_texts.clear();
                self.stage.floating_texts.push(ActiveFloatingText {
                    text: localized,
                    x_percent: *x_percent,
                    y_percent: *y_percent,
                });
                None
            }
            StoryBlock::SwitchDialogueStyle { style, .. } => {
                self.stage.dialogue_style = *style;
                None
            }
            StoryBlock::Comment { .. } | StoryBlock::Wait { .. } => None,
            StoryBlock::Scene {
                scene_id,
                background_uri,
                parallax_layers,
                mouse_parallax_amplitude,
                transition,
                transition_ms,
                ..
            } => {
                self.stage.floating_texts.clear();
                self.stage.background_scene_id = Some(scene_id.clone());
                let lower_uri = background_uri.to_ascii_lowercase();
                if lower_uri.ends_with(".glb") || lower_uri.ends_with(".gltf") {
                    self.stage.background_uri = None;
                    self.stage.active_3d_scene = Some(avg_stage::Stage3dScene {
                        model_uri: background_uri.clone(),
                        camera_distance: 3.4,
                        camera_pitch_deg: 10.0,
                        camera_yaw_deg: 0.0,
                        auto_rotate_deg_per_sec: 16.0,
                    });
                } else {
                    self.stage.active_3d_scene = None;
                    self.stage.background_uri = Some(background_uri.clone());
                }
                self.stage.parallax_layers = parallax_layers.clone();
                self.stage.mouse_parallax_amplitude = *mouse_parallax_amplitude;
                self.stage.stage_3d_perspective = if *mouse_parallax_amplitude > 0.0 {
                    (*mouse_parallax_amplitude / 24.0).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                self.stage.active_transition = if *transition_ms > 0 {
                    Some((*transition, 1.0))
                } else {
                    None
                };
                None
            }
            StoryBlock::DestroyScene { scene_id, .. } => {
                if self.stage.background_scene_id.as_deref() == Some(scene_id.as_str()) {
                    self.stage.background_scene_id = None;
                    self.stage.background_uri = None;
                    self.stage.active_3d_scene = None;
                    self.stage.stage_3d_perspective = 0.0;
                    self.stage.parallax_layers.clear();
                }
                None
            }
            StoryBlock::CharacterStage {
                character_id,
                portrait_uri,
                x_percent,
                y_percent,
                scale,
                ..
            } => {
                self.stage.upsert_portrait(
                    character_id,
                    portrait_uri,
                    *x_percent,
                    *y_percent,
                    *scale,
                );
                None
            }
            StoryBlock::RemoveCharacter { character_id, .. } => {
                self.stage.remove_portrait(character_id);
                None
            }
            StoryBlock::AnimateSprite {
                character_id,
                preset,
                ..
            } => {
                if let Some(p) = self
                    .stage
                    .portraits
                    .iter_mut()
                    .find(|p| p.character_id == *character_id)
                {
                    p.last_motion = Some(*preset);
                }
                None
            }
            StoryBlock::PortraitStyleRule {
                highlight_active_speaker,
                inactive_dim_factor,
                ..
            } => {
                self.stage.speaker_focus_rule =
                    Some((*highlight_active_speaker, *inactive_dim_factor));
                None
            }
            StoryBlock::Camera {
                offset_x,
                offset_y,
                zoom,
                filters,
                ..
            } => {
                self.stage.camera_offset = [*offset_x, *offset_y];
                self.stage.camera_zoom = *zoom;
                self.stage.camera_filters = *filters;
                None
            }
            StoryBlock::ResetCamera { .. } => {
                self.stage.reset_camera();
                None
            }
            StoryBlock::Curtain {
                closed,
                mode,
                color_hex,
                ..
            } => {
                self.stage.curtain = Some((*closed, *mode, parse_hex_rgba(color_hex)));
                None
            }
            StoryBlock::Particle {
                enabled,
                preset,
                intensity,
                ..
            } => {
                self.stage.active_particles = if *enabled {
                    Some((*preset, (*intensity).max(0.4)))
                } else {
                    None
                };
                None
            }
            StoryBlock::Sound {
                channel, audio_uri, ..
            } => {
                match channel {
                    AudioChannel::Bgm | AudioChannel::Ambience => {
                        self.stage.active_bgm_uri = Some(audio_uri.clone());
                    }
                    AudioChannel::Se => {
                        self.stage.pending_sfx_uri = Some(audio_uri.clone());
                        self.stage.audio_cue_seq = self.stage.audio_cue_seq.wrapping_add(1);
                    }
                    AudioChannel::Voice => {
                        self.stage.pending_voice_uri = Some(audio_uri.clone());
                        self.stage.audio_cue_seq = self.stage.audio_cue_seq.wrapping_add(1);
                    }
                }
                None
            }
            StoryBlock::StopSound { channel, .. } => {
                if *channel == AudioChannel::Bgm {
                    self.stage.active_bgm_uri = None;
                }
                None
            }
            StoryBlock::Video { video_uri, .. } => {
                self.stage.active_video_uri = Some(video_uri.clone());
                None
            }
            StoryBlock::StopVideo { .. } => {
                self.stage.active_video_uri = None;
                None
            }
            StoryBlock::Branch { id, options, .. } => {
                let visible: Vec<ChoiceOption> = options
                    .iter()
                    .filter(|opt| {
                        opt.visible_if_flag.as_ref().is_none_or(|flag| {
                            matches!(self.variables.get(flag), Some(VariableValue::Bool(true)))
                        })
                    })
                    .cloned()
                    .collect();
                self.active_branch_block_id = Some(id.0.clone());
                self.stage.active_choices = visible
                    .iter()
                    .enumerate()
                    .map(|(opt_idx, opt)| {
                        let key = format!("{}#opt{opt_idx}", id.0);
                        let label = self
                            .project
                            .resolve_localized_text(&self.active_locale, &key, &opt.label)
                            .to_owned();
                        ActiveChoiceButton {
                            label,
                            enabled: opt.required_flag.as_ref().is_none_or(|flag| {
                                matches!(self.variables.get(flag), Some(VariableValue::Bool(true)))
                            }),
                        }
                    })
                    .collect();
                self.stage.hovered_choice = None;
                self.pending_choices = Some(visible.clone());
                Some(VmStepOutcome::WaitingForChoice {
                    block_id: id.clone(),
                    options: visible,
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
                let actual = self
                    .variables
                    .get(variable_key)
                    .or_else(|| self.global_variables.get(variable_key));
                let matched = evaluate_condition(actual, *op, expected);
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
                persistent_global,
                ..
            } => {
                Arc::make_mut(&mut self.variables).insert(variable_key.clone(), value.clone());
                if *persistent_global {
                    self.global_variables
                        .insert(variable_key.clone(), value.clone());
                }
                None
            }
            StoryBlock::CallFragment {
                target_fragment_id, ..
            } => {
                let target_exists = self.project.chapters[self.chapter_index]
                    .fragments
                    .iter()
                    .any(|f| f.id == *target_fragment_id);
                if target_exists {
                    self.call_stack.push(FragmentCallFrame {
                        return_chapter_index: self.chapter_index,
                        return_fragment_id: self.fragment_id.clone(),
                        return_block_index: self.block_index,
                    });
                    self.fragment_id = target_fragment_id.clone();
                    self.visited_fragments.insert(self.fragment_id.clone());
                    self.block_index = 0;
                }
                None
            }
            StoryBlock::ReturnToEntry { .. } => {
                self.call_stack.clear();
                self.pending_choices = None;
                self.running_timeline = None;
                Some(VmStepOutcome::ReturnedToTitle)
            }
            StoryBlock::PerformanceSegment {
                id,
                name,
                duration_ms,
                keyframes,
            } => {
                let mut sorted = keyframes.clone();
                sorted.sort_by_key(|k| k.offset_ms);
                let seg = PerformanceSegment {
                    id: id.clone(),
                    name: name.clone(),
                    elapsed_ms: 0,
                    duration_ms: (*duration_ms).max(1),
                    paused: false,
                };
                self.stage.active_performance = Some(seg.clone());
                self.running_timeline = Some(RunningTimeline {
                    segment: seg.clone(),
                    keyframes: sorted,
                    next_keyframe_index: 0,
                });
                let _ = self.tick_performance(0);
                Some(VmStepOutcome::PlayingPerformance { segment: seg })
            }
            StoryBlock::ShowExtensionUi {
                extension_ui_id, ..
            } => {
                self.stage.active_extension_ui = Some(extension_ui_id.clone());
                None
            }
            StoryBlock::CallExtensionFunction { .. } => None,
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

fn is_visual_setup_block(block: &StoryBlock) -> bool {
    matches!(
        block,
        StoryBlock::SwitchDialogueStyle { .. }
            | StoryBlock::Scene { .. }
            | StoryBlock::DestroyScene { .. }
            | StoryBlock::CharacterStage { .. }
            | StoryBlock::RemoveCharacter { .. }
            | StoryBlock::PortraitStyleRule { .. }
            | StoryBlock::Camera { .. }
            | StoryBlock::ResetCamera { .. }
            | StoryBlock::Curtain { .. }
            | StoryBlock::Particle { .. }
            | StoryBlock::Sound { .. }
            | StoryBlock::StopSound { .. }
    )
}

fn parse_hex_rgba(hex: &str) -> [f32; 4] {
    let trimmed = hex.trim_start_matches('#');
    if trimmed.len() == 6
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&trimmed[0..2], 16),
            u8::from_str_radix(&trimmed[2..4], 16),
            u8::from_str_radix(&trimmed[4..6], 16),
        )
    {
        return [
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
            1.0,
        ];
    }
    [0.0, 0.0, 0.0, 1.0]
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
    use avg_schema::Fragment;

    #[test]
    fn subroutine_call_fragment_stack_and_lookahead_work_deterministically() {
        let mut project = Project::blank("p-sub", "SubroutineTest");
        project.chapters[0].fragments[0].blocks = vec![
            StoryBlock::CallFragment {
                id: BlockId("call-1".to_owned()),
                target_fragment_id: FragmentId("frag-sub".to_owned()),
            },
            StoryBlock::Dialogue {
                id: BlockId("after-call".to_owned()),
                speaker: "Makoto".to_owned(),
                portrait_id: None,
                text: "子片段返回后的父流程台词".to_owned(),
                voice_uri: None,
            },
        ];
        project.chapters[0].fragments.push(Fragment {
            id: FragmentId("frag-sub".to_owned()),
            name: "sub".to_owned(),
            blocks: vec![
                StoryBlock::Sound {
                    id: BlockId("sub-bgm".to_owned()),
                    channel: AudioChannel::Bgm,
                    audio_uri: "bgm/sub_theme.ogg".to_owned(),
                    loop_playback: true,
                },
                StoryBlock::Dialogue {
                    id: BlockId("sub-dlg".to_owned()),
                    speaker: "Yiye".to_owned(),
                    portrait_id: None,
                    text: "子片段内部台词".to_owned(),
                    voice_uri: None,
                },
            ],
        });

        let mut vm = StoryVm::new(Arc::new(project));
        // 验证前瞻预加载器能穿透 CallFragment 发现子片段内的音频资源。
        let prefetched = vm.lookahead_assets();
        assert!(prefetched.contains(&"bgm/sub_theme.ogg".to_owned()));

        let in_sub = vm.step();
        assert_eq!(
            in_sub,
            VmStepOutcome::WaitingForAdvance {
                block_id: BlockId("sub-dlg".to_owned())
            }
        );

        // 在子片段内部存档，继续返回父片段后再读档，必须精确恢复回子片段并保留返回调用栈！
        let mid_sub_save = vm.capture_save_slot(2, 1_700_000_123_000);

        let returned = vm.step();
        assert_eq!(
            returned,
            VmStepOutcome::WaitingForAdvance {
                block_id: BlockId("after-call".to_owned())
            }
        );

        let restored = vm
            .restore_save_slot(&mid_sub_save)
            .expect("子片段内读档必须成功");
        assert_eq!(
            restored,
            VmStepOutcome::WaitingForAdvance {
                block_id: BlockId("sub-dlg".to_owned())
            }
        );
        let resumed_parent = vm.step();
        assert_eq!(
            resumed_parent,
            VmStepOutcome::WaitingForAdvance {
                block_id: BlockId("after-call".to_owned())
            }
        );
    }
}
