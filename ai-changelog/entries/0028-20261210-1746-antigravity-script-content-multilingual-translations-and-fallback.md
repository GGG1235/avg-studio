# 0028 — 剧本正文全链路多语言译文支持（`script_translations` + 检查器直编 + 缺省自动回退默认原文）

- **时间**：2026-12-10 17:46
- **AI Agent**：Antigravity
- **里程碑**：Phase 19

## 背景与目标
此前切换语言仅切换编辑器和播放器的界面 UI，剧本自身的对话、旁白、浮字与分支选项仍固定为默认原文。本次打通剧本内容的多语言译文表：作者可在任意目标语言下直接配置译文；未配置译文的条目自动回退显示默认原文，绝不覆盖原始剧本。

## 核心变更
1. **数据 Schema (`crates/avg-schema/src/lib.rs`)**
   - `Project` 新增 `#[serde(default)] pub script_translations: BTreeMap<String, BTreeMap<String, String>>`（按 `locale -> (block_id 或 "branch_id#optN" -> 译文)` 存储，100% 向后兼容既有 `project.json`）。
   - 提供 `resolve_localized_text(locale, key, fallback)`（未配置或空字符串时自动回退原文）与 `set_localized_text(locale, key, text)`（写入或清空覆盖）。
2. **剧本虚拟机与独立播放器实时切换 (`crates/avg-vm/src/lib.rs`, `crates/avg-player-desktop/src/main.rs`)**
   - `StoryVm` 新增 `active_locale` 与 `set_active_locale(...)`，在执行 `Dialogue` / `Narration` / `FloatingText` / `Branch` 时自动解析当前语言译文；在游戏设置页切换语言时即时刷新当前台词与选项文字。
3. **无头内核与 WPF 检查器直编 (`crates/avg-studio-core/`, `apps/studio-win/`)**
   - 新增 `EditorCommand::SetBlockTranslation { key, locale, text }`，并在 `SetLocale` 与预览启动时自动同步 `preview_vm` 语言。
   - WPF 编辑器切换到非默认语言（`en-US` / `ja-JP` / `de-DE`）时，检查器正文框标签自动显示 `[de-DE]` 等语言徽标，直接展示并编辑该语言译文（不覆盖默认原文，清空即恢复回退原文）；左侧剧本卡片流与右上角实时 GPU 预览舞台同步联动显示当前语言译文。
4. **示例工程四语剧本 (`examples/starlight-atelier/project.json`)**
   - 为《星穹画室》开篇标题、核心对白与分支选项补充地道英语、日语、德语译文，其余段落保持未配置以直观演示“缺省自动回退默认原文”。

## 验证结果
- `cargo fmt --all`：通过
- `cargo clippy --workspace --all-targets -- -D warnings`：0 警告通过
- `cargo test --workspace`：25/25 全部通过
- `cargo build -p avg-ffi` & `dotnet build apps/studio-win/AvgStudio.Win.csproj -warnaserror`：0 警告 0 错误通过
- `cargo build --release -p avg-player-desktop`：**7.24 MB**（`7,592,448` 字节）
