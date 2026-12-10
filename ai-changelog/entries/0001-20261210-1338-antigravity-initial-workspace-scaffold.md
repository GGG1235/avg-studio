# 0001 - 初始化 AVG Studio 跨平台工程骨架、共享多语言核心与双端原生壳底座

## 1. 变更元信息
- **序号**：0001
- **时间**：2026-12-10 13:38 (UTC+8)
- **执行 Agent / 模型**：Antigravity (Gemini 4 Carbon)
- **所属里程碑**：M1（无头内核底座、i18n 总线与双端原生壳骨架）
- **任务目标**：按主控工程规范初始化 `avg-studio` Monorepo 仓库、建立 `ai-changelog/` 变更台账、实现零硬编码实时多语言核心、写时复制剧本虚拟机、CQRS 增量编辑器内核以及 Windows (.NET 9 WPF) / macOS (Swift 6) 双原生外壳骨架。

## 2. 变更文件清单
- **新增 (Added)**：
  - `.editorconfig` / `.gitattributes` / `.gitignore` / `README.md` / `Cargo.toml`：统一 UTF-8 无 BOM、`LF` 换行及 Rust 2024 Workspace 零警告 Lint 规则。
  - `docs/SPEC-MASTER-PROMPT.md` / `docs/PROPOSAL-ZH.md`：同步主控英文 Agent 规范与中文架构企划书至仓库内。
  - `ai-changelog/README.md` / `ai-changelog/INDEX.md` / `ai-changelog/entries/0001-20261210-1338-antigravity-initial-workspace-scaffold.md`：初始化多 AI Agent 不可变审计与交接台账目录。
  - `i18n/locales/zh-CN.json` / `i18n/locales/en-US.json`：全局单一事实源多语言词典（默认简体中文，中英键集合 100% 对齐）。
  - `crates/avg-i18n/Cargo.toml` & `src/lib.rs`：编译期内嵌与外部可扩展多语言加载器、单遍占位符插值及双语键一致性测试。
  - `crates/avg-schema/Cargo.toml` & `src/lib.rs`：统一领域模型（`Project`、`Chapter`、`Fragment`、`StoryBlock`、`SystemSlot`、`SaveSlot`、`PerformanceSegment`）与边界解析校验 `parse_project_json`。
  - `crates/avg-stage/Cargo.toml` & `src/lib.rs`：预分配容量的舞台状态与避免每帧重排文字的打字机字形揭示进度模型。
  - `crates/avg-vm/Cargo.toml` & `src/lib.rs`：确定性剧本推进、分支选择、定点前向快进与基于 `Arc` 写时复制（COW）的 `RollbackFrame` 历史栈。
  - `crates/avg-studio-core/Cargo.toml`、`src/lib.rs` & `tests/i18n_no_hardcoded_ui.rs`：CQRS 单向 `EditorCommand` 处理器、可逆撤销重做事务栈、细粒度 `StudioDelta` 增量响应及注释感知的零硬编码中文 UI 静态扫描门禁测试。
  - `crates/avg-ffi/Cargo.toml`、`src/lib.rs` & `include/avg_ffi.h`：面向 C# 与 Swift 的 C-ABI 跨语言桥接层与内存释放契约。
  - `apps/studio-win/`（`AvgStudio.Win.sln`、`AvgStudio.Win.csproj`、`Program.cs`、`Interop/AvgFfiNative.cs`、`State/StudioViewStore.cs`、`Views/MainWindow.xaml(.cs)`）：C# 13 / .NET 9 WPF 原生工作台骨架，启用 `VirtualizingStackPanel` 回收虚拟化与 `zh-CN` <-> `en-US` 实时菜单热切换。
  - `apps/studio-mac/`（`Package.swift`、`Sources/AvgFfiBridge/module.modulemap`、`Sources/StudioMac/StudioMacApp.swift`）：Swift 6 严格并发模式下的 macOS 原生工作台骨架，包含 `CAMetalLayer` 舞台宿主与响应式多语言菜单。
  - `templates/blank/project.json`：标准空白起步工程模板。
- **修改 (Modified)**：
  - 无（首次建仓）。
- **删除 (Deleted)**：
  - 无。

## 3. 核心实现与设计说明
- **反过度设计与反防御性编程落地**：全仓库未引入任何单实现 `trait`、`IFooService` 或重型 DI 容器；仅在 `parse_project_json`、`register_locale_json` 与 FFI JSON 反序列化处执行一次外部边界校验，内部统一依赖强类型（`ChapterId`、`FragmentId`、`BlockId`）与无兜底分支的穷尽式 `match`。
- **内建性能机制**：`StoryVm` 使用 `Arc<BTreeMap<String, VariableValue>>` + `Arc::make_mut` 实现变量表结构共享，常规对话推进零深拷贝；`StudioCore::dispatch` 返回局部 `StudioDelta` 而非整工程快照；Windows 积木流列表默认开启 `VirtualizingPanel.VirtualizationMode="Recycling"`。
- **中文注释与零硬编码联动**：`tests/i18n_no_hardcoded_ui.rs` 先通过轻量词法状态机剔除 `//` 与 `/* */` 注释（保留强制要求的简体中文注释），再扫描 `.rs`、`.cs`、`.swift` 生产代码字符串字面量，确保无任何未入词典的中文硬编码泄露。

## 4. 编译与测试验证结果
- `cargo fmt --all -- --check`：通过（0 差异）。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 警告）。
- `cargo test --workspace`：通过（10 项单元与集成门禁测试全部通过，含双语词条对齐与零硬编码扫描）。
- `cargo build -p avg-ffi`：通过（成功生成 `avg_ffi.dll`）。
- `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：通过（0 警告，0 错误）。
- `dotnet format apps/studio-win/AvgStudio.Win.sln --verify-no-changes`：通过。
- `swift build --package-path apps/studio-mac`：待 macOS 环境实机编译验证（当前宿主机为 Windows）。

## 5. 后续交接事项（Handoff Notes）
- 下一步（M1 纵深推进）：
  1. 在 `avg-stage` 中接入 `wgpu` + `raw-window-handle` + `cosmic-text`，将 Windows `MainWindow` 中央预览区的 `HWND` 与 macOS `MetalStageHostView` 的 `CAMetalLayer` 真正绑定到 60fps 硬件交换链并渲染持久化 LRU 字形图集。
  2. 新增 `avg-vfs`（`memmap2` + `Zstd` + `ChaCha20-Poly1305` 分块 `.avgpak` 加密容器）与 `avg-player-desktop` 独立播放器空壳导出管线。
