#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! 极轻量跨平台独立桌面游戏播放器壳（`< 10 MB`，彻底取代 180 MB+ 的 Electron 游戏壳）。
//!
//! 内置商业 Galgame 运行时全套功能：
//! 1. `--pak <game.avgpak>` 加密包零落盘流式挂载与 `--project <dir>` 开发期直连预览。
//! 2. 底部扁平毛玻璃 HUD 工具栏：自动播放（`A`）、快进已读/按住 `Ctrl` 强制快进（`S`/`Ctrl`）、暂停（`P`）、
//!    隐藏对话框欣赏 CG（`H`/右键）、柚子社同款剧情进度树时空跳转（`F`）、快存/快读（`F5`/`F9`）与滚轮 `Rollback`。
//! 3. 自动将已读台词与进度树解锁节点持久化至 `saves/global_progress.json`。

use avg_audio::DesktopAudioPlayer;
use avg_i18n::I18nCatalog;
use avg_schema::{FragmentId, Project, SaveSlot, parse_project_json};
use avg_stage::{
    BacklogOverlay, PlayerHudOverlay, ProgressTreeOverlay, SettingsOverlay, StageGpuRenderer,
    compute_choice_button_rects, compute_hud_button_rects, compute_progress_tree_node_rects,
    compute_settings_button_rects,
};
use avg_vfs::{AvgpakArchive, standalone_release_master_key};
use avg_vm::{GlobalPlayProgress, StoryVm, VmStepOutcome};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowAttributes, WindowId};

const QUICK_SAVE_SLOT_INDEX: u32 = 1;
const SKIP_ADVANCE_INTERVAL: Duration = Duration::from_millis(75);

/// 持久化到 `saves/player_settings.json` 的玩家本地偏好设置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct PlayerSettings {
    master_volume: f32,
    bgm_volume: f32,
    sfx_volume: f32,
    auto_interval_ms: u64,
    locale: String,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            master_volume: 0.85,
            bgm_volume: 0.70,
            sfx_volume: 0.95,
            auto_interval_ms: 2200,
            locale: "zh-CN".to_owned(),
        }
    }
}

enum MediaSource {
    Pak(AvgpakArchive),
    Directory(PathBuf),
    None,
}

impl MediaSource {
    fn read_asset(&self, uri: &str) -> Option<Vec<u8>> {
        let normalized = uri.trim_start_matches('/').replace('\\', "/");
        match self {
            Self::Pak(archive) => archive.read_file(&normalized).ok(),
            Self::Directory(root) => fs::read(root.join(&normalized)).ok(),
            Self::None => None,
        }
    }
}

struct DesktopPlayerApp {
    project: Arc<Project>,
    vm: StoryVm,
    i18n: I18nCatalog,
    media: MediaSource,
    audio: DesktopAudioPlayer,
    last_audio_cue_seq: u64,
    failed_media_uris: HashSet<String>,
    save_dir: PathBuf,
    cursor_pos: [f32; 2],
    auto_play: bool,
    skip_read: bool,
    ctrl_force_skip: bool,
    paused: bool,
    progress_tree_open: bool,
    backlog_open: bool,
    backlog_scroll: usize,
    settings_open: bool,
    settings: PlayerSettings,
    last_auto_tick: Instant,
    window: Option<Arc<Window>>,
    renderer: Option<StageGpuRenderer>,
}

impl DesktopPlayerApp {
    fn new(project: Project, media: MediaSource, save_dir: PathBuf) -> Self {
        let shared = Arc::new(project);
        let mut vm = StoryVm::new(Arc::clone(&shared));
        let progress_path = save_dir.join("global_progress.json");
        if let Ok(raw) = fs::read_to_string(&progress_path)
            && let Ok(progress) = serde_json::from_str::<GlobalPlayProgress>(&raw)
        {
            vm.merge_global_progress(progress);
        }
        let _ = vm.step();

        let settings: PlayerSettings = fs::read_to_string(save_dir.join("player_settings.json"))
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        let mut i18n = I18nCatalog::new();
        let _ = i18n.set_locale(&settings.locale);
        let audio = DesktopAudioPlayer::open_or_silent();
        audio.set_volumes(
            settings.master_volume,
            settings.bgm_volume,
            settings.sfx_volume,
            settings.sfx_volume,
        );

        let mut app = Self {
            project: shared,
            vm,
            i18n,
            media,
            audio,
            last_audio_cue_seq: 0,
            failed_media_uris: HashSet::new(),
            save_dir,
            cursor_pos: [0.0, 0.0],
            auto_play: false,
            skip_read: false,
            ctrl_force_skip: false,
            paused: false,
            progress_tree_open: false,
            backlog_open: false,
            backlog_scroll: 0,
            settings_open: false,
            settings,
            last_auto_tick: Instant::now(),
            window: None,
            renderer: None,
        };
        app.refresh_overlay_state();
        app.sync_audio_state();
        app.save_global_progress();
        app
    }

    fn save_player_settings(&self) {
        if fs::create_dir_all(&self.save_dir).is_err() {
            return;
        }
        if let Ok(raw) = serde_json::to_vec_pretty(&self.settings) {
            let _ = fs::write(self.save_dir.join("player_settings.json"), raw);
        }
    }

    fn save_global_progress(&self) {
        if fs::create_dir_all(&self.save_dir).is_err() {
            return;
        }
        if let Ok(raw) = serde_json::to_vec_pretty(&self.vm.global_progress()) {
            let _ = fs::write(self.save_dir.join("global_progress.json"), raw);
        }
    }

    fn refresh_overlay_state(&mut self) {
        let labels = vec![
            self.i18n.t("hud.auto"),
            self.i18n.t("hud.skip"),
            self.i18n.t("hud.pause"),
            self.i18n.t("hud.hide"),
            self.i18n.t("hud.history"),
            self.i18n.t("hud.tree"),
            self.i18n.t("hud.qsave"),
            self.i18n.t("hud.qload"),
            self.i18n.t("hud.settings"),
        ];
        let paused_banner = self.i18n.t("hud.paused_badge");
        let prev_hud_hover = self
            .vm
            .stage()
            .hud_overlay
            .as_ref()
            .and_then(|h| h.hovered_button);
        self.vm.stage_mut().hud_overlay = Some(PlayerHudOverlay {
            auto_active: self.auto_play,
            skip_active: self.skip_read || self.ctrl_force_skip,
            paused: self.paused,
            hovered_button: prev_hud_hover,
            labels,
            paused_banner,
        });

        if self.progress_tree_open {
            let locked = self.i18n.t("hud.tree_locked");
            let nodes = self.vm.build_progress_tree_nodes(&locked);
            let prev_tree_hover = self
                .vm
                .stage()
                .progress_tree_overlay
                .as_ref()
                .and_then(|t| t.hovered_node);
            self.vm.stage_mut().progress_tree_overlay = Some(ProgressTreeOverlay {
                title: self.i18n.t("hud.tree_title"),
                nodes,
                hovered_node: prev_tree_hover,
            });
        } else {
            self.vm.stage_mut().progress_tree_overlay = None;
        }

        if self.backlog_open {
            let entries: Vec<_> = self.vm.dialogue_history().iter().cloned().collect();
            let max_scroll = entries.len().saturating_sub(1);
            self.backlog_scroll = self.backlog_scroll.min(max_scroll);
            self.vm.stage_mut().backlog_overlay = Some(BacklogOverlay {
                title: self.i18n.t("hud.history_title"),
                empty_hint: self.i18n.t("hud.history_empty"),
                entries,
                scroll_offset: self.backlog_scroll,
            });
        } else {
            self.vm.stage_mut().backlog_overlay = None;
        }

        if self.settings_open {
            let prev_hover = self
                .vm
                .stage()
                .settings_overlay
                .as_ref()
                .and_then(|s| s.hovered_button);
            self.vm.stage_mut().settings_overlay = Some(SettingsOverlay {
                title: self.i18n.t("settings.title"),
                value_rows: vec![
                    (
                        self.i18n.t("settings.master_vol"),
                        format!("{}%", (self.settings.master_volume * 100.0).round() as u32),
                    ),
                    (
                        self.i18n.t("settings.bgm_vol"),
                        format!("{}%", (self.settings.bgm_volume * 100.0).round() as u32),
                    ),
                    (
                        self.i18n.t("settings.sfx_vol"),
                        format!("{}%", (self.settings.sfx_volume * 100.0).round() as u32),
                    ),
                    (
                        self.i18n.t("settings.auto_speed"),
                        format!("{:.1}s", (self.settings.auto_interval_ms as f32) / 1000.0),
                    ),
                ],
                language_label: self.i18n.t("settings.language"),
                language_button: self.i18n.t("settings.lang_toggle"),
                resume_button: self.i18n.t("settings.resume"),
                restart_button: self.i18n.t("settings.restart"),
                quit_button: self.i18n.t("settings.quit"),
                hovered_button: prev_hover,
            });
        } else {
            self.vm.stage_mut().settings_overlay = None;
        }
    }

    fn toggle_auto_play(&mut self) {
        self.auto_play = !self.auto_play;
        if self.auto_play {
            self.skip_read = false;
            self.paused = false;
            self.vm.set_performance_paused(false);
            self.last_auto_tick = Instant::now();
        }
        self.refresh_overlay_state();
        self.request_redraw();
    }

    fn toggle_skip_read(&mut self) {
        self.skip_read = !self.skip_read;
        if self.skip_read {
            self.auto_play = false;
            self.paused = false;
            self.vm.set_performance_paused(false);
            self.last_auto_tick = Instant::now();
        }
        self.refresh_overlay_state();
        self.request_redraw();
    }

    fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        if self.paused {
            self.auto_play = false;
            self.skip_read = false;
        }
        self.vm.set_performance_paused(self.paused);
        self.refresh_overlay_state();
        self.request_redraw();
    }

    fn toggle_hide_ui(&mut self) {
        let next = !self.vm.stage().ui_hidden;
        self.vm.stage_mut().ui_hidden = next;
        self.request_redraw();
    }

    fn toggle_progress_tree(&mut self) {
        self.progress_tree_open = !self.progress_tree_open;
        if self.progress_tree_open {
            self.backlog_open = false;
            self.auto_play = false;
            self.skip_read = false;
            self.vm.stage_mut().ui_hidden = false;
        }
        self.refresh_overlay_state();
        self.request_redraw();
    }

    fn toggle_backlog(&mut self) {
        self.backlog_open = !self.backlog_open;
        if self.backlog_open {
            self.progress_tree_open = false;
            self.settings_open = false;
            self.backlog_scroll = 0;
            self.auto_play = false;
            self.skip_read = false;
            self.vm.stage_mut().ui_hidden = false;
        }
        self.refresh_overlay_state();
        self.request_redraw();
    }

    fn toggle_settings(&mut self) {
        self.settings_open = !self.settings_open;
        if self.settings_open {
            self.progress_tree_open = false;
            self.backlog_open = false;
            self.auto_play = false;
            self.skip_read = false;
            self.vm.stage_mut().ui_hidden = false;
            self.vm.set_performance_paused(true);
        } else {
            self.vm.set_performance_paused(self.paused);
        }
        self.refresh_overlay_state();
        self.request_redraw();
    }

    fn restart_story(&mut self) {
        let progress = self.vm.global_progress();
        self.vm = StoryVm::new(Arc::clone(&self.project));
        self.vm.merge_global_progress(progress);
        let _ = self.vm.step();
        self.settings_open = false;
        self.progress_tree_open = false;
        self.backlog_open = false;
        self.auto_play = false;
        self.skip_read = false;
        self.paused = false;
        self.save_global_progress();
        self.refresh_overlay_state();
        self.sync_stage_media();
        self.request_redraw();
    }

    fn hit_test_settings_button_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.settings_open {
            return None;
        }
        let size = self.window.as_ref()?.inner_size();
        let rects = compute_settings_button_rects(size.width as f32, size.height as f32);
        rects.iter().enumerate().find_map(|(idx, r)| {
            (x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]).then_some(idx)
        })
    }

    fn handle_settings_button(&mut self, idx: usize, event_loop: &ActiveEventLoop) {
        match idx {
            0 => self.settings.master_volume = (self.settings.master_volume - 0.1).clamp(0.0, 1.0),
            1 => self.settings.master_volume = (self.settings.master_volume + 0.1).clamp(0.0, 1.0),
            2 => self.settings.bgm_volume = (self.settings.bgm_volume - 0.1).clamp(0.0, 1.0),
            3 => self.settings.bgm_volume = (self.settings.bgm_volume + 0.1).clamp(0.0, 1.0),
            4 => self.settings.sfx_volume = (self.settings.sfx_volume - 0.1).clamp(0.0, 1.0),
            5 => self.settings.sfx_volume = (self.settings.sfx_volume + 0.1).clamp(0.0, 1.0),
            6 => {
                self.settings.auto_interval_ms =
                    self.settings.auto_interval_ms.saturating_sub(200).max(800);
            }
            7 => {
                self.settings.auto_interval_ms = (self.settings.auto_interval_ms + 200).min(5000);
            }
            8 => {
                let next = if self.settings.locale == "zh-CN" {
                    "en-US"
                } else {
                    "zh-CN"
                };
                self.settings.locale = next.to_owned();
                let _ = self.i18n.set_locale(next);
            }
            9 => {
                self.toggle_settings();
                return;
            }
            10 => {
                self.restart_story();
                return;
            }
            11 => {
                self.save_player_settings();
                self.save_global_progress();
                event_loop.exit();
                return;
            }
            _ => return,
        }

        self.audio.set_volumes(
            self.settings.master_volume,
            self.settings.bgm_volume,
            self.settings.sfx_volume,
            self.settings.sfx_volume,
        );
        self.save_player_settings();
        self.refresh_overlay_state();
        self.request_redraw();
    }

    fn advance_story_or_restart(&mut self) {
        if self.paused {
            return;
        }
        let outcome = self.vm.step();
        if matches!(outcome, VmStepOutcome::WaitingForChoice { .. }) {
            self.auto_play = false;
            self.skip_read = false;
        } else if matches!(outcome, VmStepOutcome::Finished) {
            let progress = self.vm.global_progress();
            self.vm = StoryVm::new(Arc::clone(&self.project));
            self.vm.merge_global_progress(progress);
            let _ = self.vm.step();
            self.auto_play = false;
            self.skip_read = false;
        }
        self.save_global_progress();
        self.refresh_overlay_state();
        self.sync_stage_media();
        self.request_redraw();
    }

    fn hit_test_hud_at(&self, x: f32, y: f32) -> Option<usize> {
        if self.vm.stage().ui_hidden || self.progress_tree_open {
            return None;
        }
        let hud = self.vm.stage().hud_overlay.as_ref()?;
        let size = self.window.as_ref()?.inner_size();
        let rects =
            compute_hud_button_rects(hud.labels.len(), size.width as f32, size.height as f32);
        rects.iter().enumerate().find_map(|(idx, r)| {
            (x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]).then_some(idx)
        })
    }

    fn hit_test_tree_node_at(&self, x: f32, y: f32) -> Option<usize> {
        let tree = self.vm.stage().progress_tree_overlay.as_ref()?;
        let size = self.window.as_ref()?.inner_size();
        let rects =
            compute_progress_tree_node_rects(&tree.nodes, size.width as f32, size.height as f32);
        rects.iter().enumerate().find_map(|(idx, r)| {
            let inside = x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3];
            (inside && tree.nodes[idx].visited).then_some(idx)
        })
    }

    fn hit_test_choice_at(&self, x: f32, y: f32) -> Option<usize> {
        let choices = &self.vm.stage().active_choices;
        if choices.is_empty() || self.vm.stage().ui_hidden || self.progress_tree_open {
            return None;
        }
        let size = self.window.as_ref()?.inner_size();
        let rects =
            compute_choice_button_rects(choices.len(), size.width as f32, size.height as f32);
        rects.iter().enumerate().find_map(|(idx, r)| {
            let inside = x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3];
            (inside && choices[idx].enabled).then_some(idx)
        })
    }

    fn trigger_hud_action(&mut self, idx: usize) {
        match idx {
            0 => self.toggle_auto_play(),
            1 => self.toggle_skip_read(),
            2 => self.toggle_pause(),
            3 => self.toggle_hide_ui(),
            4 => self.toggle_backlog(),
            5 => self.toggle_progress_tree(),
            6 => self.quick_save(),
            7 => self.quick_load(),
            8 => self.toggle_settings(),
            _ => {}
        }
    }

    fn request_redraw(&self) {
        if let Some(win) = &self.window {
            win.request_redraw();
        }
    }

    /// 同步当前舞台所需背景/视差/立绘纹理至 GPU 256 MB 显存池，并同步三轨音频状态。
    fn sync_stage_media(&mut self) {
        self.sync_audio_state();

        let Some(gpu) = &mut self.renderer else {
            return;
        };
        let stage = self.vm.stage();

        if let Some(bg_uri) = stage.background_uri.as_deref() {
            ensure_texture_loaded(gpu, &self.media, &mut self.failed_media_uris, bg_uri);
        }
        for layer in &stage.parallax_layers {
            ensure_texture_loaded(
                gpu,
                &self.media,
                &mut self.failed_media_uris,
                &layer.image_uri,
            );
        }
        for portrait in &stage.portraits {
            ensure_texture_loaded(
                gpu,
                &self.media,
                &mut self.failed_media_uris,
                &portrait.portrait_uri,
            );
        }
    }

    fn sync_audio_state(&mut self) {
        let stage = self.vm.stage();
        let bgm_uri = stage.active_bgm_uri.as_deref();
        let cue_seq = stage.audio_cue_seq;
        let sfx_uri = stage.pending_sfx_uri.as_deref();
        let voice_uri = stage.pending_voice_uri.as_deref();

        match bgm_uri {
            Some(uri) => {
                if self.audio.active_bgm_uri().as_deref() != Some(uri)
                    && !self.failed_media_uris.contains(uri)
                {
                    if let Some(bytes) = self.media.read_asset(uri) {
                        if self.audio.play_bgm_bytes(uri, &bytes, None).is_err() {
                            self.failed_media_uris.insert(uri.to_owned());
                        }
                    } else {
                        self.failed_media_uris.insert(uri.to_owned());
                    }
                }
            }
            None => self.audio.stop_bgm(),
        }

        if cue_seq != self.last_audio_cue_seq {
            self.last_audio_cue_seq = cue_seq;
            if let Some(uri) = sfx_uri
                && !self.failed_media_uris.contains(uri)
                && let Some(bytes) = self.media.read_asset(uri)
            {
                let _ = self.audio.play_sfx_bytes(&bytes);
            }
            if let Some(uri) = voice_uri
                && !self.failed_media_uris.contains(uri)
                && let Some(bytes) = self.media.read_asset(uri)
            {
                let _ = self.audio.play_voice_bytes(&bytes);
            }
        }
    }

    fn quick_save(&self) {
        if fs::create_dir_all(&self.save_dir).is_err() {
            return;
        }
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let slot = self.vm.capture_save_slot(QUICK_SAVE_SLOT_INDEX, now_ms);
        if let Ok(raw) = serde_json::to_vec_pretty(&slot) {
            let _ = fs::write(self.save_file_path(), raw);
        }
    }

    fn quick_load(&mut self) {
        let Ok(raw) = fs::read_to_string(self.save_file_path()) else {
            return;
        };
        let Ok(slot) = serde_json::from_str::<SaveSlot>(&raw) else {
            return;
        };
        if self.vm.restore_save_slot(&slot).is_ok() {
            self.progress_tree_open = false;
            self.refresh_overlay_state();
            self.sync_stage_media();
            self.request_redraw();
        }
    }

    fn save_file_path(&self) -> PathBuf {
        self.save_dir.join("quick_slot_1.json")
    }
}

fn ensure_texture_loaded(
    gpu: &mut StageGpuRenderer,
    media: &MediaSource,
    failed: &mut HashSet<String>,
    uri: &str,
) {
    if uri.is_empty() || gpu.has_cached_texture(uri) || failed.contains(uri) {
        return;
    }
    let Some(bytes) = media.read_asset(uri) else {
        failed.insert(uri.to_owned());
        return;
    };
    if gpu.upload_image_bytes(uri, &bytes).is_err() {
        failed.insert(uri.to_owned());
    }
}

impl ApplicationHandler for DesktopPlayerApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let attrs = WindowAttributes::default()
            .with_title(self.project.name.clone())
            .with_inner_size(LogicalSize::new(
                f64::from(self.project.resolution.width.min(1600)),
                f64::from(self.project.resolution.height.min(900)),
            ));

        let Ok(win) = event_loop.create_window(attrs) else {
            event_loop.exit();
            return;
        };
        let shared_win = Arc::new(win);
        let physical = shared_win.inner_size();

        if let Ok(gpu) = StageGpuRenderer::attach_window(
            Arc::clone(&shared_win),
            physical.width,
            physical.height,
        ) {
            self.renderer = Some(gpu);
            self.sync_stage_media();
        }
        shared_win.request_redraw();
        self.window = Some(shared_win);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.paused
            || self.progress_tree_open
            || self.backlog_open
            || self.settings_open
            || !self.vm.stage().active_choices.is_empty()
        {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }

        let want_skip = self.ctrl_force_skip || (self.skip_read && self.vm.is_next_block_read());
        if self.skip_read && !self.ctrl_force_skip && !self.vm.is_next_block_read() {
            self.skip_read = false;
            self.refresh_overlay_state();
            self.request_redraw();
        }

        let auto_interval = Duration::from_millis(self.settings.auto_interval_ms);
        if want_skip {
            let now = Instant::now();
            if now.duration_since(self.last_auto_tick) >= SKIP_ADVANCE_INTERVAL {
                self.last_auto_tick = now;
                self.advance_story_or_restart();
            }
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                self.last_auto_tick + SKIP_ADVANCE_INTERVAL,
            ));
        } else if self.auto_play {
            let now = Instant::now();
            if now.duration_since(self.last_auto_tick) >= auto_interval {
                self.last_auto_tick = now;
                self.advance_story_or_restart();
            }
            event_loop
                .set_control_flow(ControlFlow::WaitUntil(self.last_auto_tick + auto_interval));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(new_size) => {
                if let Some(gpu) = &mut self.renderer {
                    gpu.resize(new_size.width, new_size.height);
                }
                self.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                self.sync_stage_media();
                if let Some(gpu) = &mut self.renderer {
                    let _ = gpu.render_surface_frame(self.vm.stage());
                }
                if self.vm.stage().active_particles.is_some() && !self.paused {
                    self.request_redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_pos = [position.x as f32, position.y as f32];
                let mut dirty = false;

                if self.settings_open {
                    let hovered =
                        self.hit_test_settings_button_at(self.cursor_pos[0], self.cursor_pos[1]);
                    if let Some(settings) = &mut self.vm.stage_mut().settings_overlay
                        && settings.hovered_button != hovered
                    {
                        settings.hovered_button = hovered;
                        dirty = true;
                    }
                } else if self.progress_tree_open {
                    let hovered =
                        self.hit_test_tree_node_at(self.cursor_pos[0], self.cursor_pos[1]);
                    if let Some(tree) = &mut self.vm.stage_mut().progress_tree_overlay
                        && tree.hovered_node != hovered
                    {
                        tree.hovered_node = hovered;
                        dirty = true;
                    }
                } else {
                    let hud_hover = self.hit_test_hud_at(self.cursor_pos[0], self.cursor_pos[1]);
                    if let Some(hud) = &mut self.vm.stage_mut().hud_overlay
                        && hud.hovered_button != hud_hover
                    {
                        hud.hovered_button = hud_hover;
                        dirty = true;
                    }
                    if !self.vm.stage().active_choices.is_empty() {
                        let hovered =
                            self.hit_test_choice_at(self.cursor_pos[0], self.cursor_pos[1]);
                        if self.vm.stage().hovered_choice != hovered {
                            self.vm.stage_mut().hovered_choice = hovered;
                            dirty = true;
                        }
                    }
                }
                if dirty {
                    self.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                if self.settings_open {
                    self.toggle_settings();
                } else if self.backlog_open {
                    self.toggle_backlog();
                } else if self.progress_tree_open {
                    self.toggle_progress_tree();
                } else {
                    self.toggle_hide_ui();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                if self.settings_open {
                    if let Some(btn_idx) =
                        self.hit_test_settings_button_at(self.cursor_pos[0], self.cursor_pos[1])
                    {
                        self.handle_settings_button(btn_idx, event_loop);
                    }
                    return;
                }
                if self.backlog_open {
                    self.toggle_backlog();
                    return;
                }
                if self.vm.stage().ui_hidden {
                    self.toggle_hide_ui();
                    return;
                }
                if self.progress_tree_open {
                    if let Some(node_idx) =
                        self.hit_test_tree_node_at(self.cursor_pos[0], self.cursor_pos[1])
                        && let Some(frag_id) = self
                            .vm
                            .stage()
                            .progress_tree_overlay
                            .as_ref()
                            .and_then(|t| t.nodes.get(node_idx))
                            .map(|n| FragmentId(n.fragment_id.clone()))
                        && self.vm.jump_to_visited_fragment(&frag_id).is_ok()
                    {
                        self.progress_tree_open = false;
                        self.save_global_progress();
                        self.refresh_overlay_state();
                        self.sync_stage_media();
                        self.request_redraw();
                    }
                    return;
                }
                if let Some(hud_idx) = self.hit_test_hud_at(self.cursor_pos[0], self.cursor_pos[1])
                {
                    self.trigger_hud_action(hud_idx);
                    return;
                }
                if self.paused {
                    self.toggle_pause();
                    return;
                }
                if !self.vm.stage().active_choices.is_empty() {
                    if let Some(choice_idx) =
                        self.hit_test_choice_at(self.cursor_pos[0], self.cursor_pos[1])
                    {
                        choose_option(self, choice_idx);
                    }
                } else {
                    self.advance_story_or_restart();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let delta_y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(pos) => pos.y as f32,
                };
                if self.backlog_open {
                    if delta_y > 0.0 {
                        self.backlog_scroll = self.backlog_scroll.saturating_add(1);
                    } else if delta_y < 0.0 {
                        self.backlog_scroll = self.backlog_scroll.saturating_sub(1);
                    }
                    self.refresh_overlay_state();
                    self.request_redraw();
                } else if delta_y > 0.0 && !self.progress_tree_open {
                    rollback_once(self);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                if matches!(code, KeyCode::ControlLeft | KeyCode::ControlRight) {
                    self.ctrl_force_skip = event.state == ElementState::Pressed;
                    self.refresh_overlay_state();
                    self.request_redraw();
                    return;
                }
                if event.state == ElementState::Pressed {
                    handle_key_press(self, event_loop, code);
                }
            }
            _ => {}
        }
    }
}

fn handle_key_press(app: &mut DesktopPlayerApp, _event_loop: &ActiveEventLoop, code: KeyCode) {
    match code {
        KeyCode::Escape => {
            if app.settings_open {
                app.toggle_settings();
            } else if app.backlog_open {
                app.toggle_backlog();
            } else if app.progress_tree_open {
                app.toggle_progress_tree();
            } else {
                app.toggle_settings();
            }
        }
        KeyCode::KeyO => app.toggle_settings(),
        KeyCode::KeyA if !app.settings_open => app.toggle_auto_play(),
        KeyCode::KeyS if !app.settings_open => app.toggle_skip_read(),
        KeyCode::KeyP if !app.settings_open => app.toggle_pause(),
        KeyCode::KeyH if !app.settings_open => app.toggle_hide_ui(),
        KeyCode::KeyL if !app.settings_open => app.toggle_backlog(),
        KeyCode::KeyF if !app.settings_open => app.toggle_progress_tree(),
        KeyCode::Space | KeyCode::Enter
            if !app.settings_open
                && !app.backlog_open
                && !app.progress_tree_open
                && app.vm.stage().active_choices.is_empty() =>
        {
            if app.vm.stage().ui_hidden {
                app.toggle_hide_ui();
            } else {
                app.advance_story_or_restart();
            }
        }
        KeyCode::Backspace if !app.progress_tree_open => rollback_once(app),
        KeyCode::F5 => app.quick_save(),
        KeyCode::F9 => app.quick_load(),
        KeyCode::Digit1 => choose_option(app, 0),
        KeyCode::Digit2 => choose_option(app, 1),
        KeyCode::Digit3 => choose_option(app, 2),
        KeyCode::Digit4 => choose_option(app, 3),
        KeyCode::Digit5 => choose_option(app, 4),
        KeyCode::Digit6 => choose_option(app, 5),
        KeyCode::Digit7 => choose_option(app, 6),
        KeyCode::Digit8 => choose_option(app, 7),
        KeyCode::Digit9 => choose_option(app, 8),
        _ => {}
    }
}

fn rollback_once(app: &mut DesktopPlayerApp) {
    if app.vm.rollback_steps(1) > 0 {
        app.auto_play = false;
        app.skip_read = false;
        app.refresh_overlay_state();
        app.sync_stage_media();
        app.request_redraw();
    }
}

fn choose_option(app: &mut DesktopPlayerApp, idx: usize) {
    if !app.progress_tree_open && app.vm.choose_branch(idx).is_ok() {
        app.save_global_progress();
        app.refresh_overlay_state();
        app.sync_stage_media();
        app.request_redraw();
    }
}

enum LaunchTarget {
    Pak(PathBuf),
    ProjectDir(PathBuf),
}

fn resolve_launch_target() -> LaunchTarget {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--project"
            && let Some(val) = args.next()
        {
            return LaunchTarget::ProjectDir(PathBuf::from(val));
        }
        if arg == "--pak"
            && let Some(val) = args.next()
        {
            return LaunchTarget::Pak(PathBuf::from(val));
        }
    }

    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("game.avgpak");
        if sibling.is_file() {
            return LaunchTarget::Pak(sibling);
        }
    }

    LaunchTarget::Pak(PathBuf::from("game.avgpak"))
}

fn load_launch_target(target: &LaunchTarget) -> (Project, MediaSource, PathBuf) {
    match target {
        LaunchTarget::ProjectDir(dir) => {
            let project_file = dir.join("project.json");
            let save_dir = dir.join("saves");
            if let Ok(raw) = fs::read_to_string(&project_file)
                && let Ok(project) = parse_project_json(&raw)
            {
                return (project, MediaSource::Directory(dir.clone()), save_dir);
            }
            (
                Project::blank("standalone-fallback", "AVG Player"),
                MediaSource::None,
                save_dir,
            )
        }
        LaunchTarget::Pak(pak_path) => {
            let save_dir = pak_path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join("saves");
            if let Ok(archive) = AvgpakArchive::open(pak_path, &standalone_release_master_key())
                && let Ok(raw_bytes) = archive.read_file("project.json")
                && let Ok(raw_str) = std::str::from_utf8(&raw_bytes)
                && let Ok(project) = parse_project_json(raw_str)
            {
                return (project, MediaSource::Pak(archive), save_dir);
            }
            (
                Project::blank("standalone-fallback", "AVG Player"),
                MediaSource::None,
                save_dir,
            )
        }
    }
}

fn main() {
    let target = resolve_launch_target();
    let (project, media, save_dir) = load_launch_target(&target);

    let Ok(event_loop) = EventLoop::new() else {
        return;
    };
    let mut app = DesktopPlayerApp::new(project, media, save_dir);
    let _ = event_loop.run_app(&mut app);
}
