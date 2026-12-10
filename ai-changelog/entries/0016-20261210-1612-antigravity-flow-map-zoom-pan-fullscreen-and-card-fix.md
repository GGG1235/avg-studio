# 0016 — 叙事地图无限缩放/拖拽平移、全屏大画布展开及节点卡片与贝塞尔连线精修

- **时间**：2026-12-10 16:12
- **执行者**：Antigravity
- **所属阶段**：Phase 11 叙事地图交互升级

## 变更动机
针对长篇多分支工程下小抽屉内叙事地图难以浏览的问题，以及截图中发现的节点徽标被 `DockPanel` 拉伸/截断、同列子片段连线绕背问题，进行一体化重构。

## 核心改动清单
1. **无限缩放、拖拽平移与一键全屏大画布（`apps/studio-win/Views/MainWindow.xaml` & `.cs`）**：
   - 为 `FlowMapTransformCanvas` 接入 `ScaleTransform`（滚轮或 `－/＋` 在 `35%–250%` 间无级缩放）与 `TranslateTransform`（左键按住画布任意平移），右上角新增悬浮毛玻璃控制条（缩放比、`重置视图`、`全屏展开`）。
   - 点击 `全屏展开` 时将画布移至铺满整个工作区的 `FlowMapFullscreenSlot` 浮层并暂时隐藏底层 `MainWorkspaceGrid`（彻底规避 Win32 `HwndHost` 置顶遮挡），按 `Esc`、点击 `收起画布` 或点击任意节点跳转编辑后自动还原。
2. **节点卡片与同列纵向连线修复（`StudioViewStore.cs` & `MainWindow.xaml`）**：
   - 节点卡片扩宽至 `164×58`，标题行改为双列 `<Grid>`（`* / Auto`），彻底解决数字徽标拉伸与长片段名截断问题。
   - 当相连两节点处于同一纵向列（如 `pack_sketchbook` 调用 `observatory`）时，自动改由上方节点底端中点平滑连入下方节点顶端中点，不再绕行节点背面。
- 同步补齐 `i18n/locales/{zh-CN,en-US}.json` 新增 4 条词条并通过零硬编码测试、0 警告 `.NET 9` 编译与实机启动验证（`MainWindowHandle=2231788`）。
