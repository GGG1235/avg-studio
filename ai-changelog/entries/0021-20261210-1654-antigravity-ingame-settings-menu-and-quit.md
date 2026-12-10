# 0021 — 新增游戏内「设置与系统菜单」页（实时音量/自动速度/语言热切换/重开/退出游戏）

- **时间**：2026-12-10 16:54
- **AI Agent**：Antigravity
- **里程碑**：Phase 15

## 背景与问题
此前独立桌面播放器（`avg-player-desktop`）缺少游戏内设置页与体面的退出入口：玩家无法在游戏内调节音量、自动播放速度或切换界面语言，且关闭游戏只能直接点击窗口右上角叉号（或按 `Esc` 立即强退，容易误触丢失心流）。

## 核心变更
1. **实时混音增益接口 (`crates/avg-audio/src/playback.rs`)**
   - 为 `DesktopAudioPlayer` 新增 `set_volumes(&self, master, bgm, voice, sfx)`，实时更新底层的 `AudioMixer` 主音量、BGM 音量与语音/音效音量，调节即时生效。
2. **SDF 毛玻璃设置模态框渲染 (`crates/avg-stage/src/lib.rs`, `crates/avg-stage/src/renderer.rs`)**
   - 新增 `SettingsOverlay` 状态结构与 `compute_settings_button_rects(w, h)` 布局计算函数，返回 12 个精确命中矩形（4 组 `-`/`+` 调节按钮、1 个语言热切换按钮、3 个底部系统按钮：继续游戏 / 重新开始 / 退出游戏）。
   - 在 GPU 渲染管线新增 Section 10，使用 SDF 抗锯齿圆角毛玻璃卡片渲染模态遮罩、主面板、进度条、按钮悬停高亮，并全部通过 `push_sized_clipped_text` 严格框内裁剪，彻底避免超框。
3. **播放器交互、Esc 行为重塑与设置落盘 (`crates/avg-player-desktop/src/main.rs`, `crates/avg-player-desktop/Cargo.toml`)**
   - 底部 HUD 工具栏新增第 9 个按钮「设置」，并支持按 `O` 或 `Esc` 键打开/关闭设置页（不再按 `Esc` 直接强退窗口；右键也可平滑关闭设置页）。
   - 支持鼠标悬停高亮与左键点击：主音量、BGM 音量、语音/音效音量（0%–100%，步进 10%）、自动播放间隔（0.6s–4.5s，步进 0.3s）、中/英界面语言热切换、继续游戏、从头重新开始（重置 VM 并重新同步立绘/音频）、以及正常退出游戏（`event_loop.exit()`）。
   - 新增 `PlayerSettings` 序列化结构，自动持久化读写至 `<项目目录>/saves/player_settings.json`，下次启动自动恢复用户偏好。
4. **双语国际化严格对齐 (`i18n/locales/zh-CN.json`, `i18n/locales/en-US.json`)**
   - 同步补齐 11 组键值（`hud.settings`、`settings.title`、`settings.master_vol`、`settings.bgm_vol`、`settings.sfx_vol`、`settings.auto_speed`、`settings.language`、`settings.lang_toggle`、`settings.resume`、`settings.restart`、`settings.quit`），保持零硬编码。

## 验证结果
- `cargo fmt --all`：通过
- `cargo clippy --workspace --all-targets -- -D warnings`：0 警告通过
- `cargo test --workspace`：23/23 全部通过（含 `builtin_locales_maintain_exact_key_parity` 与 `production_sources_contain_zero_hardcoded_cjk_string_literals`）
- `cargo build -p avg-ffi` & `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告 0 错误通过
- `cargo build --release -p avg-player-desktop`：成功产出 **6.73 MB**（`7,054,848` 字节，远低于 `< 10 MB` 预算）
