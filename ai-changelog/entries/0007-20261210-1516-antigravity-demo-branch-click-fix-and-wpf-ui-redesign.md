# 0007 — 修复 Demo 分支选项不可见/点击卡死 Bug，并重构 Windows WPF 暗黑现代创作工作台 UI

- **时间**：2026-12-10 15:16
- **执行者**：Antigravity
- **所属阶段**：Phase 6（交互体验修复与 Windows 编辑器视觉重塑）

## 问题诊断与变更动机
1. **Demo“死图点不动”根因定位**：
   - `examples/showcase-galgame` 推进至 `StoryBlock::Branch` 时，`StoryVm` 停在 `WaitingForChoice` 状态，但 `StageState` 缺少 `active_choices` 渲染状态且 `StageGpuRenderer` 未绘制分支按钮；同时播放器未对选项按钮做鼠标点击命中检测，导致推进到分支点后画面无按钮且任意左键点击均被虚拟机忽略。
2. **Windows WPF 编辑器视觉与易用度差距**：
   - 原 `MainWindow.xaml` 使用 WPF 默认系统控件外观（含刺眼白底 `ComboBox`/`Button`/`Menu`），缺少一键快捷插入条、播放控制胶囊、按类型着色的积木卡片流以及直观的“距离 × 站位”视觉矩阵。

## 核心改动清单
1. **交互式分支按钮 GPU 渲染与鼠标命中闭环（`avg-stage` / `avg-vm` / `avg-player-desktop`）**：
   - 在 `crates/avg-stage/src/lib.rs` 新增 `ActiveChoiceButton` 及 `StageState.active_choices`、`hovered_choice`；在 `crates/avg-stage/src/typography.rs` 新增复用持久化字形图集的 `shape_ephemeral_into`。
   - 在 `crates/avg-stage/src/renderer.rs` 导出 `compute_choice_button_rects` 供渲染与鼠标点击命中共享同一像素坐标，渲染带珊瑚红强调条与悬停高亮的选项卡片及对话框顶部珊瑚红高光条。
   - 在 `crates/avg-vm/src/lib.rs` 执行 `Branch` 时同步填充 `stage.active_choices`，选定分支后自动清空。
   - 在 `crates/avg-player-desktop/src/main.rs` 接入 `CursorMoved` 悬停高亮刷新、左键命中选项跳转分支以及剧情播完后点击自动重播。
2. **Windows WPF 现代暗黑创作工作台重塑（`apps/studio-win` + `i18n/locales/`）**：
   - 新增 `apps/studio-win/Theme/StudioDarkTheme.xaml`：基于深曜石底板（`#111216`）+ 浮动圆角卡片（`#191B22`）+ 珊瑚红主强调色（`#F25C66`）重绘全套 WPF 控件模板（`Menu`、`MenuItem`、`Button`、`TextBox`、`ComboBox`、`ListBoxItem`、`ScrollBar`），彻底消除原生白底 Win32 控件突兀感。
   - 重写 `apps/studio-win/Views/MainWindow.xaml` 并更新 `StudioViewStore.cs` / `MainWindow.xaml.cs`：新增品牌徽标顶栏、快捷插入积木胶囊条（`+ 对白/+ 场景/+ 立绘/+ 分支/+ 音效/+ 粒子`）、带行号与分类色条的卡片式积木流、舞台实时播放控制条（`从头预览/步进/回退`）、一键 `中 / EN` 切换胶囊，以及参考 LetsGal Studio 交互的 **3×5 距离与站位矩阵（远 72% / 中 100% / 近 130% × 左/中左/中/中右/右）**。
   - 全部新增文案均同步录入 `i18n/locales/zh-CN.json` 与 `i18n/locales/en-US.json`，保持零硬编码。

## 验证结果
- `cargo fmt --all -- --check`：通过（0 差异）。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过（全部 12 个 crate，0 警告）。
- `cargo test --workspace`：通过（**21/21 项测试全绿**，含 `builtin_locales_maintain_exact_key_parity` 与 `production_sources_contain_zero_hardcoded_cjk_string_literals`）。
- `cargo build -p avg-ffi` & `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：通过（0 警告、0 错误）。
- `cargo build --release -p avg-player-desktop`：通过，体积 **6.49 MB**（`6,803,968` 字节）。
