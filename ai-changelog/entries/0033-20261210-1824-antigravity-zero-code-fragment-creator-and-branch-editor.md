# 0033 — 补齐零代码创作者闭环：`+ 新建片段`、可视化分支选项编辑器、`Particle/SetVar/CallFragment` 直编与示例自动发现

- **时间**：2026-12-10 18:24
- **AI Agent**：Antigravity
- **里程碑**：Phase 22

## 背景与目标
从“完全不会写代码的普通创作者”视角审查编辑器流程，补齐最后几处必须手改 JSON 才能完成的零代码断点，确保零基础用户全程在界面内即可独立做出多分支多结局 AVG 作品。

## 核心变更
1. **无头内核支持一键新建剧情片段 (`crates/avg-studio-core/src/commands.rs`, `src/lib.rs`)**
   - 新增 `EditorCommand::CreateFragment { chapter_id, name }`，自动分配唯一 `FragmentId` 并预置初始旁白积木。
2. **WPF 编辑器零代码工作流补全 (`apps/studio-win/`)**
   - **片段栏新增 `+ 新建片段` 按钮**：无需手写 JSON，一键创建新路线或结局片段并自动跳转。
   - **可视化分支选项编辑器 (`BranchEditorVisibility`)**：选中 `branch` 积木时在检查器直接编辑每个选项文字、下拉选择目标跳转片段、增删选项。
   - **扩展检查器应用逻辑**：`ApplyInspectorChanges()` 现同步支持 `branch`、`particle`、`switchDialogueStyle`、`callFragment`、`setVar`（自动解析布尔/数字/文本字面量）与 `sound` 通道。
   - **示例自动扫描**：欢迎页改为自动枚举 `examples/*/project.json`，彻底消除示例目录名硬编码。
3. **四语词典对齐 (`i18n/locales/{zh-CN,en-US,ja-JP,de-DE}.json`)**
   - 同步新增 `blocks.new_fragment`、`inspector.branch.title`、`inspector.branch.add_option`。

## 验证结果
- `cargo clippy --workspace --all-targets -- -D warnings`：0 警告；`cargo test --workspace`：**27/27 全部通过**
- `dotnet build apps/studio-win/AvgStudio.Win.csproj -warnaserror`：0 警告 0 错误
- 实机启动 `AvgStudio.Win.exe`：`RUNNING_OK`，零 stderr 报错。
