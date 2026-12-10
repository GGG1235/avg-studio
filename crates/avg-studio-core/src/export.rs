//! 独立桌面游戏包导出流水线（封装 `.avgpak` 加密容器、11 大系统 UI 槽位文档及轻量原生播放器空壳）。

use crate::commands::StudioError;
use crate::default_shell::build_default_shell_documents;
use avg_schema::{Project, StoryBlock};
use avg_vfs::{AvgpakBuilder, standalone_release_master_key};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// 将工程 JSON、11 个系统槽位主题化 Visual UI 文档与本地引用素材打包为加密 `game.avgpak`。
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

    // 将当前激活主题下的全部 11 个标准系统槽位声明式文档一并加密封入包内。
    for doc in build_default_shell_documents(project.active_theme) {
        let doc_bytes = serde_json::to_vec_pretty(&doc)
            .map_err(|err| std::io::Error::other(err.to_string()))?;
        let slot_slug = format!("{:?}", doc.slot).to_lowercase();
        builder.add_file(format!("ui/slots/{slot_slug}.json"), doc_bytes);
    }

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
    copy_prebuilt_player_if_present(output_dir, &project.name);

    Ok(pak_path)
}

fn collect_asset_uris(blocks: &[StoryBlock], out: &mut BTreeSet<String>) {
    for block in blocks {
        match block {
            StoryBlock::Dialogue {
                voice_uri: Some(uri),
                ..
            } => {
                if !uri.is_empty() {
                    out.insert(uri.clone());
                }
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
            StoryBlock::CharacterStage { portrait_uri, .. } => {
                if !portrait_uri.is_empty() {
                    out.insert(portrait_uri.clone());
                }
            }
            StoryBlock::Sound { audio_uri, .. } => {
                if !audio_uri.is_empty() {
                    out.insert(audio_uri.clone());
                }
            }
            StoryBlock::Video { video_uri, .. } => {
                if !video_uri.is_empty() {
                    out.insert(video_uri.clone());
                }
            }
            StoryBlock::If {
                then_blocks,
                else_blocks,
                ..
            } => {
                collect_asset_uris(then_blocks, out);
                collect_asset_uris(else_blocks, out);
            }
            StoryBlock::PerformanceSegment { keyframes, .. } => {
                for kf in keyframes {
                    collect_asset_uris(std::slice::from_ref(&kf.action), out);
                }
            }
            StoryBlock::Dialogue { .. }
            | StoryBlock::Narration { .. }
            | StoryBlock::FloatingText { .. }
            | StoryBlock::SwitchDialogueStyle { .. }
            | StoryBlock::Comment { .. }
            | StoryBlock::DestroyScene { .. }
            | StoryBlock::RemoveCharacter { .. }
            | StoryBlock::AnimateSprite { .. }
            | StoryBlock::PortraitStyleRule { .. }
            | StoryBlock::Camera { .. }
            | StoryBlock::ResetCamera { .. }
            | StoryBlock::Curtain { .. }
            | StoryBlock::Particle { .. }
            | StoryBlock::StopSound { .. }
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
