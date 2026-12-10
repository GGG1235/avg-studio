# 0006 — Phase 5 真实媒体管线（256 MB LRU GPU 纹理池 + 跨平台原生音频播放 + 可玩示例工程）

- **时间**：2026-12-10 15:07
- **执行者**：Antigravity
- **所属阶段**：Phase 5（真实媒体渲染与可玩示例闭环）

## 变更动机
在 M1–M4 完成全量架构与功能闭环后，进一步打通真实媒体资产的运行时加载链路：让 `wgpu` 舞台支持真实 PNG/JPEG/WebP 贴图解码与受控 256 MB 显存 LRU 缓存，让 `avg-audio` 具备零每帧堆分配的三轨混音器与跨平台声卡直出能力，并在仓库中提供一个开箱即玩的 `examples/showcase-galgame` 完整示例工程供独立播放器直接运行与端到端验证。

## 核心改动清单
1. **GPU 256 MB 显存 LRU 纹理池与真实贴图渲染（`crates/avg-stage`）**：
   - 新增 `crates/avg-stage/src/texture_cache.rs`：接入 `image`（仅启用 `png`/`jpeg`/`webp` 解码特性），实现默认 256 MiB 显存上限的 `GpuTextureCache`（按槽位索引零堆分配命中、超限自动 LRU 淘汰）。
   - 更新 `crates/avg-stage/src/pipeline.rs` 与 `crates/avg-stage/src/renderer.rs`：复用现有 `stage.wgsl` 着色器，新增有序绘制批次 `StageDrawRun`（`AtlasBatch` 与 `TexturedQuad`），支持背景、视差层与立绘按原始宽高比渲染真实 GPU 纹理并保留说话人压暗/高亮与 22 参数后处理兼容；未加载贴图时无感退回占位色块。
   - 在 `crates/avg-stage/src/lib.rs` 新增无头 GPU 像素断言测试 `headless_wgpu_decodes_png_renders_textured_stage_and_enforces_lru_vram_budget`。
2. **零每帧分配三轨音频混音器与原生声卡输出（`crates/avg-audio`）**：
   - 新增 `crates/avg-audio/src/playback.rs`：实现 `AudioMixer`（44.1 kHz 立体声、线性插值重采样、BGM `Intro + Loop` 采样级无缝循环、语音与音效叠加防削波）及基于 `tinyaudio` 的 `DesktopAudioPlayer`（Windows WASAPI / macOS CoreAudio 直出，无声卡环境静默降级）。
   - 新增混音与无缝循环回绕单元测试 `audio_mixer_respects_intro_loop_marker_and_overlays_voice_without_clipping`。
3. **独立播放器媒体流式接入（`crates/avg-player-desktop`）**：
   - 更新 `crates/avg-player-desktop/src/main.rs`：同时支持 `--pak <game.avgpak>`（加密包零落盘流式读取贴图与音频）与 `--project <dir>`（开发期目录直连预览）；舞台切换时自动按需上传纹理至 256 MB GPU 缓存并同步 BGM 播放状态。
4. **开箱即玩示例工程与端到端集成测试**：
   - 新增 `examples/showcase-galgame/`（含 `project.json`、`assets/bg/dusk_campus.png`、`assets/bg/starlight_rooftop.png`、`assets/characters/makoto_smile.png`、`assets/audio/starlight_bgm.wav`）。
   - 新增 `crates/avg-studio-core/tests/phase5_showcase_media_pipeline.rs`，端到端验证示例工程解析、静态零缺失与显存 SLA 审计、`.avgpak` 打包重挂载、真实 PNG 无头 GPU 渲染以及 WAV 口型生成与立体声混音。

## 验证结果
- `cargo fmt --all -- --check`：通过（0 差异）。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过（全部 12 个 crate，0 警告）。
- `cargo test --workspace`：通过（**21/21 项测试全绿**，含 `i18n_no_hardcoded_ui` 零硬编码扫描与 Phase 5 端到端测试）。
- `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：通过（0 警告、0 错误）。
- `cargo build --release -p avg-player-desktop`：通过，独立发布版可执行文件体积为 **6.48 MB**（`6,796,288` 字节，远低于 `< 10 MB` 性能红线）。
- `apps/studio-mac`：当前宿主机为 Windows，待在 macOS 环境执行 `swift build --package-path apps/studio-mac` 复验。
