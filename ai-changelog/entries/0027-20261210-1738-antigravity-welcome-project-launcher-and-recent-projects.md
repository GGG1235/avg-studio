# 0027 — 编辑器移除启动自动加载工程，新增毛玻璃「项目启动台 / 欢迎页」与历史项目持久化

- **时间**：2026-12-10 17:38
- **AI Agent**：Antigravity
- **里程碑**：Phase 18

## 背景与目标
此前 Windows WPF 编辑器启动时会自动加载内置示例工程 `starlight-atelier`。现改为启动时默认进入专业 IDE 风格的**毛玻璃项目启动台（Welcome Project Launcher）**，由用户自主选择新建空白项目、从磁盘打开已有 `project.json`，或从历史项目 / 内置示例列表中点击打开。

## 核心变更
1. **移除启动自动加载 + 历史项目持久化 (`apps/studio-win/State/StudioViewStore.cs`)**
   - 移除构造函数中的 `TryAutoLoadBundledShowcase()`；启动默认 `IsWelcomeOpen = true`。
   - 新增 `RecentProjects` 列表与 `%LOCALAPPDATA%\AvgStudio\recent_projects.json` 持久化（最多保留 12 条，自动剔除失效路径），并将仓库内示例工程作为可选条目列出（绝不自动加载）。
   - 新建项目或打开/保存任意项目后自动更新历史列表并退出欢迎页进入工作台；提供 `ReturnToWelcome()` 可随时返回项目启动台。
   - 欢迎页显示期间自动折叠主工作台（`EditorVisibility = Collapsed`），避免 Win32 `HwndHost` 与 WPF 浮层的空域穿透冲突。
2. **毛玻璃项目启动台 UI 与文件菜单入口 (`apps/studio-win/Views/MainWindow.xaml`, `Views/MainWindow.xaml.cs`)**
   - 新增居中毛玻璃 `WelcomeLauncherOverlay`：包含品牌标识、两大入口卡片（`+ 新建空白项目` / `打开已有项目...`）及可滚动历史项目列表卡片。
   - 「文件」菜单新增「项目启动台...」入口，随时返回切换项目。
3. **四语国际化零硬编码 (`i18n/locales/{zh-CN,en-US,ja-JP,de-DE}.json`)**
   - 同步新增 9 组中/英/日/德键值（`menu.file.welcome` 与 `welcome.*`），四语 100% 对齐。

## 验证结果
- `cargo test -p avg-i18n -p avg-studio-core`：全部通过（含四语键对齐与零硬编码中文扫描）
- `cargo build -p avg-ffi` & `dotnet build apps/studio-win/AvgStudio.Win.csproj -warnaserror`：0 警告 0 错误通过
- 实机启动 `AvgStudio.Win.exe` 验证：`RUNNING_OK`、`STDERR_CLEAN`。
