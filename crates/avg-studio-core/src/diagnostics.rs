//! 工程静态性能、显存（VRAM）预算与缺失素材诊断中心。
//!
//! 依据性能规范 9.1：1080p 导出游戏常驻显存不得超过 `256 MB`，4K 不得超过 `512 MB`。
//! 本模块在打包或编辑期估算工程峰值纹理显存占用并提前标出高风险场景与缺失磁盘资源。

use avg_schema::{Project, StoryBlock};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;

/// 1080p 目标显存水位预算上限（256 MB）。
pub const VRAM_BUDGET_1080P_MB: u32 = 256;

/// 单份静态性能与资源健康度诊断报告。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerformanceAuditReport {
    pub total_chapters: usize,
    pub total_blocks: usize,
    pub unique_asset_count: usize,
    pub missing_assets: Vec<String>,
    pub estimated_peak_vram_mb: u32,
    pub within_vram_sla: bool,
}

/// 扫描工程全部章节，估算单屏多层场景 + 在场立绘的峰值未压缩 RGBA 显存占用并校验磁盘素材存在性。
pub fn audit_project_performance(
    project: &Project,
    project_root: Option<&Path>,
) -> PerformanceAuditReport {
    let mut total_blocks = 0_usize;
    let mut unique_assets = BTreeSet::new();
    let mut max_concurrent_layers = 1_u32;

    for ch in &project.chapters {
        for frag in &ch.fragments {
            total_blocks += frag.blocks.len();
            let mut active_portraits = 0_u32;
            let mut active_bg_layers = 1_u32;

            for blk in &frag.blocks {
                match blk {
                    StoryBlock::Scene {
                        background_uri,
                        parallax_layers,
                        ..
                    } => {
                        if !background_uri.is_empty() {
                            unique_assets.insert(background_uri.clone());
                        }
                        for l in parallax_layers {
                            if !l.image_uri.is_empty() {
                                unique_assets.insert(l.image_uri.clone());
                            }
                        }
                        active_bg_layers = 1 + (parallax_layers.len() as u32);
                    }
                    StoryBlock::CharacterStage { portrait_uri, .. } => {
                        if !portrait_uri.is_empty() {
                            unique_assets.insert(portrait_uri.clone());
                        }
                        active_portraits = active_portraits.saturating_add(1);
                    }
                    StoryBlock::RemoveCharacter { .. } => {
                        active_portraits = active_portraits.saturating_sub(1);
                    }
                    StoryBlock::Dialogue {
                        voice_uri: Some(uri),
                        ..
                    } if !uri.is_empty() => {
                        unique_assets.insert(uri.clone());
                    }
                    StoryBlock::Sound { audio_uri, .. } if !audio_uri.is_empty() => {
                        unique_assets.insert(audio_uri.clone());
                    }
                    StoryBlock::Video { video_uri, .. } if !video_uri.is_empty() => {
                        unique_assets.insert(video_uri.clone());
                    }
                    _ => {}
                }
                max_concurrent_layers =
                    max_concurrent_layers.max(active_bg_layers + active_portraits);
            }
        }
    }

    let missing_assets = match project_root {
        Some(root) => unique_assets
            .iter()
            .filter(|uri| !root.join(uri).is_file())
            .cloned()
            .collect(),
        None => Vec::new(),
    };

    // 按工程逻辑分辨率 RGBA8 (4 bytes/pixel) + 2x 交换链与字形图集常驻基线（16 MB）估算峰值显存。
    let bytes_per_layer =
        u64::from(project.resolution.width) * u64::from(project.resolution.height) * 4;
    let layer_vram_mb =
        ((bytes_per_layer * u64::from(max_concurrent_layers)) / (1024 * 1024)) as u32;
    let estimated_peak_vram_mb = 16 + layer_vram_mb;

    PerformanceAuditReport {
        total_chapters: project.chapters.len(),
        total_blocks,
        unique_asset_count: unique_assets.len(),
        missing_assets,
        estimated_peak_vram_mb,
        within_vram_sla: estimated_peak_vram_mb <= VRAM_BUDGET_1080P_MB,
    }
}
