# 0024 — Hotfix：修复 WPF 编辑器启动瞬间因 1×1 视口 `clamp` 触发 `avg_ffi.dll` 闪退

- **时间**：2026-12-10 17:18
- **AI Agent**：Antigravity
- **里程碑**：Hotfix

## 问题定位
启动 `AvgStudio.Win.exe` 时，WPF 内嵌原生舞台宿主句柄在首帧布局完成前尺寸为 `1×1` 像素（`w = 1.0`）。当初始场景包含漂浮文字（`floating_texts`）时，[renderer.rs](file:///C:/Users/Administrator/Downloads/avg-studio/crates/avg-stage/src/renderer.rs) 中的 `.clamp(220.0, w * 0.72)` 因下界 `220.0 > 0.72` 触发 Rust `f32::clamp` panic，跨 FFI 边界 `avg_studio_render_viewport` 中止进程（错误码 `0xc0000409`）。

## 修复方案
- 在 `crates/avg-stage/src/renderer.rs` 中将漂浮文字宽度上界改为 `let ft_max_w = (w * 0.72).max(220.0);`，保证任意极小视口尺寸下 `min <= max` 恒成立，并全面排查了全文件其余 26 处 `.clamp(...)` 调用确认均安全。

## 验证结果
- `cargo clippy --workspace --all-targets -- -D warnings`：0 警告通过
- `cargo test --workspace`：24/24 全部通过
- `cargo build -p avg-ffi` & `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告 0 错误通过
- 实机在 `C:\Users\Administrator` 目录下直接启动 `AvgStudio.Win.exe` 验证：主窗口正常渲染运行，零 stderr、零崩溃。
