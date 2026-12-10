#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! 极轻量跨平台独立桌面游戏播放器壳（`< 10 MB`，彻底取代 180 MB+ 的 Electron 游戏壳）。
//!
//! 设计要点：
//! 1. 支持 `--pak <game.avgpak>` 流式挂载加密包（绝不在玩家磁盘解压明文资产）与 `--project <dir>` 开发期直连目录预览。
//! 2. 通过安全窗口句柄将原生窗口绑定至 `avg-stage::StageGpuRenderer`（Windows DirectX 12 / macOS Metal），全程零 `unsafe`。
//! 3. 内置受控 256 MB 显存纹理池按需流式解码贴图、跨平台 `DesktopAudioPlayer` 实时混音播放 BGM，以及左键/空格/滚轮回退/F5-F9 存读档交互闭环。

use avg_audio::DesktopAudioPlayer;
use avg_schema::{Project, SaveSlot, parse_project_json};
use avg_stage::{StageGpuRenderer, compute_choice_button_rects};
use avg_vfs::{AvgpakArchive, standalone_release_master_key};
use avg_vm::{StoryVm, VmStepOutcome};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowAttributes, WindowId};

const QUICK_SAVE_SLOT_INDEX: u32 = 1;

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
    media: MediaSource,
    audio: DesktopAudioPlayer,
    last_audio_cue_seq: u64,
    failed_media_uris: HashSet<String>,
    save_dir: PathBuf,
    cursor_pos: [f32; 2],
    window: Option<Arc<Window>>,
    renderer: Option<StageGpuRenderer>,
}

impl DesktopPlayerApp {
    fn new(project: Project, media: MediaSource, save_dir: PathBuf) -> Self {
        let shared = Arc::new(project);
        let mut vm = StoryVm::new(Arc::clone(&shared));
        let _ = vm.step();

        let mut app = Self {
            project: shared,
            vm,
            media,
            audio: DesktopAudioPlayer::open_or_silent(),
            last_audio_cue_seq: 0,
            failed_media_uris: HashSet::new(),
            save_dir,
            cursor_pos: [0.0, 0.0],
            window: None,
            renderer: None,
        };
        app.sync_audio_state();
        app
    }

    fn advance_story_or_restart(&mut self) {
        let outcome = self.vm.step();
        if matches!(outcome, VmStepOutcome::Finished) {
            self.vm = StoryVm::new(Arc::clone(&self.project));
            let _ = self.vm.step();
        }
        self.sync_stage_media();
        self.request_redraw();
    }

    fn hit_test_choice_at(&self, x: f32, y: f32) -> Option<usize> {
        let choices = &self.vm.stage().active_choices;
        if choices.is_empty() {
            return None;
        }
        let size = self.window.as_ref()?.inner_size();
        let rects =
            compute_choice_button_rects(choices.len(), size.width as f32, size.height as f32);
        rects.iter().enumerate().find_map(|(idx, r)| {
            let inside = x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3];
            if inside && choices[idx].enabled {
                Some(idx)
            } else {
                None
            }
        })
    }

    fn request_redraw(&self) {
        if let Some(win) = &self.window {
            win.request_redraw();
        }
    }

    /// 同步当前舞台所需背景/视差/立绘纹理至 GPU 256 MB 显存池，并同步 BGM 播放状态。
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
                // 当环境粒子（萤火虫/飘雪/樱花）开启时维持连续帧动画刷新
                if self.vm.stage().active_particles.is_some() {
                    self.request_redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_pos = [position.x as f32, position.y as f32];
                if !self.vm.stage().active_choices.is_empty() {
                    let hovered = self.hit_test_choice_at(self.cursor_pos[0], self.cursor_pos[1]);
                    if self.vm.stage().hovered_choice != hovered {
                        self.vm.stage_mut().hovered_choice = hovered;
                        self.request_redraw();
                    }
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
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
                let scrolled_up = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y > 0.0,
                    MouseScrollDelta::PixelDelta(pos) => pos.y > 0.0,
                };
                if scrolled_up && self.vm.rollback_steps(1) > 0 {
                    self.sync_stage_media();
                    self.request_redraw();
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                handle_key_press(self, event_loop, code);
            }
            _ => {}
        }
    }
}

fn handle_key_press(app: &mut DesktopPlayerApp, event_loop: &ActiveEventLoop, code: KeyCode) {
    match code {
        KeyCode::Escape => event_loop.exit(),
        KeyCode::Space | KeyCode::Enter if app.vm.stage().active_choices.is_empty() => {
            app.advance_story_or_restart();
        }
        KeyCode::Backspace => rollback_once(app),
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
        app.sync_stage_media();
        app.request_redraw();
    }
}

fn choose_option(app: &mut DesktopPlayerApp, idx: usize) {
    if app.vm.choose_branch(idx).is_ok() {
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
