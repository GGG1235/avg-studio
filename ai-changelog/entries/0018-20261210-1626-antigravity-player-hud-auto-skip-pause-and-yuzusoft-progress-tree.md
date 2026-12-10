# 0018 — 商业级 Galgame 播放器运行时：自动播放、快进已读/强快、暂停、隐藏 UI 与柚子社同款剧情进度树时空跳转

- **时间**：2026-12-10 16:26
- **执行者**：Antigravity
- **所属阶段**：Phase 13（引擎运行时商业化玩家交互套件）

## 变更动机
补齐商业视觉小说/Galgame 玩家标配的引擎级运行时交互功能（自动播放、已读快进、暂停、隐藏 UI 赏 CG，以及柚子社标志性的局内树状剧情进度树与时空跳转），且全部文案走 `avg-i18n` 零硬编码。

## 核心改动清单
1. **已读追踪与柚子社风格 Flowchart 时空跳转（`crates/avg-vm/src/lib.rs`）**：
   - 新增可跨周目序列化的 `GlobalPlayProgress`（`visited_blocks` 与 `visited_fragments`）。
   - 新增 `is_next_block_read()`（支撑“仅快进已读”且遇到未读剧情自动停下）、`build_progress_tree_nodes()`（BFS 自动排布章节进度树，未探索节点以多语言 `???` 隐藏剧透）与 `jump_to_visited_fragment()`（仅允许跳转至已到达节点，并压入 Rollback 帧）。
2. **底部快捷 HUD 工具条与全屏进度树 GPU 渲染（`crates/avg-stage`）**：
   - 在 `StageState` 新增 `ui_hidden`、`PlayerHudOverlay` 与 `ProgressTreeOverlay`，导出共享像素命中矩形函数 `compute_hud_button_rects` 与 `compute_progress_tree_node_rects`。
   - 渲染底部 7 键毛玻璃 HUD 工具条（`自动` / `快进` / `暂停` / `隐藏` / `进度树` / `快存` / `快读`）、顶部暂停状态徽标、以及全屏磨砂进度树弹层（含父子正交连线与当前/已解锁/未解锁三态卡片）。
   - 暂停态自动冻结舞台 `frame_counter`，令粒子与滤镜时间同步静止。
3. **独立播放器全量交互与跨周目进度落盘（`crates/avg-player-desktop`）**：
   - 接入 `avg-i18n` 双语词条，支持快捷键 `A`（自动播放 2.2s/句）、`S`（快进已读）/ 按住 `Ctrl`（强制快进 75ms/句）、`P`（暂停）、`H`/鼠标右键（隐藏 UI）、`F`（进度树弹层，点击已解锁节点立即跳转）、`F5`/`F9`（快存/快读）与滚轮 `Rollback`。
   - 自动读写 `saves/global_progress.json` 持久化已读与进度树解锁状态。

## 验证结果
- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`：全部 13 个 crate 零警告通过。
- `cargo test --workspace`：**23/23 项测试全绿**（含进度树解锁、未解锁拦截、已读判断与时空跳转断言，以及零硬编码扫描）。
- `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告、0 错误。
- `cargo build --release -p avg-player-desktop`：**6.68 MB**（`7,002,624` 字节，稳守 `< 10 MB` 性能红线）。
