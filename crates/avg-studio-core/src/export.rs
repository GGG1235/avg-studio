//! 独立桌面游戏包导出流水线（封装 `.avgpak` 加密容器并配对轻量原生播放器空壳）。

use crate::commands::StudioError;
use avg_schema::{Project, StoryBlock};
use avg_vfs::{AvgpakBuilder, standalone_release_master_key};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// 将工程 JSON 与实际存在的本地引用素材打包为加密 `game.avgpak`，并尝试复制独立原生播放器可执行文件。
pub(crate) fn export_standalone_package(
    project: &Project,
    project_root: Option<&Path>,
    output_dir: &Path,
) -> Result<PathBuf, StudioError> {
    fs::create_dir_all(output_dir)?;

    let mut builder = AvgpakBuilder::new();
    let project_bytes =
        serde_json::to_vec_pretty(project).map_err(|err| std::io::Error::other(err.to_string()))?;
    builder.add_file("project.json", project_bytes);

    if let Some(root) = project_root {
        let mut referenced_uris = BTreeSet::new();
        for chapter in &project.chapters {
            for fragment in &chapter.fragments {
                collect_asset_uris(&fragment.blocks, &mut referenced_uris);
            }
        }

        for uri in referenced_uris {
            let candidate = root.join(&uri);
            if candidate.is_file() {
                let bytes = fs::read(&candidate)?;
                builder.add_file(uri, bytes);
            }
        }
    }

    let pak_path = output_dir.join("game.avgpak");
    let master_key = standalone_release_master_key();
    builder.write_to_file(&pak_path, &master_key)?;

    // 若同级构建目录中已编译出轻量独立播放器二进制，则自动复制至导出目录实现开箱即玩。
    copy_prebuilt_player_if_present(output_dir, &project.name);

    Ok(pak_path)
}

fn collect_asset_uris(blocks: &[StoryBlock], out: &mut BTreeSet<String>) {
    for block in blocks {
        match block {
            StoryBlock::Dialogue {
                voice_uri: Some(uri),
                ..
            } if !uri.is_empty() => {
                out.insert(uri.clone());
            }
            StoryBlock::Scene { background_uri, .. } if !background_uri.is_empty() => {
                out.insert(background_uri.clone());
            }
            StoryBlock::CharacterStage { portrait_uri, .. } if !portrait_uri.is_empty() => {
                out.insert(portrait_uri.clone());
            }
            StoryBlock::Sound { audio_uri, .. } if !audio_uri.is_empty() => {
                out.insert(audio_uri.clone());
            }
            StoryBlock::If {
                then_blocks,
                else_blocks,
                ..
            } => {
                collect_asset_uris(then_blocks, out);
                collect_asset_uris(else_blocks, out);
            }
            StoryBlock::Dialogue { .. }
            | StoryBlock::Narration { .. }
            | StoryBlock::Scene { .. }
            | StoryBlock::CharacterStage { .. }
            | StoryBlock::Branch { .. }
            | StoryBlock::SetVar { .. }
            | StoryBlock::Sound { .. } => {}
        }
    }
}

fn copy_prebuilt_player_if_present(output_dir: &Path, project_name: &str) {
    let binary_name = if cfg!(windows) {
        "avg-player-desktop.exe"
    } else {
        "avg-player-desktop"
    };

    let mut search_candidates: Vec<PathBuf> = Vec::with_capacity(4);
    if let Ok(current_exe) = std::env::current_exe()
        && let Some(dir) = current_exe.parent()
    {
        search_candidates.push(dir.join(binary_name));
    }
    search_candidates.push(PathBuf::from("target/release").join(binary_name));
    search_candidates.push(PathBuf::from("target/debug").join(binary_name));

    let Some(source_bin) = search_candidates.into_iter().find(|p| p.is_file()) else {
        return;
    };

    let safe_stem: String = project_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let target_stem = if safe_stem.is_empty() {
        "AVGPlayer"
    } else {
        safe_stem.as_str()
    };
    let target_name = if cfg!(windows) {
        format!("{target_stem}.exe")
    } else {
        target_stem.to_owned()
    };
    let _ = fs::copy(source_bin, output_dir.join(target_name));
}
