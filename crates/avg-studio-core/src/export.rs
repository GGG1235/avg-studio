//! 多平台离线交叉导出管线（Windows 独立桌面包、macOS `.app` Bundle 与 Web WASM 试玩版）。

use crate::commands::StudioError;
use crate::default_shell::build_default_shell_documents;
use avg_schema::{Project, StoryBlock};
use avg_vfs::{AvgpakBuilder, standalone_release_master_key};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// 离线交叉导出目标平台。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportTarget {
    #[default]
    WindowsDesktop,
    MacOsAppBundle,
    WebPlayableDemo,
}

/// 按指定目标平台打包加密 `game.avgpak`（含 11 槽位主题 UI 与本地素材）并生成对应平台发行外壳结构。
pub(crate) fn export_standalone_package(
    project: &Project,
    project_root: Option<&Path>,
    output_dir: &Path,
    target: ExportTarget,
) -> Result<PathBuf, StudioError> {
    fs::create_dir_all(output_dir)?;

    let mut builder = AvgpakBuilder::new();
    let project_bytes =
        serde_json::to_vec_pretty(project).map_err(|err| std::io::Error::other(err.to_string()))?;
    builder.add_file("project.json", project_bytes);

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

    let master_key = standalone_release_master_key();
    let safe_stem = sanitize_bundle_stem(&project.name);

    match target {
        ExportTarget::WindowsDesktop => {
            let pak_path = output_dir.join("game.avgpak");
            builder.write_to_file(&pak_path, &master_key)?;
            copy_prebuilt_player_if_present(output_dir, &safe_stem, true, project_root);
            write_steam_appid_if_enabled(output_dir, project)?;
            Ok(pak_path)
        }
        ExportTarget::MacOsAppBundle => {
            let app_dir = output_dir.join(format!("{safe_stem}.app"));
            let contents = app_dir.join("Contents");
            let macos_dir = contents.join("MacOS");
            let res_dir = contents.join("Resources");
            fs::create_dir_all(&macos_dir)?;
            fs::create_dir_all(&res_dir)?;

            let pak_path = res_dir.join("game.avgpak");
            builder.write_to_file(&pak_path, &master_key)?;
            copy_prebuilt_player_if_present(&macos_dir, &safe_stem, false, project_root);
            write_steam_appid_if_enabled(&macos_dir, project)?;

            let plist = format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key>
  <string>{safe_stem}</string>
  <key>CFBundleIdentifier</key>
  <string>com.avgstudio.game.{safe_stem}</string>
  <key>CFBundleName</key>
  <string>{}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>1.0.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
"#,
                project.name
            );
            fs::write(contents.join("Info.plist"), plist)?;
            Ok(pak_path)
        }
        ExportTarget::WebPlayableDemo => {
            let pak_path = output_dir.join("game.avgpak");
            builder.write_to_file(&pak_path, &master_key)?;

            // 将工程引用的所有图片/动图/音频素材复制到 Web 输出目录，保证双击 index.html 或静态托管均可直接播放
            if let Some(root) = project_root {
                let mut referenced_uris = BTreeSet::new();
                for chapter in &project.chapters {
                    for fragment in &chapter.fragments {
                        collect_asset_uris(&fragment.blocks, &mut referenced_uris);
                    }
                }
                for uri in referenced_uris {
                    let src = root.join(&uri);
                    if src.is_file() {
                        let dst = output_dir.join(&uri);
                        if let Some(parent) = dst.parent() {
                            fs::create_dir_all(parent)?;
                        }
                        let _ = fs::copy(&src, &dst);
                    }
                }
            }

            let web_manifest = serde_json::json!({
                "project_id": project.id,
                "name": project.name,
                "resolution": project.resolution,
                "pak": "game.avgpak",
                "renderer": "html5-canvas-avg"
            });
            fs::write(
                output_dir.join("manifest.json"),
                serde_json::to_string_pretty(&web_manifest)
                    .map_err(|err| std::io::Error::other(err.to_string()))?,
            )?;

            let embedded_json = serde_json::to_string(project)
                .map_err(|err| std::io::Error::other(err.to_string()))?
                .replace("</", "<\\/");
            let skin = &project.ui_skin;
            let html = include_str!("web_player_template.html")
                .replace("__AVG_TITLE__", &project.name)
                .replace("__AVG_ACCENT__", &skin.accent_hex)
                .replace("__AVG_DLG_BG__", &skin.dialogue_bg_hex)
                .replace("__AVG_DLG_TEXT__", &skin.text_hex)
                .replace("__AVG_RADIUS__", &format!("{:.0}", skin.corner_radius_px))
                .replace("__AVG_PROJECT_JSON__", &embedded_json);
            fs::write(output_dir.join("index.html"), html)?;
            Ok(pak_path)
        }
    }
}

fn write_steam_appid_if_enabled(dir: &Path, project: &Project) -> Result<(), StudioError> {
    if project.steam.enabled
        && let Some(app_id) = project.steam.app_id
        && app_id >= 1
    {
        fs::write(dir.join("steam_appid.txt"), app_id.to_string())?;
    }
    Ok(())
}

fn sanitize_bundle_stem(project_name: &str) -> String {
    let safe: String = project_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if safe.is_empty() {
        "AVGPlayer".to_owned()
    } else {
        safe
    }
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

fn copy_prebuilt_player_if_present(
    output_dir: &Path,
    safe_stem: &str,
    windows_target: bool,
    project_root: Option<&Path>,
) {
    let binary_name = if windows_target {
        "avg-player-desktop.exe"
    } else {
        "avg-player-desktop"
    };

    let mut search_candidates: Vec<PathBuf> = Vec::with_capacity(24);
    if let Ok(current_exe) = std::env::current_exe()
        && let Some(dir) = current_exe.parent()
    {
        search_candidates.push(dir.join(binary_name));
        for anc in dir.ancestors().take(8) {
            search_candidates.push(anc.join("target/release").join(binary_name));
            search_candidates.push(anc.join("target/debug").join(binary_name));
        }
    }
    if let Some(root) = project_root {
        for anc in root.ancestors().take(6) {
            search_candidates.push(anc.join("target/release").join(binary_name));
            search_candidates.push(anc.join("target/debug").join(binary_name));
        }
    }
    search_candidates.push(PathBuf::from("target/release").join(binary_name));
    search_candidates.push(PathBuf::from("target/debug").join(binary_name));

    let Some(source_bin) = search_candidates.into_iter().find(|p| p.is_file()) else {
        return;
    };

    let target_name = if windows_target {
        format!("{safe_stem}.exe")
    } else {
        safe_stem.to_owned()
    };
    let _ = fs::copy(source_bin, output_dir.join(target_name));
}
