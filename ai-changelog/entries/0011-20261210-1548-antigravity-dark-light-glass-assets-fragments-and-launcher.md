# 0011 — 编辑器深浅毛玻璃外观热切换、实时缩略图素材库、多片段切换与一键独立试玩

- **时间**：2026-12-10 15:48
- **执行者**：Antigravity
- **所属阶段**：Phase 9（创作效率闭环与双外观毛玻璃切换）

## 变更动机
对齐 LetsGal Studio 的高密度创作体验，继续补齐四项高频实用能力：
1. 支持 **深色毛玻璃 ↔ 浅色雅致毛玻璃** 一键热切换（同步切换 Win11 DWM 原生标题栏材质与全量共享画刷）。
2. 新增 **实时缩略图素材库（`素材库` 标签）**，直观浏览当前工程 `assets/` 中的 PNG/JPEG 缩略图与音频文件，点击即可一键插入场景/立绘/音频积木。
3. 支持 **多剧本片段切换**（左侧顶部片段胶囊条 + 点击叙事地图节点直接跳转编辑对应分支片段）。
4. 顶栏新增 **一键 `独立试玩`** 按钮，直接唤起 6.49 MB 独立桌面播放器试玩当前工程。

## 核心改动清单
- `apps/studio-win/Interop/Win11Backdrop.cs`：将 `ApplyDarkGlassBackdrop` 升级为 `ApplyGlassBackdrop(Window, bool isDark)` 支持深浅系统材质热切换。
- `apps/studio-win/State/StudioViewStore.cs`：新增 `FragmentTabItem`、`AssetTileItem`、`Fragments`、`ProjectAssets`、`SelectFragment`、`InsertAssetTile`、`LaunchStandalonePlayer` 与低内存 `BitmapImage`（`DecodePixelWidth = 140`）缩略图扫描器。
- `apps/studio-win/Views/MainWindow.xaml` & `MainWindow.xaml.cs`：新增 `独立试玩`、`深 / 浅` 外观切换按钮、多片段切换条、可点击跳转的叙事地图节点与 `素材库` 缩略图卡片网格。
- `i18n/locales/zh-CN.json` & `i18n/locales/en-US.json`：同步补齐 5 条双语词条，保持零硬编码。

## 验证结果
- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`：全部通过（21/21 全绿）。
- `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告、0 错误。
- 实机启动 `AvgStudio.Win.exe` 验证：`HasExited=False`，成功创建主窗口句柄（`MainWindowHandle=3868138`）并稳定运行。
