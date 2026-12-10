# 0036 - 修复 Web 导出黑屏（升级为零依赖自包含 HTML5 播放器）与桌面导出自动打包 EXE

- **时间**：2026-12-10 19:40
- **作者**：Antigravity
- **阶段**：Phase 24 (Export Pipeline Fix)

## 变更摘要

1. **修复 Web 试玩导出黑屏问题（`ExportTarget::WebPlayableDemo`）**
   - 原先 `crates/avg-studio-core/src/export.rs` 仅输出一个空白 `<canvas>` 占位 HTML，导致在浏览器中打开后完全黑屏。
   - 新增零依赖自包含 HTML5 AVG 播放器模板 [`crates/avg-studio-core/src/web_player_template.html`](../../crates/avg-studio-core/src/web_player_template.html)，并在导出时：
     - 自动将工程引用的全部 `assets/` 图片、动图与音频复制到输出目录；
     - 将 `project.json` 安全内联嵌入 `index.html`（转义 `</` -> `<\/`），解决本地双击 `file://` 打开时的 CORS 限制；
     - 注入 `project.ui_skin` 自定义主题色、毛玻璃对话框圆角与字体配色；
     - 完整支持：标题画面、CG/GIF 背景、2.5D 鼠标视差层、透明立绘与发言者聚光压暗、Canvas 粒子层、电影遮幅、60fps 打字机、条件分支（`visible_if_flag` / `required_flag`）、`CallFragment` 子程序栈、`If`/`SetVar` 变量运算、HTML5 音频（BGM/SFX/Voice）、历史回看、`localStorage` 快速存读档与四语切换。
2. **修复 Windows/macOS 桌面导出未自动拷贝独立播放器可执行文件问题**
   - 优化 `copy_prebuilt_player_if_present`，支持从编辑器进程所在路径（如 `apps/studio-win/bin/Debug/net9.0-windows/`）向上逐级检索 `target/release/avg-player-desktop(.exe)` 与工程祖先目录，确保点击「打包导出 -> Windows 独立桌面版」时自动将 `avg-player-desktop.exe` 重命名为 `<工程名>.exe` 并与 `game.avgpak` 一同输出。
3. **完善 `i18n_no_hardcoded_ui` 词法扫描器**
   - 在 `crates/avg-studio-core/tests/i18n_no_hardcoded_ui.rs` 中补充 Rust 原始字符串（`r#"..."#`）解析，避免包含 `http://` 的 XML 模板触发误报。

## 修改文件

- `crates/avg-studio-core/src/web_player_template.html`（新增）
- `crates/avg-studio-core/src/export.rs`
- `crates/avg-studio-core/tests/i18n_no_hardcoded_ui.rs`

## 验证记录

- `cargo fmt --all`：通过
- `cargo clippy --workspace --all-targets -- -D warnings`：0 警告通过
- `cargo test --workspace`：全部 27 项测试通过（含 `i18n_no_hardcoded_ui` 与 `m4_extensions_steam_cross_export`）
- `cargo build -p avg-ffi` & `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告 0 错误通过
