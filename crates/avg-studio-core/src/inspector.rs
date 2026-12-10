//! 智能属性检查器辅助推导（全局输入候选池、当前游标在场可见角色推导与 16:9 九宫格锚点表）。

use avg_schema::{AnchorPoint, BlockId, Fragment, Project, StoryBlock};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// 九宫格单个锚点快捷坐标项。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnchorPresetItem {
    pub anchor: AnchorPoint,
    pub x_percent: f32,
    pub y_percent: f32,
}

/// 推送给双端原生检查器面板的上下文智能辅助数据。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InspectorAssistContext {
    pub speaker_suggestions: Vec<String>,
    pub scene_suggestions: Vec<String>,
    pub onstage_characters: Vec<String>,
    pub anchor_presets: Vec<AnchorPresetItem>,
}

/// 汇总全工程历史角色名、场景名候选池，并推算选中积木所在位置的实时在场角色列表。
pub fn compute_inspector_assist(
    project: &Project,
    active_fragment: Option<&Fragment>,
    selected_block_id: Option<&BlockId>,
) -> InspectorAssistContext {
    let mut speakers = BTreeSet::new();
    let mut scenes = BTreeSet::new();

    for chapter in &project.chapters {
        for fragment in &chapter.fragments {
            collect_suggestions(&fragment.blocks, &mut speakers, &mut scenes);
        }
    }

    let onstage_characters = match (active_fragment, selected_block_id) {
        (Some(frag), Some(target_id)) => infer_onstage_characters(frag, Some(target_id)),
        (Some(frag), None) => infer_onstage_characters(frag, None),
        (None, _) => Vec::new(),
    };

    let anchors = [
        AnchorPoint::TopLeft,
        AnchorPoint::TopCenter,
        AnchorPoint::TopRight,
        AnchorPoint::MiddleLeft,
        AnchorPoint::Center,
        AnchorPoint::MiddleRight,
        AnchorPoint::BottomLeft,
        AnchorPoint::BottomCenter,
        AnchorPoint::BottomRight,
    ];
    let anchor_presets = anchors
        .into_iter()
        .map(|anchor| {
            let (x_percent, y_percent) = anchor.preset_percent();
            AnchorPresetItem {
                anchor,
                x_percent,
                y_percent,
            }
        })
        .collect();

    InspectorAssistContext {
        speaker_suggestions: speakers.into_iter().collect(),
        scene_suggestions: scenes.into_iter().collect(),
        onstage_characters,
        anchor_presets,
    }
}

fn collect_suggestions(
    blocks: &[StoryBlock],
    speakers: &mut BTreeSet<String>,
    scenes: &mut BTreeSet<String>,
) {
    for block in blocks {
        match block {
            StoryBlock::Dialogue { speaker, .. } => {
                if !speaker.is_empty() {
                    speakers.insert(speaker.clone());
                }
            }
            StoryBlock::CharacterStage { character_id, .. }
            | StoryBlock::RemoveCharacter { character_id, .. }
            | StoryBlock::AnimateSprite { character_id, .. } => {
                if !character_id.is_empty() {
                    speakers.insert(character_id.clone());
                }
            }
            StoryBlock::Scene { scene_id, .. } | StoryBlock::DestroyScene { scene_id, .. } => {
                if !scene_id.is_empty() {
                    scenes.insert(scene_id.clone());
                }
            }
            StoryBlock::If {
                then_blocks,
                else_blocks,
                ..
            } => {
                collect_suggestions(then_blocks, speakers, scenes);
                collect_suggestions(else_blocks, speakers, scenes);
            }
            StoryBlock::PerformanceSegment { keyframes, .. } => {
                for kf in keyframes {
                    collect_suggestions(std::slice::from_ref(&kf.action), speakers, scenes);
                }
            }
            StoryBlock::Narration { .. }
            | StoryBlock::FloatingText { .. }
            | StoryBlock::SwitchDialogueStyle { .. }
            | StoryBlock::Comment { .. }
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
            | StoryBlock::SetVar { .. }
            | StoryBlock::Wait { .. }
            | StoryBlock::CallFragment { .. }
            | StoryBlock::ReturnToEntry { .. }
            | StoryBlock::ShowExtensionUi { .. }
            | StoryBlock::CallExtensionFunction { .. } => {}
        }
    }
}

fn infer_onstage_characters(fragment: &Fragment, stop_at: Option<&BlockId>) -> Vec<String> {
    let mut visible = BTreeSet::new();
    for block in &fragment.blocks {
        match block {
            StoryBlock::CharacterStage { character_id, .. } => {
                visible.insert(character_id.clone());
            }
            StoryBlock::RemoveCharacter { character_id, .. } => {
                visible.remove(character_id);
            }
            StoryBlock::Dialogue { .. }
            | StoryBlock::Narration { .. }
            | StoryBlock::FloatingText { .. }
            | StoryBlock::SwitchDialogueStyle { .. }
            | StoryBlock::Comment { .. }
            | StoryBlock::Scene { .. }
            | StoryBlock::DestroyScene { .. }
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
            | StoryBlock::CallExtensionFunction { .. } => {}
        }
        if stop_at.is_some_and(|target| block.id() == target) {
            break;
        }
    }
    visible.into_iter().collect()
}
