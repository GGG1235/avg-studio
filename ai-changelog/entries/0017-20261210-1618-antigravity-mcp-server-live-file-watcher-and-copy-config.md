# 0017 — 接入外部 AI 标准 MCP 服务端（`avg-mcp-server`）、编辑器文件热重载与一键复制 MCP 配置

- **时间**：2026-12-10 16:18
- **执行者**：Antigravity
- **所属阶段**：Phase 12（外部 AI 生态 MCP 接入与实时协同创作）

## 变更动机
使 Claude Desktop、Cursor、Codex、Antigravity 等任意支持 Model Context Protocol 的外部 AI 客户端可以直接连接本编辑器工程进行读/写剧本、跑显存体检与离线出包，并在外部 AI 修改 `project.json` 时让打开中的桌面编辑器自动实时刷新画面。

## 核心改动清单
1. **新增第 13 个 crate `crates/avg-mcp-server`（2.89 MB 独立可执行文件）**：
   - 基于 `stdin`/`stdout` 行分隔 JSON-RPC 2.0 协议实现标准 MCP `2024-11-05` 规范（`initialize`、`ping`、`tools/list`、`tools/call`、`resources/list`、`resources/read`），零额外网络或异步运行时依赖。
   - 开放 9 项强类型工具：`open_project`、`get_project_manifest`、`get_flow_graph`、`list_blocks`、`insert_block`、`update_dialogue`、`remove_block`、`audit_performance`、`export_package`；开放 2 项只读资源：`avg://project/manifest` 与 `avg://project/json`。
   - 所有写操作经 `avg-studio-core` 校验后自动持久化至 `project.json`。
   - 新增端到端 MCP 协议单测 `mcp_stdio_protocol_initialize_list_insert_and_audit_work_end_to_end`。
2. **编辑器 `FileSystemWatcher` 实时热重载与一键复制 MCP 配置（`apps/studio-win` + `i18n/locales/`）**：
   - 在 `StudioViewStore.cs` 新增 `FileSystemWatcher`（带 250ms 防抖与自保存过滤），当外部 AI 通过 MCP 修改 `project.json` 时，编辑器自动在 UI 线程热重载积木卡片流、可视化叙事地图与 `wgpu` 实时舞台。
   - 在 `工具` 菜单新增 `复制外部 AI 的 MCP 接入配置`（`menu.tools.copy_mcp_config`），一键生成带本机 `avg-mcp-server.exe` 与当前工程路径的标准 `mcpServers` JSON 并复制到剪贴板。

## 验证结果
- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`：全部 13 个 crate 零警告通过。
- `cargo test --workspace`：**23/23 项测试全绿**（含 MCP 协议端到端测试与零硬编码扫描）。
- `cargo build --release -p avg-mcp-server`：**2.89 MB**（`3,034,112` 字节）。
- `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告、0 错误；实机启动验证 `HasExited=False`（`MainWindowHandle=1642944`）。
