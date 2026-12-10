# 0022 — 引擎运行时核心升级：商业标题画面、6 槽位可视化存读档、60fps 逐字打字机与 BGM 平滑淡入淡出

- **时间**：2026-12-10 17:08
- **AI Agent**：Antigravity
- **里程碑**：Phase 16

## 背景与目标
围绕引擎运行时本身（`avg-audio` / `avg-stage` / `avg-player-desktop`）补齐商业 Galgame 的四项核心体验闭环：
1. 切歌/停歌时平滑淡入淡出，消除硬切咔嗒爆音；
2. 正式主标题画面（Title Screen），启动即呈现背景 CG 与主菜单，而非直接硬切入第一句台词；
3. 6 槽位可视化存档/读档网格（Save/Load Grid），替代单一快存槽位；
4. 真实 60fps 逐字打字机揭示（含文字速度可调 + 点击先补全再推进）。

## 核心变更
1. **音频引擎 BGM 平滑淡入淡出交叉渐变 (`crates/avg-audio/src/playback.rs`, `crates/avg-audio/src/lib.rs`)**
   - 在 `AudioMixer` 中新增 `bgm_fade_in`（约 120 ms 淡入）与 `fading_out_bgm`（约 300 ms 淡出），全程零每帧堆分配；切歌或停歌时自动交叉渐变消除爆音。
   - 新增单元测试 `bgm_crossfade_ramps_smoothly_without_hard_cut_clicks`。
2. **主标题画面与 6 槽位存读档 GPU 弹层 (`crates/avg-stage/src/lib.rs`, `crates/avg-stage/src/renderer.rs`)**
   - 新增 `TitleScreenOverlay`、`SaveLoadOverlay`、`SaveSlotCard` 及共享命中布局函数 `compute_title_button_rects`、`compute_save_load_rects`。
   - 渲染器新增 Section 10（主标题画面：背景暗角 + 标题卡片 + 5 项毛玻璃菜单）与 Section 11（2×3 共 6 张毛玻璃存读档卡片 + 保存/读取模式切换页签 + 关闭按钮），并升级 Section 12 系统设置弹层至 5 行数值调节（新增「文字显示速度」）。
   - 全部文字严格走 `push_sized_clipped_text` 框内裁剪。
3. **播放器运行时完整闭环 (`crates/avg-player-desktop/src/main.rs`)**
   - **标题画面闭环**：启动默认进入标题画面（背景自动渲染项目首张 CG 与粒子）；支持「开始新游戏 / 继续游玩（自动恢复最新存档）/ 读取存档 / 系统设置 / 退出游戏」；通关或设置页点击「返回标题」均可平滑回到主标题。
   - **6 槽位可视化存读档**：持久化至 `saves/slot_1.json`..`slot_6.json`，卡片展示槽位号、所在片段名、台词摘要与 UTC 时间戳；HUD 按钮及快捷键 `V`/`B` 直接打开，同时保留 `F5`/`F9` 一键快存快读。
   - **60fps 逐字打字机**：`PlayerSettings` 新增 `text_speed_cps`（默认 42 cps，可在设置页 15–100 cps 调节）；未播完时点击/空格/回车先瞬间补全整句，播完后再次点击才推进下一句；快进模式自动全显，自动播放会等待打字机播完后再计时。
4. **双语国际化严格对齐 (`i18n/locales/zh-CN.json`, `i18n/locales/en-US.json`)**
   - 同步新增 16 组中英键值，零硬编码。

## 验证结果
- `cargo fmt --all`：通过
- `cargo clippy --workspace --all-targets -- -D warnings`：0 警告通过
- `cargo test --workspace`：24/24 全部通过
- `cargo build -p avg-ffi` & `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告 0 错误通过
- `cargo build --release -p avg-player-desktop`：**6.75 MB**（`7,081,984` 字节）
