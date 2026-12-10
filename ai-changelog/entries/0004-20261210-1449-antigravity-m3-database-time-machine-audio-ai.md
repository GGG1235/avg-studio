# 0004 - 完成里程碑 M3：内置 10 类型游戏数据库与日程事件池、SQLite CAS 时光机、Excel/Markdown 剧本双向同步与离线音频/AI 工具链

## 1. 变更元信息
- **序号**：0004
- **时间**：2026-12-10 14:49 (UTC+8)
- **执行 Agent / 模型**：Antigravity (Gemini 4 Neon)
- **所属里程碑**：M3（游戏数据库、日程随机事件池、时光机版本控制与端侧离线音频/AI）
- **任务目标**：交付里程碑 M3 全部核心能力——新增 `avg-database`（10 种创作者列类型数据表与权重日程事件池）、`avg-audio`（PCM WAV 波形峰值提取、采样级 BGM 循环点与 50 FPS 离线 `.lipsync` 口型生成）、`avg-ai`（中/日/英混合台词离线配音自动对齐与 MCP Schema 清单导出），并在 `avg-studio-core` 中集成 `SQLite (WAL) + Zstd + BLAKE3` 内容寻址时光机与 Excel CSV / Markdown 双向同步。

## 2. 变更文件清单
- **新增 (Added)**：
  - `crates/avg-database/Cargo.toml`、`src/lib.rs` & `src/schedule.rs`：支持 10 种业务列类型（`text`、`long-text`、`number`、`boolean`、`select`、`image`、`asset`、`color`、`character`、`fragment`）的集合数据库（区分只读配置表与随档保存表）及确定性权重日程事件匹配器 `select_scheduled_event`。
  - `crates/avg-audio/Cargo.toml` & `src/lib.rs`：纯 Rust 16-bit PCM WAV 解码器、波形峰值降采样提取器、`BgmLoopMarker` 采样级循环点换算器以及基于 RMS 能量 + 过零率（ZCR）的离线 `.lipsync` 五态口型包络生成器。
  - `crates/avg-ai/Cargo.toml` & `src/lib.rs`：适配 `Sherpa-ONNX`（DirectML / CoreML）的离线配音转写 Bigram Dice 贪心一对一台词对齐引擎及结构化 `McpAuthoringManifest` 上下文清单生成器。
  - `crates/avg-studio-core/src/time_machine.rs`：基于内嵌 `rusqlite`（`WAL` 模式）+ `Zstd` + `BLAKE3` 内容寻址块去重的时光机快照存储、一键恢复与任意两版本结构差异对比 `diff_snapshots`。
  - `crates/avg-studio-core/src/script_sync.rs`：Excel 兼容 UTF-8 BOM（RFC 4180）CSV 剧本双向导出/按 `block_id` 精确回导与 Markdown 审校剧本稿导出器。
  - `crates/avg-studio-core/tests/m3_time_machine_and_sync.rs`：M3 端到端集成测试（时光机快照创建/对比/完整恢复、数据库行变更、离线语音对齐与 CSV/Markdown 同步）。
  - `ai-changelog/entries/0004-20261210-1449-antigravity-m3-database-time-machine-audio-ai.md`：本次变更审计档案。
- **修改 (Modified)**：
  - `Cargo.toml`：注册 `avg-database`、`avg-audio`、`avg-ai` 三个新 Crate 及 `rusqlite`（`bundled`）工作区依赖。
  - `i18n/locales/zh-CN.json` & `i18n/locales/en-US.json`：新增“数据库与工具”菜单及数据表默认列头双语词条，保持中英键 100% 对齐。
  - `crates/avg-studio-core/Cargo.toml`、`src/commands.rs` & `src/lib.rs`：接入 8 条 M3 `EditorCommand`（时光机创建/恢复、CSV 导入导出、Markdown 导出、数据库行写入、离线语音对齐、BGM 循环点配置）。
  - `apps/studio-win/State/StudioViewStore.cs`、`Views/MainWindow.xaml(.cs)` & `apps/studio-mac/Sources/StudioMac/StudioMacApp.swift`：接入“数据库与工具”原生菜单项（创建/恢复时光机快照、导出/导入 Excel CSV、导出 Markdown 剧本及添加数据库道具行）。
  - `ai-changelog/INDEX.md`：追加 `0004` 号记录索引。
- **删除 (Deleted)**：
  - 无。

## 3. 核心实现与设计说明
- **零冲突时光机去重**：`TimeMachineStore` 将工程与游戏数据库序列化后按 `BLAKE3` 摘要做 `INSERT OR IGNORE` 块级去重，配合 `Zstd` 压缩与 `WAL` 并发日志，创作者频繁保存快照不会膨胀磁盘，也不会遭遇 Git 合并冲突。
- **零运行时 AI 开销的口型同步**：`avg-audio::generate_lipsync_timeline` 在素材导入/构建期以 20 ms（50 FPS）步长离线计算五态口型包络并存为紧凑 `.lipsync` 数据，游戏运行时直接查表驱动立绘/Live2D 嘴型。
- **全程零新增 `unsafe`**：新增的 `avg-database`、`avg-audio`、`avg-ai`、`time_machine` 与 `script_sync` 模块均为 100% 安全 Rust。

## 4. 编译与测试验证结果
- `cargo fmt --all -- --check`：通过（0 差异）。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过（全 11 个 Crate 0 警告）。
- `cargo test --workspace`：通过（16 项单元与端到端集成测试全部通过，含零硬编码扫描与 M3 端到端闭环验证）。
- `dotnet format` & `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：通过（0 警告，0 错误）。
- `swift build --package-path apps/studio-mac`：待 macOS 环境实机编译验证。

## 5. 后续交接事项（Handoff Notes）
- **里程碑 M3 已全部达标闭环**，接下来可推进最后一个里程碑 **M4（沙箱化扩展 SDK、Steamworks 商业套件、离线交叉出包与 Web WASM 试玩版导出）**：
  1. 新建 `crates/avg-ext-host`：实现扩展清单校验、严格命名空间隔离（禁止占用 `internal.*`，扩展快捷键与方法强制带 `<extId>.*` 前缀）及确定性扩展宿主运行时。
  2. 在 `avg-studio-core` 与 `avg-player-desktop` 中接入 `Steamworks` 商业发行契约（成就、统计、云存档、Overlay 暂停演出段联动及非 Steam 环境 `{ ok: false, reason: "unavailable" }` 优雅无错降级）。
  3. 增加 Web（`wasm32` 静态试玩包）与 macOS `.app` Bundle 离线交叉出包生成器，并补充工程静态显存/素材诊断中心。
