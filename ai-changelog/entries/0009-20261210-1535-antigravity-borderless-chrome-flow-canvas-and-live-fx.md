# 0009 — 参考 LetsGal 官网全套 UI 重塑：无边框一体化毛玻璃顶栏、双栏宽敞工作台、可视化贝塞尔叙事地图与实时 GPU 滤镜滑块

- **时间**：2026-12-10 15:35
- **执行者**：Antigravity
- **所属阶段**：Phase 8（旗舰级编辑器视觉重构与交互提效）

## 变更动机
结合 B 站宣传片及 LetsGal Studio 官方特性页（`avg-engine.com`）全套高清界面截图，彻底消除旧版三栏拥挤感与原生系统边框割裂感：
1. 采用无边框 `WindowChrome` 将品牌徽标、菜单、高频胶囊与窗口最小化/最大化/关闭融为单条 44px 毛玻璃一体化顶栏。
2. 对齐 LetsGal Studio 宽敞双栏布局（左 52% 剧本卡片流 + 右 48% 实时舞台与三合一标签抽屉），将纯文本流程图列表升级为真正的平滑贝塞尔曲线节点画布，并加入实时 GPU 调色滑块与积木行内上下排序/删除微操作。

## 核心改动清单
1. **Rust 内核新增指令（`crates/avg-studio-core`）**：
   - 新增 `EditorCommand::MoveBlock` 与 `UndoAction::MoveBlock`：支持同一剧本片段内上移/下移积木并完整接入 Undo/Redo。
   - 新增 `EditorCommand::SetPreviewCameraFilter`：实时更新预览舞台的镜头缩放、暗角、辉光、饱和度与色温参数。
2. **无边框 `WindowChrome` 与全套扁平毛玻璃控件（`apps/studio-win`）**：
   - 在 `apps/studio-win/Theme/StudioDarkTheme.xaml` 补齐 `ComboBoxItem`、`Separator`、珊瑚红底线 `StudioTabItemStyle`、3px 微光 `StudioSliderStyle`、行内微图标 `MicroIconButtonStyle` 与无边框窗口控制按钮模板，消除任何原生系统白底残留。
   - 重构 `apps/studio-win/Views/MainWindow.xaml`、`MainWindow.xaml.cs`、`StudioViewStore.cs`：
     - **44px 无边框一体化毛玻璃顶栏**：集成 `AVG Studio` 徽标、菜单、时光快照、`中/EN`、打包导出与自定义 `— / □ / ✕` 标题栏按钮。
     - **左侧宽敞剧本卡片流**：每张卡片带 3px 分类色条、等宽行号、圆形角色/积木首字头像徽标，以及右侧 `↑ / ↓ / ×` 行内微操作。
     - **右侧实时舞台 + 三合一标签毛玻璃抽屉**：
       - `检查器`：说话人/台词编辑 + 在场角色状态条 + 3×5 距离×站位矩阵；
       - `镜头滤镜`：5 条实时 GPU 调色滑块（缩放、暗角、辉光、饱和度、色温）与一键重置；
       - `叙事地图`：可视化 `Canvas` 节点卡片（含积木数量徽标）+ 平滑珊瑚红三次贝塞尔连线。
   - 全部新增文案同步录入 `i18n/locales/zh-CN.json` 与 `i18n/locales/en-US.json`。

## 验证结果
- `cargo fmt --all -- --check`：通过（0 差异）。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过（全部 12 个 crate，0 警告）。
- `cargo test --workspace`：通过（**21/21 项测试全绿**，含中英词典键一致性与零硬编码扫描）。
- `cargo build -p avg-ffi` & `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：通过（0 警告、0 错误）。
