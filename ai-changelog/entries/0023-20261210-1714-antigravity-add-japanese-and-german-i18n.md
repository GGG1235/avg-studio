# 0023 — 全链路新增日语（`ja-JP`）与德语（`de-DE`）内置多语言支持

- **时间**：2026-12-10 17:14
- **AI Agent**：Antigravity
- **里程碑**：Phase 17

## 背景与目标
在既有 `zh-CN` / `en-US` 双语底座之上，扩展内置**日语（`ja-JP`）**与**德语（`de-DE`）**完整译文，并打通共享内核、独立游戏播放器、Windows WPF 编辑器与 macOS SwiftUI 壳的四语即时热切换。

## 核心变更
1. **新增四语完整词典 (`i18n/locales/ja-JP.json`, `i18n/locales/de-DE.json`, `zh-CN.json`, `en-US.json`)**
   - 依据视觉小说 / Galgame 原生术语（如 `はじめから / つづきから / バックログ / コンフィグ` 与 `Neues Spiel / Fortsetzen / Dialogverlauf / Einstellungen`）补全全部 225 条词条，并与 `zh-CN` 保持 100% 键值与占位符对齐。
   - 新增 `menu.language.ja_jp`、`menu.language.de_de`，并更新语言切换按钮文案清晰显示当前语言。
2. **共享 i18n 内核四语编译期嵌入 (`crates/avg-i18n/src/lib.rs`)**
   - 新增 `JA_JP_LOCALE`、`DE_DE_LOCALE`、`BUILTIN_LOCALES` 及轮换辅助函数 `next_builtin_locale`（按 `zh-CN -> en-US -> ja-JP -> de-DE` 顺序热切换）。
   - 升级单元测试 `defaults_to_zh_cn_and_switches_at_runtime` 与 `builtin_locales_maintain_exact_key_parity`，强制校验全部 4 套内置语言包零缺键、零多键。
3. **播放器与双原生编辑器壳全链路接入**
   - 独立播放器 (`crates/avg-player-desktop/src/main.rs`)：系统设置页语言按钮接入 `avg_i18n::next_builtin_locale`，点击即可在四语间即时热切换并自动持久化到 `saves/player_settings.json`。
   - Windows WPF 编辑器 (`apps/studio-win/State/StudioViewStore.cs`, `Views/MainWindow.xaml`, `Views/MainWindow.xaml.cs`)：顶栏快捷语言按钮支持四语轮换，菜单栏「界面语言」新增「日本語 (ja-JP)」与「Deutsch (de-DE)」直选入口。
   - macOS SwiftUI 编辑器 (`apps/studio-mac/Sources/StudioMac/StudioMacApp.swift`)：原生菜单栏「界面语言」同步新增 `ja-JP` 与 `de-DE` 切换按钮。

## 验证结果
- `cargo fmt --all`：通过
- `cargo clippy --workspace --all-targets -- -D warnings`：0 警告通过
- `cargo test --workspace`：24/24 全部通过（含四语严格键对齐与零硬编码中文扫描）
- `cargo build -p avg-ffi` & `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告 0 错误通过
- `cargo build --release -p avg-player-desktop`：**6.78 MB**（`7,107,584` 字节）
