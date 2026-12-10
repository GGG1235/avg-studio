//! Excel 兼容 CSV（RFC 4180 + UTF-8 BOM）与 Markdown 剧本双向同步导入导出器。
//!
//! 设计要点：
//! 1. 导出 CSV 自动附加 UTF-8 BOM，确保编剧与翻译团队直接用 Microsoft Excel 双击打开中文不乱码。
//! 2. 回导 CSV 时按稳定 `block_id` 精确原地更新台词与配音绑定，完全保留场景、镜头滤镜与粒子等演出积木不被破坏。

use avg_schema::{BlockId, Project, StoryBlock};
use std::fmt::Write as _;

const UTF8_BOM: char = '\u{FEFF}';

/// 将工程内全部章节的文本/对话/旁白/备注积木导出为 Excel 兼容的 RFC 4180 CSV。
pub fn export_project_to_csv(project: &Project) -> String {
    let mut out = String::with_capacity(4096);
    out.push(UTF8_BOM);
    out.push_str("chapter_id,fragment_id,block_id,type,speaker,text,voice_uri\n");

    for chapter in &project.chapters {
        for fragment in &chapter.fragments {
            for block in &fragment.blocks {
                match block {
                    StoryBlock::Dialogue {
                        id,
                        speaker,
                        text,
                        voice_uri,
                        ..
                    } => {
                        write_csv_row(
                            &mut out,
                            &[
                                &chapter.id.0,
                                &fragment.id.0,
                                &id.0,
                                "dialogue",
                                speaker,
                                text,
                                voice_uri.as_deref().unwrap_or(""),
                            ],
                        );
                    }
                    StoryBlock::Narration { id, text } => {
                        write_csv_row(
                            &mut out,
                            &[
                                &chapter.id.0,
                                &fragment.id.0,
                                &id.0,
                                "narration",
                                "",
                                text,
                                "",
                            ],
                        );
                    }
                    StoryBlock::FloatingText { id, text, .. } => {
                        write_csv_row(
                            &mut out,
                            &[
                                &chapter.id.0,
                                &fragment.id.0,
                                &id.0,
                                "floatingText",
                                "",
                                text,
                                "",
                            ],
                        );
                    }
                    StoryBlock::Comment { id, note } => {
                        write_csv_row(
                            &mut out,
                            &[
                                &chapter.id.0,
                                &fragment.id.0,
                                &id.0,
                                "comment",
                                "",
                                note,
                                "",
                            ],
                        );
                    }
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
                    | StoryBlock::CallExtensionFunction { .. } => {}
                }
            }
        }
    }

    out
}

/// 将编剧在 Excel 中修改后的 CSV 文本回导至工程，返回成功更新或追加的条目数。
pub fn import_csv_into_project(project: &mut Project, raw_csv: &str) -> usize {
    let trimmed = raw_csv.trim_start_matches(UTF8_BOM);
    let rows = parse_csv_rows(trimmed);
    let mut updated_count = 0;

    for cols in rows.into_iter().skip(1) {
        if cols.len() < 7 {
            continue;
        }
        let ch_id = &cols[0];
        let frag_id = &cols[1];
        let blk_id = &cols[2];
        let kind = &cols[3];
        let speaker = &cols[4];
        let text = &cols[5];
        let voice = &cols[6];

        let Some(chapter) = project.chapters.iter_mut().find(|c| c.id.0 == *ch_id) else {
            continue;
        };
        let Some(fragment) = chapter.fragments.iter_mut().find(|f| f.id.0 == *frag_id) else {
            continue;
        };

        if let Some(existing) = fragment.blocks.iter_mut().find(|b| b.id().0 == *blk_id) {
            match existing {
                StoryBlock::Dialogue {
                    speaker: spk,
                    text: txt,
                    voice_uri,
                    ..
                } => {
                    *spk = speaker.clone();
                    *txt = text.clone();
                    *voice_uri = if voice.is_empty() {
                        None
                    } else {
                        Some(voice.clone())
                    };
                    updated_count += 1;
                }
                StoryBlock::Narration { text: txt, .. }
                | StoryBlock::FloatingText { text: txt, .. } => {
                    *txt = text.clone();
                    updated_count += 1;
                }
                StoryBlock::Comment { note, .. } => {
                    *note = text.clone();
                    updated_count += 1;
                }
                _ => {}
            }
        } else if kind == "dialogue" && !blk_id.is_empty() {
            fragment.blocks.push(StoryBlock::Dialogue {
                id: BlockId(blk_id.clone()),
                speaker: speaker.clone(),
                portrait_id: None,
                text: text.clone(),
                voice_uri: if voice.is_empty() {
                    None
                } else {
                    Some(voice.clone())
                },
            });
            updated_count += 1;
        }
    }

    updated_count
}

/// 将工程台词导出为人类可读的 Markdown 剧本稿（适合文案审校与打印审阅）。
pub fn export_project_to_markdown(project: &Project) -> String {
    let mut md = String::with_capacity(2048);
    let _ = writeln!(&mut md, "# {}\n", project.name);

    for chapter in &project.chapters {
        let _ = writeln!(&mut md, "## Chapter: {}\n", chapter.name);
        for fragment in &chapter.fragments {
            let _ = writeln!(&mut md, "### Fragment: {}\n", fragment.name);
            for block in &fragment.blocks {
                match block {
                    StoryBlock::Dialogue { speaker, text, .. } => {
                        let _ = writeln!(&mut md, "- **{speaker}**: {text}");
                    }
                    StoryBlock::Narration { text, .. } => {
                        let _ = writeln!(&mut md, "> {text}");
                    }
                    StoryBlock::FloatingText { text, .. } => {
                        let _ = writeln!(&mut md, "*[{text}]*");
                    }
                    StoryBlock::Comment { note, .. } => {
                        let _ = writeln!(&mut md, "<!-- {note} -->");
                    }
                    _ => {}
                }
            }
            md.push('\n');
        }
    }

    md
}

fn write_csv_row(out: &mut String, fields: &[&str]) {
    for (idx, field) in fields.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        if field.contains([',', '"', '\n', '\r']) {
            out.push('"');
            for ch in field.chars() {
                if ch == '"' {
                    out.push('"');
                }
                out.push(ch);
            }
            out.push('"');
        } else {
            out.push_str(field);
        }
    }
    out.push('\n');
}

fn parse_csv_rows(input: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut current_row = Vec::new();
    let mut current_field = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    let _ = chars.next();
                    current_field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                current_field.push(ch);
            }
            continue;
        }

        match ch {
            '"' => in_quotes = true,
            ',' => {
                current_row.push(std::mem::take(&mut current_field));
            }
            '\r' => {}
            '\n' => {
                current_row.push(std::mem::take(&mut current_field));
                if current_row.len() > 1 || !current_row[0].is_empty() {
                    rows.push(std::mem::take(&mut current_row));
                } else {
                    current_row.clear();
                }
            }
            other => current_field.push(other),
        }
    }

    if !current_field.is_empty() || !current_row.is_empty() {
        current_row.push(current_field);
        rows.push(current_row);
    }

    rows
}
