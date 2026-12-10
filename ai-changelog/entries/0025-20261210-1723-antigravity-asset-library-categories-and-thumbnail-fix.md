# 0025 — 素材库升级分类筛选胶囊、类型角标与透明立绘预览修复

- **时间**：2026-12-10 17:23
- **AI Agent**：Antigravity
- **里程碑**：Phase 17

## 背景与问题
1. 编辑器素材库此前将音频、背景 CG、角色立绘全部混排展示，素材增多后难以快速查找。
2. 透明背景的角色立绘卡片背后会透出底层 `"character"` 占位文字，且采用 `UniformToFill` 容易裁切角色头部。

## 核心变更
1. **素材库分类筛选胶囊 (`apps/studio-win/State/StudioViewStore.cs`, `Views/MainWindow.xaml`, `Views/MainWindow.xaml.cs`)**
   - 顶部新增 4 个毛玻璃分类筛选胶囊：**全部 / 背景 CG / 角色立绘 / 音频**，实时显示各分类素材数量与珊瑚红选中态边框；默认按「背景 CG → 角色立绘 → 音频」稳定排序。
   - 新增 `KindBadge`（`CG` / `SPRITE` / `BGM` / `VOICE` / `SFX`）右上角暗色半透明类型角标，同时支持 `.webp` 缩略图识别。
2. **修复透明立绘预览瑕疵**
   - 有缩略图时自动隐藏占位文字（`PlaceholderVisibility = Collapsed`），彻底消除透明立绘背后透字问题。
   - 角色立绘缩略图采用 `Stretch.Uniform` 完整居中展示，背景 CG 保持 `Stretch.UniformToFill` 铺满。
3. **四语国际化零硬编码 (`i18n/locales/{zh-CN,en-US,ja-JP,de-DE}.json`)**
   - 同步新增 `assets.cat_all`、`assets.cat_bg`、`assets.cat_character`、`assets.cat_audio`，切换语言时分类胶囊即时刷新。

## 验证结果
- `cargo test -p avg-i18n -p avg-studio-core`：全部通过（含四语键对齐与零硬编码中文扫描）
- `cargo build -p avg-ffi` & `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告 0 错误通过
- 实机启动 `AvgStudio.Win.exe` 验证运行正常（零 stderr、零崩溃）。
