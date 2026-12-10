//! 分支感知的预测性资源前瞻扫描器（Branch-Aware Predictive Lookahead）。
//!
//! 设计要点（对应性能规范 9.2）：
//! 从虚拟机当前游标向后扫描接下来的 `window` 个积木块；一旦遇到 `Branch` 或 `If` 分叉，
//! 自动同时展开所有直接可达选项目标片段与真假子分支的首批积木，使后台线程能在玩家点击前提前完成解密与纹理解码。

use avg_schema::{Chapter, FragmentId, Project, StoryBlock};
use std::collections::BTreeSet;

/// 默认向前预测的指令积木窗口深度。
pub const DEFAULT_LOOKAHEAD_BLOCKS: usize = 10;

/// 收集当前游标后续窗口（含分支分叉）即将消费的所有去重资源逻辑路径。
pub fn collect_lookahead_assets(
    project: &Project,
    chapter_index: usize,
    fragment_id: &FragmentId,
    block_index: usize,
    window: usize,
) -> Vec<String> {
    let Some(chapter) = project.chapters.get(chapter_index) else {
        return Vec::new();
    };
    let Some(fragment) = chapter.fragments.iter().find(|f| &f.id == fragment_id) else {
        return Vec::new();
    };

    let mut uris = BTreeSet::new();
    let slice_end = (block_index + window).min(fragment.blocks.len());
    scan_block_slice(
        chapter,
        &fragment.blocks[block_index..slice_end],
        window.saturating_sub(1),
        &mut uris,
    );
    uris.into_iter().collect()
}

fn scan_block_slice(
    chapter: &Chapter,
    blocks: &[StoryBlock],
    branch_budget: usize,
    out: &mut BTreeSet<String>,
) {
    for block in blocks {
        match block {
            StoryBlock::Dialogue {
                voice_uri: Some(uri),
                ..
            } if !uri.is_empty() => {
                out.insert(uri.clone());
            }
            StoryBlock::Scene {
                background_uri,
                parallax_layers,
                ..
            } => {
                if !background_uri.is_empty() {
                    out.insert(background_uri.clone());
                }
                for layer in parallax_layers {
                    if !layer.image_uri.is_empty() {
                        out.insert(layer.image_uri.clone());
                    }
                }
            }
            StoryBlock::CharacterStage { portrait_uri, .. } if !portrait_uri.is_empty() => {
                out.insert(portrait_uri.clone());
            }
            StoryBlock::Sound { audio_uri, .. } if !audio_uri.is_empty() => {
                out.insert(audio_uri.clone());
            }
            StoryBlock::Video { video_uri, .. } if !video_uri.is_empty() => {
                out.insert(video_uri.clone());
            }
            StoryBlock::If {
                then_blocks,
                else_blocks,
                ..
            } => {
                scan_block_slice(chapter, then_blocks, branch_budget / 2, out);
                scan_block_slice(chapter, else_blocks, branch_budget / 2, out);
            }
            StoryBlock::Branch { options, .. } if branch_budget > 0 => {
                let per_branch = (branch_budget / 2).max(2);
                for opt in options {
                    if let Some(target_frag) = chapter
                        .fragments
                        .iter()
                        .find(|f| f.id == opt.target_fragment_id)
                    {
                        let end = per_branch.min(target_frag.blocks.len());
                        scan_block_slice(chapter, &target_frag.blocks[..end], 0, out);
                    }
                }
            }
            StoryBlock::CallFragment {
                target_fragment_id, ..
            } if branch_budget > 0 => {
                if let Some(target_frag) = chapter
                    .fragments
                    .iter()
                    .find(|f| &f.id == target_fragment_id)
                {
                    let end = (branch_budget / 2).max(2).min(target_frag.blocks.len());
                    scan_block_slice(chapter, &target_frag.blocks[..end], 0, out);
                }
            }
            StoryBlock::PerformanceSegment { keyframes, .. } => {
                for kf in keyframes {
                    scan_block_slice(chapter, std::slice::from_ref(&kf.action), 0, out);
                }
            }
            StoryBlock::Dialogue { .. }
            | StoryBlock::Narration { .. }
            | StoryBlock::FloatingText { .. }
            | StoryBlock::SwitchDialogueStyle { .. }
            | StoryBlock::Comment { .. }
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
            | StoryBlock::SetVar { .. }
            | StoryBlock::Wait { .. }
            | StoryBlock::CallFragment { .. }
            | StoryBlock::ReturnToEntry { .. }
            | StoryBlock::ShowExtensionUi { .. }
            | StoryBlock::CallExtensionFunction { .. } => {}
        }
    }
}
