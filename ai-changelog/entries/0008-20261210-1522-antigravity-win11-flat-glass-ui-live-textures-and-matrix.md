# 0008 — Win11 原生毛玻璃扁平视觉升级、编辑器实时贴图流式渲染与真 3×5 距离站位矩阵

- **时间**：2026-12-10 15:22
- **执行者**：Antigravity
- **所属阶段**：Phase 7（Windows 11 扁平毛玻璃视觉打磨与编辑工作流提效）

## 变更动机
进一步提升 Windows 端 WPF 编辑器的视觉通透度与实际创作效率：
1. 引入 Windows 11 原生 DWM 深色标题栏与 Acrylic/Mica 系统毛玻璃材质，将按钮、卡片、输入框与矩阵格全部收口为扁平极细微光描边的毛玻璃风格。
2. 打通编辑器内嵌 `wgpu` 预览视口的磁盘真实 PNG/JPEG/WebP 流式贴图渲染，并让 3×5 距离×站位矩阵真正驱动立绘缩放（`0.72 / 1.00 / 1.30`）与水平五档站位（`15% / 32% / 50% / 68% / 85%`），同时支持撤销/重做与快捷键操作。

## 核心改动清单
1. **Win11 原生毛玻璃与扁平微光主题（`apps/studio-win`）**：
   - 新增 `apps/studio-win/Interop/Win11Backdrop.cs`：通过 `dwmapi.dll` 的 `DwmSetWindowAttribute` 启用深色原生标题栏（`DWMWA_USE_IMMERSIVE_DARK_MODE`）与 Acrylic/Mica 毛玻璃透底（`DWMWA_SYSTEMBACKDROP_TYPE`），在旧版 Windows 上静默降级。
   - 重塑 `apps/studio-win/Theme/StudioDarkTheme.xaml` 与 `MainWindow.xaml`：窗口背景设为透明透出系统毛玻璃，所有面板采用半透明磨砂底色与上亮下暗 1px `GlassBorderBrush` 微光描边；全部按钮改为扁平半透明幽灵/珊瑚红玻璃态，滚动条收窄至 5px。
2. **编辑器内嵌 `wgpu` 视口实时加载真实贴图（`avg-studio-core` + `avg-ffi`）**：
   - 在 `crates/avg-studio-core/src/lib.rs` 暴露 `project_root_dir()`。
   - 在 `crates/avg-ffi/src/lib.rs` 的 `avg_studio_render_viewport` 中按需从当前工程目录流式读取背景、视差与立绘 PNG/JPEG/WebP 上传至 256 MB 显存池，使编辑器内嵌舞台与独立播放器渲染效果完全一致。
3. **真 3×5 距离×站位矩阵 + 快捷键 + 选中即预览 + 示例工程自动打开**：
   - 在 `avg-studio-core` 新增 `EditorCommand::ApplyStageMatrix { x_percent, y_percent, scale }`，支持完整 Undo/Redo 并立即刷新舞台预览。
   - 更新 `StudioViewStore.cs` 与 `MainWindow.xaml.cs`：启动时自动发现并加载 `examples/showcase-galgame/project.json`；动态绑定当前打开工程的真实章节/片段 ID；点击任意积木卡片自动快进预览至该节点；接入 `Ctrl+Z` 撤销、`Ctrl+Y` 重做、`Ctrl+S` 保存快捷键。

## 验证结果
- `cargo fmt --all -- --check`：通过（0 差异）。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过（全部 12 个 crate，0 警告）。
- `cargo test --workspace`：通过（**21/21 项测试全绿**）。
- `cargo build -p avg-ffi` & `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：通过（0 警告、0 错误）。
