# 0010 — 修复 WPF 启动时读取 `flow_graph.edges` 字段名不一致导致的崩溃

- **时间**：2026-12-10 15:39
- **执行者**：Antigravity
- **所属阶段**：Phase 8 热修复

## 根因说明
`apps/studio-win/State/StudioViewStore.cs` 在解析 Rust 侧 `FlowEdge` JSON 时误写了 `from_fragment_id` / `to_fragment_id`，而 `crates/avg-studio-core/src/flow_graph.rs` 中实际序列化字段为 `from_fragment` / `to_fragment`，导致启动自动载入含分支边的 `examples/showcase-galgame/project.json` 时抛出 `KeyNotFoundException`。

## 改动与验证
- 修正 `apps/studio-win/State/StudioViewStore.cs` 为 `from_fragment` 与 `to_fragment`。
- `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告、0 错误。
- 实机启动 `AvgStudio.Win.exe` 3 秒验证：`HasExited=False`，成功创建主窗口句柄（`MainWindowHandle=1773678`）且无异常退出。
