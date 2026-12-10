# 0014 — 原创全功能可玩 AVG《星穹画室 / Starlight Atelier》及运行时音效/语音/浮字演出补全

- **时间**：2026-12-10 16:04
- **执行者**：Antigravity
- **所属阶段**：Phase 11（自制视听资产 + 全功能示范作品生成）

## 变更动机
使用本编辑器及引擎完整生成一部流程精炼、覆盖编辑器核心功能的原创可玩视觉小说《星穹画室 / Starlight Atelier》，并在运行时打通 SE 音效、角色语音触发、画面漂浮标题与 60fps 连续粒子刷新。

## 核心改动清单
1. **运行时演出与音频通道补全（`avg-stage` / `avg-vm` / `avg-player-desktop` / `avg-schema`）**：
   - 在 `crates/avg-stage/src/lib.rs` 新增 `pending_sfx_uri`、`pending_voice_uri` 与 `audio_cue_seq`；在 `crates/avg-vm/src/lib.rs` 将 `AudioChannel::Se`、`AudioChannel::Voice` 与 `Dialogue.voice_uri` 路由至音频队列。
   - 在 `crates/avg-stage/src/renderer.rs` 补全 `StageState.floating_texts` 画面漂浮文字渲染。
   - 在 `crates/avg-player-desktop/src/main.rs` 接入 SE/语音叠加播放，并在启用环境粒子（如浮尘/萤火虫）时维持 60fps 连续帧动画刷新。
   - 为 `crates/avg-schema/src/blocks.rs` 的 `CameraFilterParams` 补充 `#[serde(default)]`，支持精简后处理滤镜 JSON。
2. **原创视听资产与《星穹画室》工程（`examples/starlight-atelier/`）**：
   - **2 张 1280×720 日系动画风背景 CG**：`assets/bg/atelier_dusk.png`（黄昏天文画室）、`assets/bg/observatory_night.png`（星空天文台）。
   - **2 张透明通道人物立绘**：`assets/characters/sora_calm.png`（平静）、`assets/characters/sora_happy.png`（微笑）。
   - **5 轨原创合成 WAV 音频**：`bgm_sunset.wav`（暖调钢琴和弦）、`bgm_starlight.wav`（星空八音盒）、`sfx_chime.wav`（铃铛提示音）、`sfx_sparkle.wav`（星光闪耀音效）、`voice_sora.wav`（语音提示音）。
   - **完整功能剧本（`project.json`）**：覆盖 `Scene`（`dissolve`/`iris_circle` 转场）、`FloatingText`、`Sound`（BGM/SE/Voice）、`Particle`（`dust_motes`/`fireflies`）、`PortraitStyleRule`、`CharacterStage`（远近缩放与站位切换）、`Camera`（暖色滤镜+缩放）& `ResetCamera`、`Curtain`（宽银幕黑边）、`SwitchDialogueStyle`、`Branch`、`SetVar`、`CallFragment` 与 `If` 双结局。
   - 更新 `apps/studio-win/State/StudioViewStore.cs` 启动时自动载入 `examples/starlight-atelier/project.json`。

## 验证结果
- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`：全部通过（**22/22 项测试全绿**，含新增的 `starlight_atelier_covers_full_editor_features_and_both_conditional_endings` 双结局与无头 GPU 渲染验证）。
- `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告、0 错误。
- `cargo build --release -p avg-player-desktop`：**6.61 MB**（`6,927,872` 字节）。
