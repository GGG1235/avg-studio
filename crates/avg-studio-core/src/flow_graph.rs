//! 章节叙事流程图（Flow Graph）分层自动布局与静态逻辑诊断器。
//!
//! 设计要点：
//! 1. 使用从入口 `main` 片段出发的广度优先（BFS）拓扑分层算法自动计算节点二维画布坐标，无需引入重型 JS `elkjs`。
//! 2. 自动扫描并输出三类核心静态诊断：无入边的孤立剧本片段、指向不存在目标片段的断链、以及 `#TODO` 创作待办备注。

use avg_i18n::I18nCatalog;
use avg_schema::{Chapter, ENTRY_FRAGMENT_NAME, FragmentId, StoryBlock};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const LAYER_STRIDE_X: f32 = 260.0;
const ROW_STRIDE_Y: f32 = 120.0;

/// 流程图有向连接边语义种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowEdgeKind {
    BranchOption,
    CallSubroutine,
}

/// 流程图单个片段节点布局坐标与统计信息。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlowNode {
    pub fragment_id: FragmentId,
    pub name: String,
    pub block_count: usize,
    pub x: f32,
    pub y: f32,
    pub is_orphan: bool,
}

/// 流程图有向边。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowEdge {
    pub from_fragment: FragmentId,
    pub to_fragment: FragmentId,
    pub kind: FlowEdgeKind,
    pub label: String,
    pub is_broken: bool,
}

/// 静态诊断严重等级枚举（避免裸字符串魔法值）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    Info,
    Warning,
    Error,
}

/// 已按当前激活语言格式化完毕的静态逻辑诊断条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowDiagnostic {
    pub fragment_id: FragmentId,
    pub severity: DiagnosticSeverity,
    pub message: String,
}

/// 单章完整叙事流程图与静态诊断快照。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChapterFlowGraph {
    pub nodes: Vec<FlowNode>,
    pub edges: Vec<FlowEdge>,
    pub diagnostics: Vec<FlowDiagnostic>,
}

/// 分析指定章节并构建分层自动排版的节点图与本地化静态诊断报告。
pub fn analyze_chapter_flow(chapter: &Chapter, i18n: &I18nCatalog) -> ChapterFlowGraph {
    let known_ids: BTreeSet<FragmentId> = chapter.fragments.iter().map(|f| f.id.clone()).collect();
    let mut edges = Vec::new();
    let mut diagnostics = Vec::new();
    let mut adjacency: BTreeMap<FragmentId, Vec<FragmentId>> = BTreeMap::new();

    for frag in &chapter.fragments {
        let mut outgoing = Vec::new();
        collect_edges_and_todos(
            &frag.id,
            &frag.name,
            &frag.blocks,
            &known_ids,
            i18n,
            &mut outgoing,
            &mut edges,
            &mut diagnostics,
        );
        adjacency.insert(frag.id.clone(), outgoing);
    }

    // 从入口 `main` 片段执行 BFS 分层，计算每个可达片段的列深（Layer Depth）。
    let mut layer_of: BTreeMap<FragmentId, usize> = BTreeMap::new();
    let mut queue = VecDeque::new();
    if let Some(entry) = chapter
        .fragments
        .iter()
        .find(|f| f.name == ENTRY_FRAGMENT_NAME)
    {
        layer_of.insert(entry.id.clone(), 0);
        queue.push_back(entry.id.clone());
    }

    while let Some(curr) = queue.pop_front() {
        let next_depth = layer_of[&curr] + 1;
        if let Some(neighbors) = adjacency.get(&curr) {
            for target in neighbors {
                if known_ids.contains(target) && !layer_of.contains_key(target) {
                    layer_of.insert(target.clone(), next_depth);
                    queue.push_back(target.clone());
                }
            }
        }
    }

    let max_reachable_layer = layer_of.values().copied().max().unwrap_or(0);
    let orphan_column = max_reachable_layer + 1;
    let mut row_counters: BTreeMap<usize, usize> = BTreeMap::new();
    let mut nodes = Vec::with_capacity(chapter.fragments.len());

    for frag in &chapter.fragments {
        let is_orphan = !layer_of.contains_key(&frag.id);
        let col = layer_of.get(&frag.id).copied().unwrap_or(orphan_column);
        let row = *row_counters.entry(col).and_modify(|r| *r += 1).or_insert(0);

        if is_orphan {
            diagnostics.push(FlowDiagnostic {
                fragment_id: frag.id.clone(),
                severity: DiagnosticSeverity::Warning,
                message: i18n.t_args("diag.flow.orphan_fragment", &[("fragmentName", &frag.name)]),
            });
        }

        nodes.push(FlowNode {
            fragment_id: frag.id.clone(),
            name: frag.name.clone(),
            block_count: frag.blocks.len(),
            x: 40.0 + (col as f32) * LAYER_STRIDE_X,
            y: 40.0 + (row as f32) * ROW_STRIDE_Y,
            is_orphan,
        });
    }

    ChapterFlowGraph {
        nodes,
        edges,
        diagnostics,
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_edges_and_todos(
    source_id: &FragmentId,
    source_name: &str,
    blocks: &[StoryBlock],
    known_ids: &BTreeSet<FragmentId>,
    i18n: &I18nCatalog,
    outgoing: &mut Vec<FragmentId>,
    edges: &mut Vec<FlowEdge>,
    diagnostics: &mut Vec<FlowDiagnostic>,
) {
    for block in blocks {
        match block {
            StoryBlock::Branch { options, .. } => {
                for opt in options {
                    let is_broken = !known_ids.contains(&opt.target_fragment_id);
                    if is_broken {
                        diagnostics.push(FlowDiagnostic {
                            fragment_id: source_id.clone(),
                            severity: DiagnosticSeverity::Error,
                            message: i18n.t_args(
                                "diag.flow.broken_target",
                                &[
                                    ("sourceName", source_name),
                                    ("targetId", &opt.target_fragment_id.0),
                                ],
                            ),
                        });
                    }
                    outgoing.push(opt.target_fragment_id.clone());
                    edges.push(FlowEdge {
                        from_fragment: source_id.clone(),
                        to_fragment: opt.target_fragment_id.clone(),
                        kind: FlowEdgeKind::BranchOption,
                        label: opt.label.clone(),
                        is_broken,
                    });
                }
            }
            StoryBlock::CallFragment {
                target_fragment_id, ..
            } => {
                let is_broken = !known_ids.contains(target_fragment_id);
                if is_broken {
                    diagnostics.push(FlowDiagnostic {
                        fragment_id: source_id.clone(),
                        severity: DiagnosticSeverity::Error,
                        message: i18n.t_args(
                            "diag.flow.broken_target",
                            &[
                                ("sourceName", source_name),
                                ("targetId", &target_fragment_id.0),
                            ],
                        ),
                    });
                }
                outgoing.push(target_fragment_id.clone());
                edges.push(FlowEdge {
                    from_fragment: source_id.clone(),
                    to_fragment: target_fragment_id.clone(),
                    kind: FlowEdgeKind::CallSubroutine,
                    label: "call".to_owned(),
                    is_broken,
                });
            }
            StoryBlock::Comment { note, .. } if note.contains("TODO") => {
                diagnostics.push(FlowDiagnostic {
                    fragment_id: source_id.clone(),
                    severity: DiagnosticSeverity::Info,
                    message: i18n.t_args("diag.flow.todo_comment", &[("note", note)]),
                });
            }
            StoryBlock::If {
                then_blocks,
                else_blocks,
                ..
            } => {
                collect_edges_and_todos(
                    source_id,
                    source_name,
                    then_blocks,
                    known_ids,
                    i18n,
                    outgoing,
                    edges,
                    diagnostics,
                );
                collect_edges_and_todos(
                    source_id,
                    source_name,
                    else_blocks,
                    known_ids,
                    i18n,
                    outgoing,
                    edges,
                    diagnostics,
                );
            }
            StoryBlock::PerformanceSegment { keyframes, .. } => {
                for kf in keyframes {
                    collect_edges_and_todos(
                        source_id,
                        source_name,
                        std::slice::from_ref(&kf.action),
                        known_ids,
                        i18n,
                        outgoing,
                        edges,
                        diagnostics,
                    );
                }
            }
            StoryBlock::Dialogue { .. }
            | StoryBlock::Narration { .. }
            | StoryBlock::FloatingText { .. }
            | StoryBlock::SwitchDialogueStyle { .. }
            | StoryBlock::Comment { .. }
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
            | StoryBlock::SetVar { .. }
            | StoryBlock::Wait { .. }
            | StoryBlock::ReturnToEntry { .. }
            | StoryBlock::ShowExtensionUi { .. }
            | StoryBlock::CallExtensionFunction { .. } => {}
        }
    }
}
