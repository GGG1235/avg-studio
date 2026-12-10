#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! 极轻量跨平台独立桌面游戏播放器壳（`< 10 MB`，彻底取代 180 MB+ 的 Electron 游戏壳）。
//!
//! 设计要点：
//! 1. 启动时直接流式挂载同目录或参数指定的加密 `game.avgpak`，绝不在玩家磁盘临时目录解压明文资产。
//! 2. 通过安全窗口句柄将原生窗口绑定至 `avg-stage::StageGpuRenderer`（Windows DirectX 12 / macOS Metal），全程零 `unsafe`。
//! 3. 内置完整交互闭环：左键/空格/回车推进、数字键 `1..=9` 选择分支、滚轮上滑/退格键 `Rollback` 回退、`F5/F9` 快速存读档。

use avg_schema::{Project, SaveSlot, parse_project_json};
use avg_stage::StageGpuRenderer;
use avg_vfs::{AvgpakArchive, standalone_release_master_key};
use avg_vm::StoryVm;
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

struct DesktopPlayerApp {
    project: Arc<Project>,
    vm: StoryVm,
    save_dir: PathBuf,
    window: Option<Arc<Window>>,
    renderer: Option<StageGpuRenderer>,
}

impl DesktopPlayerApp {
    fn new(project: Project, save_dir: PathBuf) -> Self {
        let shared = Arc::new(project);
        let mut vm = StoryVm::new(Arc::clone(&shared));
        let _ = vm.step();

        Self {
            project: shared,
            vm,
            save_dir,
            window: None,
            renderer: None,
        }
    }

    fn request_redraw(&self) {
        if let Some(win) = &self.window {
            win.request_redraw();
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
            self.request_redraw();
        }
    }

    fn save_file_path(&self) -> PathBuf {
        self.save_dir.join("quick_slot_1.json")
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
                if let Some(gpu) = &mut self.renderer {
                    let _ = gpu.render_surface_frame(self.vm.stage());
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let _ = self.vm.step();
                self.request_redraw();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scrolled_up = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y > 0.0,
                    MouseScrollDelta::PixelDelta(pos) => pos.y > 0.0,
                };
                if scrolled_up && self.vm.rollback_steps(1) > 0 {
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
        KeyCode::Space | KeyCode::Enter => {
            let _ = app.vm.step();
            app.request_redraw();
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
        app.request_redraw();
    }
}

fn choose_option(app: &mut DesktopPlayerApp, idx: usize) {
    if app.vm.choose_branch(idx).is_ok() {
        app.request_redraw();
    }
}

fn resolve_pak_path() -> PathBuf {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--pak"
            && let Some(val) = args.next()
        {
            return PathBuf::from(val);
        }
    }

    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("game.avgpak");
        if sibling.is_file() {
            return sibling;
        }
    }

    PathBuf::from("game.avgpak")
}

fn load_project_from_pak(pak_path: &Path) -> Result<Project, String> {
    let archive = AvgpakArchive::open(pak_path, &standalone_release_master_key())
        .map_err(|err| err.to_string())?;
    let raw_bytes = archive
        .read_file("project.json")
        .map_err(|err| err.to_string())?;
    let raw_str = std::str::from_utf8(&raw_bytes).map_err(|err| err.to_string())?;
    parse_project_json(raw_str).map_err(|err| err.to_string())
}

fn main() {
    let pak_path = resolve_pak_path();
    let project = load_project_from_pak(&pak_path)
        .unwrap_or_else(|_| Project::blank("standalone-fallback", "AVG Player"));

    let save_dir = pak_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("saves");

    let Ok(event_loop) = EventLoop::new() else {
        return;
    };
    let mut app = DesktopPlayerApp::new(project, save_dir);
    let _ = event_loop.run_app(&mut app);
}
