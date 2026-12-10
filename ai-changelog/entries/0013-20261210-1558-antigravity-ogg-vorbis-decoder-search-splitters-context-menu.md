# 0013 — 接入纯 Rust OGG Vorbis 音频解码、剧本实时搜索过滤、可拖拽毛玻璃分栏与右键菜单

- **时间**：2026-12-10 15:58
- **执行者**：Antigravity
- **所属阶段**：Phase 10（音频格式补全与编辑器高阶交互打磨）

## 变更动机
1. 视觉小说正式工程普遍使用高压缩比的 `.ogg`（OGG Vorbis）作为 BGM 与配音格式，需要与 `.wav` 一样原生零外部依赖直接流式解码播放。
2. 长篇章节动辄数百至数千条积木，编辑器需要即时关键词搜索过滤、可自由拖拽调节比例的分栏分隔条、激活片段高光与右键快捷菜单。

## 核心改动清单
1. **纯 Rust OGG Vorbis 解码与统一容器自动探测（`avg-audio` + `avg-player-desktop`）**：
   - 引入纯 Rust 零 C 依赖的 `lewton`，在 `crates/avg-audio/src/lib.rs` 新增 `decode_ogg_vorbis` 与 `decode_audio_auto`（自动识别 `RIFF/WAVE` 与 `OggS` 魔数）。
   - 更新 `DesktopAudioPlayer`（`play_bgm_bytes` / `play_voice_bytes` / `play_sfx_bytes`）与 `avg-player-desktop`，支持 `.wav` 与 `.ogg` 无缝流式播放。
2. **Windows WPF 编辑器高阶交互优化（`apps/studio-win` + `i18n/locales/`）**：
   - **实时剧本关键词过滤**：在 `StudioViewStore.cs` 与 `MainWindow.xaml` 新增 `BlockSearchQuery`，支持按台词正文、说话人与积木类型零延迟过滤。
   - **自由拖拽分栏**：新增横向（剧本流 vs 舞台区）与纵向（舞台预览 vs 标签抽屉）`GridSplitter`，悬浮时呈现珊瑚红微光。
   - **激活片段高光与右键菜单**：当前编辑的剧本片段胶囊带珊瑚红描边高光；剧本卡片列表接入磨砂暗黑右键上下文菜单（从此处预览 / 删除）。
   - 全部新增文案同步录入 `i18n/locales/zh-CN.json` 与 `i18n/locales/en-US.json`。

## 验证结果
- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`：全部通过（21/21 全绿）。
- `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告、0 错误。
- 实机启动 `AvgStudio.Win.exe` 验证：`HasExited=False`，窗口句柄正常创建（`MainWindowHandle=2953218`）。
- `cargo build --release -p avg-player-desktop`：含 OGG Vorbis + PNG/JPEG/WebP + DX12 `wgpu` + WASAPI 混音的独立发布版仅 **6.61 MB**（`6,927,360` 字节，远低于 `< 10 MB` 红线）。
