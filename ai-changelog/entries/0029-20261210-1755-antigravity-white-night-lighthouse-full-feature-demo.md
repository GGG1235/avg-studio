# 0029 — 创作全功能原创 AVG Demo《白夜灯塔 / White Night Lighthouse》并修复 `SetVar` 全局变量遮蔽

- **时间**：2026-12-10 17:55
- **AI Agent**：Antigravity
- **里程碑**：Phase 20

## 背景与目标
基于最新版本的 `avg-studio` 引擎与编辑器，独立创作一套覆盖引擎全部新老特性的原创 AVG 示例工程 `examples/white-night-lighthouse/`（自制美术、3D 模型、动态 GIF、音频与四语剧本）。

## 核心变更
1. **自制全套原创 Demo 资产 (`examples/white-night-lighthouse/assets/`)**
   - **2 张 1280×720 动画风 CG**：`bg/workshop_sunset.png`（黄昏海崖灯塔工坊）、`bg/observatory_midnight.png`（星夜灯塔观星台）。
   - **3 套防溢色透明赛璐璐立绘**：`characters/mio_calm.png`、`characters/mio_smile.png`（灯塔守望少女「澪」）、`characters/ren_calm.png`（钟表匠「莲」）。
   - **2.5D / 动图 / 3D 进阶视觉资产**：`bg/mist_parallax.png`（透明海雾前景视差层）、`bg/lighthouse_beacon.gif`（16 帧旋转灯塔光束动态 GIF）、`3d/chrono_prism.glb`（带法线与 PBR 顶点色的八面体 3D 水晶棱镜模型）。
   - **6 轨 WAV 音频**：`audio/bgm_dusk_harbor.wav`、`bgm_starlit_tower.wav`、`sfx_chime.wav`、`sfx_prism.wav`、`voice_mio.wav`、`voice_ren.wav`。
2. **全特性覆盖剧情脚本 (`examples/white-night-lighthouse/project.json`)**
   - 涵盖 6 个叙事片段（`frag_main`、`frag_sub_prism_inspect` 子片段、`frag_route_repair`、`frag_route_signal`、`frag_ending_true`、`frag_ending_quiet`），完整串联 2D CG、2.5D 深度视差、实时 `.glb` 3D 模型、动态 GIF 循环背景、双立绘站位与焦点压暗、预设动作、滤镜缩放、电影宽银幕黑边、尘埃/萤火虫/飞雪粒子、时间轴演出段、NVL 全屏模式、条件分支与定制 `ui_skin`。
   - 内置 `en-US`、`ja-JP`、`de-DE` 完整剧本译文表（`script_translations`），并已注册至 Windows 编辑器欢迎页示例列表 (`apps/studio-win/State/StudioViewStore.cs`)。
3. **修复 `StoryBlock::SetVar` 全局持久化变量遮蔽 Bug (`crates/avg-vm/src/lib.rs`)**
   - 修复 `persistent_global: true` 时仅写入 `global_variables` 导致 `initial_variables` 中同名初始值遮蔽新值的 Bug，现在同步更新当前周目 `variables`。
4. **端到端集成测试 (`crates/avg-studio-core/tests/phase5_showcase_media_pipeline.rs`)**
   - 新增 `white_night_lighthouse_covers_2d_gif_25d_3d_and_multilingual_script`，实测校验资产 VRAM 审计零缺失、日/德剧本热切换、3D `.glb` 子片段调用、动态 GIF 分支、真结局路径与无头 GPU 渲染。

## 验证结果
- `cargo fmt --all`：通过
- `cargo clippy --workspace --all-targets -- -D warnings`：0 警告通过
- `cargo test --workspace`：**26/26 全部通过**
- `cargo build -p avg-ffi` & `dotnet build apps/studio-win/AvgStudio.Win.csproj -warnaserror`：0 警告 0 错误通过
- `cargo build --release -p avg-player-desktop`：**7.24 MB**（`7,592,448` 字节）
