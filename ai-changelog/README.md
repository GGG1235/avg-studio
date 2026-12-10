# AI 变更记录与跨会话交接规范（`ai-changelog/`）

本目录用于记录所有 AI 编程 Agent（如 Antigravity、Codex、Claude Code、Cursor 等）与开发者对仓库做出的每一次修改，确保跨会话、跨工具协作时上下文连续可追溯。

## 强制执行规则

1. **改前必读**：开始任何代码或配置修改前，必须先读取 [`INDEX.md`](INDEX.md) 以及 `entries/` 下最新的 2～3 条记录，确认当前里程碑进度、FFI 接口契约及遗留注意事项。
2. **改后必写（严禁无记录提交）**：每次完成修改任务结束前，必须在 `entries/` 目录下新建一条递增编号的简体中文记录文件，并在 [`INDEX.md`](INDEX.md) 末尾追加一行摘要。
3. **只追加、不覆盖**：`entries/` 下的历史记录文件具有不可变审计属性，严禁删除、覆盖或篡改既有历史文件。
4. **文件命名格式**：
   `entries/NNNN-YYYYMMDD-HHMM-<agent-name>-<short-kebab-topic>.md`
   （例如：`entries/0001-20261210-1335-antigravity-initial-workspace-scaffold.md`）

## 单次记录文件标准模板

```markdown
# NNNN - <简明中文标题>

## 1. 变更元信息
- **序号**：NNNN
- **时间**：YYYY-MM-DD HH:mm (UTC+8)
- **执行 Agent / 模型**：<Agent 名称与模型标识>
- **所属里程碑**：M1 / M2 / M3 / M4
- **任务目标**：<一句话概括本次修改解决的问题或交付的能力>

## 2. 变更文件清单
- **新增 (Added)**：
  - `path/to/file`：<简要职责>
- **修改 (Modified)**：
  - `path/to/file`：<修改点>
- **删除 (Deleted)**：
  - 无（或列出具体路径）

## 3. 核心实现与设计说明
- <简述为什么采用当前设计、关键数据结构或 FFI 契约变化、性能与边界考量>

## 4. 编译与测试验证结果
- `<实际执行的命令>`：通过 / 失败 / 待对应操作系统验证

## 5. 后续交接事项（Handoff Notes）
- <下一步推荐推进点或需要下一个 Agent 注意的约束>
```
