# 0035 — 检查器新增独立「译文语种」选择器（不切换编辑器界面语言即可配置任意语种译文，含分支选项译文）

- **时间**：2026-12-10 18:36
- **AI Agent**：Antigravity
- **里程碑**：Phase 23

## 背景与目标
支持创作者在保持编辑器界面为自己熟悉语言（如简体中文）的同时，直接在检查器中选择任意目标语种（内置 `default` / `en-US` / `ja-JP` / `de-DE` 或直接键入任意自定义语种代码如 `ko-KR` / `fr-FR`）为对话、旁白、浮字及分支选项配置多语言译文；未配置时自动回退显示默认原文。

## 核心变更
1. **解耦编辑器界面语言与剧本译文编辑语种 (`apps/studio-win/State/StudioViewStore.cs`)**
   - 新增可编辑选项集 `ScriptLocaleOptions` 与绑定属性 `ScriptEditLocale`（默认 `"default"`，且加载工程时自动吸纳 `script_translations` 中已有的自定义语种代码）。
   - `ApplyInspectorChanges()` 在 `ScriptEditLocale != "default"` 时：
     - 对 `dialogue`/`narration`/`floatingText` 写入 `script_translations[ScriptEditLocale][blockId]`；
     - 对 `branch` 逐条写入 `script_translations[ScriptEditLocale]["{blockId}#opt{i}"]`，同步保留选项跳转目标与条件标志，绝不覆盖原文。
   - `ParseBlockRow` 与 `LoadBranchOptionsForSelected` 实时按 `EffectiveScriptLocale` 预览对应译文（缺省回退原文）。
2. **检查器「译文语种」可编辑下拉框 (`apps/studio-win/Views/MainWindow.xaml`)**
   - 在正文框上方右侧嵌入 `ScriptEditLocale` 可编辑 `ComboBox`，与编辑器界面语言完全独立。
3. **四语词典对齐 (`i18n/locales/{zh-CN,en-US,ja-JP,de-DE}.json`)**
   - 同步新增 `inspector.field.script_locale`。

## 验证结果
- `cargo test -p avg-i18n -p avg-studio-core`：全部通过（四语严格键对齐 + 零硬编码扫描）
- `cargo build -p avg-ffi` & `dotnet build apps/studio-win/AvgStudio.Win.csproj -warnaserror`：0 警告 0 错误
- 实机启动 `AvgStudio.Win.exe`：`RUNNING_OK`、`STDERR_CLEAN`。
