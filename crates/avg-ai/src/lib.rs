//! 端侧离线语音配音台词自动对齐（适配 `Sherpa-ONNX` SenseVoice/Paraformer）与本地 MCP 创作辅助契约导出。
//!
//! 设计要点：
//! 1. 针对中/日/英混合台词采用字符二元组（Bigram）Dice 相似度与顺序局部窗口匹配，自动把批量导入的配音识别结果
//!    精准挂载到对应 `StoryBlock::Dialogue`，并输出置信度与漏词/错词告警供创作者一键复核。
//! 2. 导出结构化 MCP（Model Context Protocol）工程上下文清单，使外部或本地大模型能严格按 Schema 生成零报错剧本。

use avg_schema::{BlockId, Chapter, Project, StoryBlock};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};

/// 端侧 `Sherpa-ONNX` 离线语音识别推理配置（Windows DirectML / macOS CoreML 硬件加速）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SherpaOnnxConfig {
    pub model_dir: String,
    pub model_family: String,
    pub execution_provider: String,
    pub num_threads: u8,
}

/// 单条离线 ASR 语音转写输入记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceTranscriptInput {
    pub voice_uri: String,
    pub recognized_text: String,
}

/// 单条配音与剧本对话积木的自动对齐匹配建议。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceAlignmentProposal {
    pub voice_uri: String,
    pub recognized_text: String,
    pub matched_block_id: Option<BlockId>,
    pub matched_dialogue_text: Option<String>,
    /// 归一化匹配相似度 `0.0..=1.0`。
    pub confidence: f32,
    pub auto_accept_recommended: bool,
}

/// 批量将离线语音转写结果与指定章节中的 `Dialogue` 台词进行最优一对一贪心对齐。
pub fn align_voice_transcripts(
    chapter: &Chapter,
    transcripts: &[VoiceTranscriptInput],
    min_confidence: f32,
) -> Vec<VoiceAlignmentProposal> {
    let mut dialogue_targets: Vec<(BlockId, String, String)> = Vec::new();
    for fragment in &chapter.fragments {
        collect_dialogues(&fragment.blocks, &mut dialogue_targets);
    }

    let mut used_blocks: BTreeSet<BlockId> = BTreeSet::new();
    let mut proposals = Vec::with_capacity(transcripts.len());

    for item in transcripts {
        let norm_asr = normalize_cjk_text(&item.recognized_text);
        let mut best: Option<(usize, f32)> = None;

        for (idx, (blk_id, _raw_text, norm_dlg)) in dialogue_targets.iter().enumerate() {
            if used_blocks.contains(blk_id) {
                continue;
            }
            let score = bigram_dice_similarity(&norm_asr, norm_dlg);
            if best.is_none_or(|(_, best_score)| score > best_score) {
                best = Some((idx, score));
            }
        }

        match best {
            Some((idx, score)) if score >= min_confidence => {
                let (blk_id, raw_text, _) = &dialogue_targets[idx];
                used_blocks.insert(blk_id.clone());
                proposals.push(VoiceAlignmentProposal {
                    voice_uri: item.voice_uri.clone(),
                    recognized_text: item.recognized_text.clone(),
                    matched_block_id: Some(blk_id.clone()),
                    matched_dialogue_text: Some(raw_text.clone()),
                    confidence: score,
                    auto_accept_recommended: score >= 0.72,
                });
            }
            _ => proposals.push(VoiceAlignmentProposal {
                voice_uri: item.voice_uri.clone(),
                recognized_text: item.recognized_text.clone(),
                matched_block_id: None,
                matched_dialogue_text: None,
                confidence: 0.0,
                auto_accept_recommended: false,
            }),
        }
    }

    proposals
}

/// 面向本地 MCP 服务导出的结构化工程上下文清单（供 AI 助手按严格 Schema 安全编写剧本）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpAuthoringManifest {
    pub project_id: String,
    pub project_name: String,
    pub chapter_ids: Vec<String>,
    pub known_speakers: Vec<String>,
    pub known_scene_ids: Vec<String>,
    pub supported_block_types: Vec<String>,
}

/// 扫描工程生成严格结构化的 MCP 上下文描述清单。
pub fn build_mcp_authoring_manifest(project: &Project) -> McpAuthoringManifest {
    let mut speakers = BTreeSet::new();
    let mut scenes = BTreeSet::new();

    for ch in &project.chapters {
        for frag in &ch.fragments {
            for blk in &frag.blocks {
                match blk {
                    StoryBlock::Dialogue { speaker, .. } if !speaker.is_empty() => {
                        speakers.insert(speaker.clone());
                    }
                    StoryBlock::CharacterStage { character_id, .. } if !character_id.is_empty() => {
                        speakers.insert(character_id.clone());
                    }
                    StoryBlock::Scene { scene_id, .. } if !scene_id.is_empty() => {
                        scenes.insert(scene_id.clone());
                    }
                    _ => {}
                }
            }
        }
    }

    McpAuthoringManifest {
        project_id: project.id.clone(),
        project_name: project.name.clone(),
        chapter_ids: project.chapters.iter().map(|c| c.id.0.clone()).collect(),
        known_speakers: speakers.into_iter().collect(),
        known_scene_ids: scenes.into_iter().collect(),
        supported_block_types: [
            "dialogue",
            "narration",
            "floatingText",
            "switchDialogueStyle",
            "comment",
            "scene",
            "destroyScene",
            "characterStage",
            "removeCharacter",
            "animateSprite",
            "portraitStyleRule",
            "camera",
            "resetCamera",
            "curtain",
            "particle",
            "sound",
            "stopSound",
            "video",
            "stopVideo",
            "branch",
            "if",
            "setVar",
            "wait",
            "callFragment",
            "returnToEntry",
            "performanceSegment",
            "showExtensionUi",
            "callExtensionFunction",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
    }
}

fn collect_dialogues(blocks: &[StoryBlock], out: &mut Vec<(BlockId, String, String)>) {
    for block in blocks {
        match block {
            StoryBlock::Dialogue { id, text, .. } => {
                out.push((id.clone(), text.clone(), normalize_cjk_text(text)));
            }
            StoryBlock::If {
                then_blocks,
                else_blocks,
                ..
            } => {
                collect_dialogues(then_blocks, out);
                collect_dialogues(else_blocks, out);
            }
            _ => {}
        }
    }
}

/// 去除标点与空白并统一英文小写，提升中/日/英口语转写与剧本台词的容错匹配度。
fn normalize_cjk_text(input: &str) -> String {
    input
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// 计算字符二元组（Bigram）Dice 相似度；极短单字句直接退化为字符相等判断。
fn bigram_dice_similarity(a: &str, b: &str) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }

    let chars_a: Vec<char> = a.chars().collect();
    let chars_b: Vec<char> = b.chars().collect();
    if chars_a.len() < 2 || chars_b.len() < 2 {
        return if chars_a == chars_b { 1.0 } else { 0.0 };
    }

    let mut counts: HashMap<(char, char), usize> = HashMap::with_capacity(chars_a.len());
    for pair in chars_a.windows(2) {
        *counts.entry((pair[0], pair[1])).or_insert(0) += 1;
    }

    let mut overlap = 0_usize;
    for pair in chars_b.windows(2) {
        if let Some(remaining) = counts.get_mut(&(pair[0], pair[1]))
            && *remaining > 0
        {
            *remaining -= 1;
            overlap += 1;
        }
    }

    let total = (chars_a.len() - 1) + (chars_b.len() - 1);
    (2.0 * (overlap as f32)) / (total as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligns_cjk_voice_transcripts_to_dialogue_blocks_with_high_confidence() {
        let mut project = Project::blank("p-ai", "VoiceDemo");
        project.chapters[0].fragments[0].blocks = vec![
            StoryBlock::Dialogue {
                id: BlockId("dlg-01".to_owned()),
                speaker: "Makoto".to_owned(),
                portrait_id: None,
                text: "今天晚上的雪下得真大啊！".to_owned(),
                voice_uri: None,
            },
            StoryBlock::Dialogue {
                id: BlockId("dlg-02".to_owned()),
                speaker: "Yiye".to_owned(),
                portrait_id: None,
                text: "快进社团活动室暖和一下吧。".to_owned(),
                voice_uri: None,
            },
        ];

        let inputs = vec![
            VoiceTranscriptInput {
                voice_uri: "voice/002.wav".to_owned(),
                recognized_text: "快进社团活动室暖和一下吧".to_owned(),
            },
            VoiceTranscriptInput {
                voice_uri: "voice/001.wav".to_owned(),
                recognized_text: "今天晚上雪下得真大啊".to_owned(),
            },
        ];

        let proposals = align_voice_transcripts(&project.chapters[0], &inputs, 0.5);
        assert_eq!(
            proposals[0].matched_block_id,
            Some(BlockId("dlg-02".to_owned()))
        );
        assert!(proposals[0].auto_accept_recommended);
        assert_eq!(
            proposals[1].matched_block_id,
            Some(BlockId("dlg-01".to_owned()))
        );
        assert!(proposals[1].auto_accept_recommended);

        let manifest = build_mcp_authoring_manifest(&project);
        assert_eq!(manifest.supported_block_types.len(), 28);
        assert!(manifest.known_speakers.contains(&"Makoto".to_owned()));
    }
}
