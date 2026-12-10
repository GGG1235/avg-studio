# 0034 — 代码审查修复：`CreateFragment` 死循环风险、分支条件标记保留、检查器字段回填与示例存档忽略

- **时间**：2026-12-10 18:27
- **AI Agent**：Antigravity
- **里程碑**：Hotfix

## 审查发现与修复
1. **消除 `CreateFragment` 重名 ID 死循环风险 (`crates/avg-studio-core/src/lib.rs`)**
   - 将静态计算改为递增计数器 `counter += 1`，保证任意已有片段命名下都能 O(n) 稳定生成不冲突的新 `FragmentId`。
2. **保留分支选项条件标记 (`apps/studio-win/State/StudioViewStore.cs`)**
   - `EditableBranchOption` 保留并透传 `VisibleIfFlag` 与 `RequiredFlag`，避免在检查器修改分支选项文字时丢失既有 `visible_if_flag` / `required_flag`。
3. **修复 `ParseBlockRow` 检查器字段回填 (`apps/studio-win/State/StudioViewStore.cs`)**
   - 补齐 `particle`（`preset`）、`switchDialogueStyle`（`style`）、`callFragment`（`target_fragment_id`）、`setVar`（`value` / `variable_key`）与 `sound`（`channel`）的精准提取，避免选中这些积木后检查器显示积木 ID 导致误覆盖。
4. **清理示例运行期存档文件 (`.gitignore`)**
   - 新增 `examples/*/saves/` 忽略规则并将历史误入库的本地存档移出 Git 跟踪。

## 验证结果
- `cargo clippy --workspace --all-targets -- -D warnings`：0 警告；`cargo test --workspace`：27/27 全部通过
- `dotnet build apps/studio-win/AvgStudio.Win.csproj -warnaserror`：0 警告 0 错误。
