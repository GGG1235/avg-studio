# 0032 — 新增 5 分钟+ 全特性长流程原创 Demo《钟楼回响 / Echoes of the Clocktower》

- **时间**：2026-12-10 18:20
- **AI Agent**：Antigravity
- **里程碑**：Phase 21

## 背景与目标
为全面压测引擎在多幕剧情、多角色同框、多对话框样式切换、条件/锁定选项、多套 3D/GIF/视差资产与三大结局下的完整表现，新增一款单周目 5 分钟+ 流程的原创 AVG Demo `examples/echoes-of-clocktower/`。

## 核心变更
1. **自制长流程原创美术、3D 与音频资产 (`examples/echoes-of-clocktower/assets/`)**
   - **3 张 1280×720 动画风 CG**：`academy_courtyard_dusk.png`、`clocktower_gear_room.png`、`bell_deck_aurora.png`。
   - **3 位主角、4 套防溢色透明立绘**：艾琳双表情（`erin_calm.png` / `erin_happy.png`）、诺亚（`noah_calm.png`）、希尔薇（`sylvie_calm.png`）。
   - **进阶视差 / 动图 / 双 3D `.glb` 模型**：`dust_rays_parallax.png`（光束视差层）、`pendulum_clock.gif`（24 帧摆钟循环动图）、`astrolabe_ring.glb`（三环嵌套天体浑仪）、`resonance_core.glb`（双层水晶共振核心）。
   - **9 轨 WAV 音频**：3 首不同调性循环 BGM + 3 个音效 + 3 位主角差异化提示语音。
2. **8 片段三结局 5 分钟+ 剧情脚本 (`examples/echoes-of-clocktower/project.json`)**
   - 完整串联序章庭院 → 拱廊（`comic_bubble`）/ 石梯（`handwritten_note` + 复古胶片滤镜）双线 → 齿轮大厅（希尔薇登场 + `CallFragment` 3D 浑仪检视 + `PerformanceSegment` + 摆钟 GIF + 电影黑边 `cinematic_centered`）→ 含 `visible_if_flag` 与 `required_flag` 的三分支抉择 → 三大结局（普通结局 / 蓝图隐藏结局 / 极光三主角真结局 + `full_screen_nvl` + `ReturnToEntry`）。
   - 内置四语核心译文，并已置顶注册至 Windows 编辑器欢迎页示例列表 (`apps/studio-win/State/StudioViewStore.cs`)。
3. **端到端全路线自动化测试 (`crates/avg-studio-core/tests/phase5_showcase_media_pipeline.rs`)**
   - 新增 `echoes_of_clocktower_5min_full_feature_demo_works`，自动走通序章 → 螺旋石梯 → 3D 子片段 + 时间轴演出 → 条件全解锁 3 选项 → 3D 共振核心 + 真结局返回主标题全链路。

## 验证结果
- `cargo fmt --all`：通过
- `cargo clippy --workspace --all-targets -- -D warnings`：0 警告通过
- `cargo test --workspace`：**27/27 全部通过**
- `dotnet build apps/studio-win/AvgStudio.Win.csproj -warnaserror`：0 警告 0 错误通过
- 实机启动 `target\release\avg-player-desktop.exe --project examples\echoes-of-clocktower`：`PLAYER_OK`，零 stderr 报错。
