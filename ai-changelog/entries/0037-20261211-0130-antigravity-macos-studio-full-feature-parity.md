# 0037 — macOS 原生工作台 `apps/studio-mac` 全功能对齐 Windows 版

- **时间**：2026-12-11 01:30
- **执行者**：Antigravity (Gemini 4 Hydrogen)
- **里程碑**：macOS Parity

## 变更背景
此前 `apps/studio-mac` 仅包含 M1 阶段的基础 3 栏占位骨架（565 行单文件），且 `module.modulemap` 头文件路径少了一级目录导致编译失败；而 `apps/studio-win` 已迭代至 Phase 24，具备完整商业级创作工坊功能。

## 本次变更内容
1. **修复 SwiftPM 与 `avg-ffi` 桥接配置**：
   - 修正 `apps/studio-mac/Sources/AvgFfiBridge/module.modulemap` 头文件相对路径为 `../../../../crates/avg-ffi/include/avg_ffi.h`。
   - 为 `apps/studio-mac/Package.swift` 添加可移植的 `@executable_path` 动态库 `rpath` 搜索路径，确保 `StudioMac` 直接加载 `libavg_ffi.dylib`。
2. **模块化重构并实现与 Windows 版 100% 功能对等（Swift 6 严格并发安全）**：
   - `Models/StudioModels.swift`：定义积木卡片、片段标签、分支选项、流程图节点/连线、素材卡片、历史项目、3×5 站位矩阵与皮肤预设模型。
   - `Theme/StudioTheme.swift`：实现深曜石珊瑚红与浅色毛玻璃双外观主题、`NSVisualEffectView` 原生毛玻璃背景、胶囊按钮/主按钮/矩阵按钮样式。
   - `State/StudioMacStore.swift`：对齐 `StudioViewStore.cs` 的全量 31 项 FFI JSON 指令与快照解析、多片段管理与新建片段、实时搜索过滤、多语言剧本译文（`script_translations`）编辑与回退、3×5 站位矩阵、实时 GPU 滤镜滑块、游戏 UI 皮肤自定义、素材库递归扫描与 `CGImageSource` 缩略图、历史项目持久化（`Application Support/AvgStudio/recent_projects.json`）与内置示例自动发现、`DispatchSource` 外部修改热重载监听、独立试玩播放器启动及 MCP 客户端配置一键复制。
   - `Views/`：拆分实现 `HeaderAndWelcomeViews.swift`（44px 顶栏 + 欢迎启动台）、`BlockStreamPanel.swift`（卡片流 + 行内排序删除 + 右键菜单）、`StageAndDrawerPanel.swift`（`CAMetalLayer` 实时舞台 + 五标签毛玻璃抽屉）、`DrawerTabs/InspectorTabView.swift`、`DrawerTabs/FiltersAndSkinTabViews.swift`、`DrawerTabs/FlowMapTabView.swift`（贝塞尔连线 + 拖拽平移/捏合缩放/全屏展开/点击跳转）与 `DrawerTabs/AssetsTabView.swift`（四语分类筛选 + 缩略图网格点击插入）。
   - `StudioMacApp.swift`：补齐全部 6 个原生 macOS 菜单栏（文件/编辑/主题/工具/预览/语言）及快捷键（`Cmd+N/O/S/Z/Shift+Z/Y`、`Esc` 退出流程图全屏）。
