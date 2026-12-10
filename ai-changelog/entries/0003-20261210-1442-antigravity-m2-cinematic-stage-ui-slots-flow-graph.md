# 0003 - 完成里程碑 M2：全量 28 种指令积木、22 参数 WGSL 镜头滤镜与 55 种转场、11 槽位 4 主题默认壳及叙事流程图诊断

## 1. 变更元信息
- **序号**：0003
- **时间**：2026-12-10 14:42 (UTC+8)
- **执行 Agent / 模型**：Antigravity (Gemini 4 Carbon)
- **所属里程碑**：M2（电影级重演出、11 大系统 UI 槽位、Visual UI 主题体系与叙事流程图）
- **任务目标**：全面交付 M2 里程碑要求——扩展内置剧本积木至 28 种（覆盖 22 项镜头滤镜、55 种规则遮罩/几何转场、多层视差、GPU 粒子、`CallFragment` 子例程调用栈与 `PerformanceSegment` 时间轴）、实现 `builtin-default-shell` 11 系统槽位 × 4 套主题皮肤、BFS 叙事流程图自动排版与静态诊断器，以及九宫格/候选池智能属性检查器。

## 2. 变更文件清单
- **新增 (Added)**：
  - `crates/avg-schema/src/blocks.rs`：定义全量 28 种 `StoryBlock` 枚举、`CameraFilterParams`（22 项滤镜 + `is_identity()` 恒等快判）、`TransitionKind`（15 种几何/着色器转场 + 40 种 `RuleMask` 规则遮罩）、`ParallaxLayer`、`AnchorPoint` 九宫格与 `TimelineKeyframe`。
  - `crates/avg-schema/src/visual_ui.rs`：定义 `VisualUiDocument`、`VisualUiNode`（九宫格面板、五态按钮、渐变/纹理文字与外描边）、`VisualUiThemeId`（4 套官方主题）及 `SemanticInputAction`。
  - `crates/avg-stage/src/post_process.wgsl`：单全屏三角形融合后处理与 55 种转场 Uber-Shader（调色、辉光、丁达尔光、色差、CRT、胶片颗粒、震波、故障风、规则遮罩裁剪）。
  - `crates/avg-stage/src/particles.rs`：确定性零分配环境粒子实例生成器（飘雪、樱花、细雨、萤火虫、浮尘光斑、火星）。
  - `crates/avg-vm/src/lookahead.rs`：分支感知预测性资源前瞻扫描器（自动展开后续窗口内的 `Branch`、`If`、`CallFragment` 与 `PerformanceSegment` 素材引用）。
  - `crates/avg-studio-core/src/default_shell.rs`：为全部 11 个 `SystemSlot` 生成 4 套主题化声明式 `VisualUiDocument` 并在导出时自动封入 `game.avgpak`（`ui/slots/*.json`）。
  - `crates/avg-studio-core/src/flow_graph.rs`：基于 BFS 拓扑分层的章节流程图自动布局与静态逻辑诊断器（检测孤立片段、目标断链与 `#TODO` 待办）。
  - `crates/avg-studio-core/src/inspector.rs`：全局说话人/场景历史输入候选池汇集、选中游标处在场可见角色推导及 16:9 九宫格锚点表。
  - `extensions/builtin-default-shell/manifest.json`：内置默认游戏壳扩展清单。
  - `ai-changelog/entries/0003-20261210-1442-antigravity-m2-cinematic-stage-ui-slots-flow-graph.md`：本次变更审计档案。
- **修改 (Modified)**：
  - `i18n/locales/zh-CN.json` & `i18n/locales/en-US.json`：新增全部 28 种积木、4 套主题菜单、流程图诊断模板及智能检查器辅助标签词条，双语键 100% 对齐。
  - `crates/avg-schema/src/lib.rs`：工程聚合根默认装配 11 个系统槽位、5 大语义输入绑定及 `FragmentCallFrame` 子例程存档调用栈。
  - `crates/avg-stage/src/pipeline.rs`、`src/renderer.rs`、`src/lib.rs`：挂载 Ping-Pong 后处理目标并在恒等滤镜且无转场时直接单 Pass 零开销旁路；支持多层鼠标视差、说话人焦点自动压暗、宽银幕黑边及对话框样式切换。
  - `crates/avg-vm/src/lib.rs`：穷尽式实现全部 28 种积木（含 `CallFragment` 调用栈压栈/返回/存档恢复与 `PerformanceSegment` 时间轴推进和菜单暂停锁定）。
  - `crates/avg-studio-core/src/commands.rs`、`src/export.rs`、`src/lib.rs`：新增 `SetProjectTheme`（支持撤销重做）、`ApplyAnchorPreset`、`TickPreviewTimeline`、`SetPreviewPaused` 指令，`StudioDeltaKind::PreviewUpdated` 使用 `Box<StageState>` 压缩栈体积。
  - `apps/studio-win/State/StudioViewStore.cs`、`Views/MainWindow.xaml(.cs)` & `apps/studio-mac/Sources/StudioMac/StudioMacApp.swift`：接入 4 套主题一键换肤菜单、M2 电影演出积木插入、叙事流程图与静态诊断实时面板、历史候选池下拉框、在场角色显示及 3×3 九宫格快捷锚点面板。
  - `ai-changelog/INDEX.md`：追加 `0003` 号记录索引。
- **删除 (Deleted)**：
  - 无。

## 3. 核心实现与设计说明
- **恒等滤镜零 GPU Pass 旁路**：`StageGpuRenderer::encode_full_frame` 每帧先执行 `state.camera_filters.is_identity() && state.active_transition.is_none()` O(1) 检查；常规无滤镜对话帧直接渲染至交换链视图（1 Pass / 1 DrawCall），仅在开启滤镜或转场时才启用预分配的 Ping-Pong 纹理执行单次 `post_process.wgsl` Uber-Pass。
- **全工作区零兜底穷尽匹配**：在 `avg-vm`、`avg-studio-core`（含 `flow_graph`、`inspector`、`export`）中对 `StoryBlock` 均使用显式全变体 `match`（无 `_ =>` 静默忽略），确保未来新增任何积木时由 Rust 编译器强制对齐所有分析器与打包器。
- **独立播放器体积保持轻量**：集成全部 M2 演出管线后，`avg-player-desktop.exe` Release 二进制实测仅 **6.01 MB**（远低于 `< 10 MB` 架构预算）。

## 4. 编译与测试验证结果
- `cargo fmt --all -- --check`：通过（0 差异）。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过（全 8 个 Crate 0 警告）。
- `cargo test --workspace`：通过（12 项单元与端到端测试全绿，含无头 `wgpu` 后处理滤镜/粒子/规则遮罩像素回读、`CallFragment` 子片段栈存档恢复与前瞻扫描、流程图断链/孤立节点诊断及 11 槽位加密导出测试）。
- `cargo build --release -p avg-player-desktop`：通过（产物 `6.01 MB`）。
- `dotnet format` & `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：通过（0 警告，0 错误）。
- `swift build --package-path apps/studio-mac`：待 macOS 环境实机编译验证。

## 5. 后续交接事项（Handoff Notes）
- **里程碑 M2 核心交付已完成**，下一步可推进 **里程碑 M3（内置游戏数据库、时光机快照版本控制与端侧离线语音 AI）**：
  1. 新建 `crates/avg-database`：实现支持 10 种业务列类型（`text`, `long-text`, `number`, `boolean`, `select`, `image`, `asset`, `color`, `character`, `fragment`）的可视化游戏数据表与 `ScheduleEventFragment` 日程随机事件池匹配器。
  2. 在 `avg-studio-core` 中引入 `rusqlite`（`WAL` 模式）+ `Zstd` 内容寻址（CAS）“时光机”工程历史快照与可视化章节差异对比，以及 Excel / Markdown 剧本双向导入导出器。
  3. 新建 `crates/avg-ai`：接入离线语音转写自动台词挂载与 `.lipsync` 元音口型包络离线提取管线。
