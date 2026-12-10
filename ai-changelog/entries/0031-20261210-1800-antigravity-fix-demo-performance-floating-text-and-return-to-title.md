# 0031 — 修复《白夜灯塔》Demo 实机通关链路的三处运行时问题（浮字叠加 / `PerformanceSegment` 推进 / `ReturnToEntry` 返回标题）

- **时间**：2026-12-10 18:00
- **AI Agent**：Antigravity
- **里程碑**：Hotfix

## 问题定位与修复
1. **漂浮文字叠加残留 (`crates/avg-vm/src/lib.rs`)**
   - `StoryBlock::Scene` 与 `StoryBlock::FloatingText` 执行前现自动清空旧的 `stage.floating_texts`，避免跨场景/跨片段切换时多条漂浮标题叠在同一位置。
2. **时间轴演出段卡住不推进 (`crates/avg-player-desktop/src/main.rs`)**
   - 在主循环 `about_to_wait` 接入 `vm.tick_performance(dt_ms)`，演出段播完后自动调用 `advance_story_or_restart()` 衔接下一句台词。
3. **`ReturnToEntry` 未返回主标题 (`crates/avg-player-desktop/src/main.rs`)**
   - `advance_story_or_restart()` 同步处理 `VmStepOutcome::ReturnedToTitle | VmStepOutcome::Finished`，结局结束平滑回到标题画面。
4. **清理示例初始存档 (`examples/white-night-lighthouse/saves/`)**
   - 移除调试期生成的 `saves/global_progress.json`，确保新玩家从零解锁体验。

## 验证结果
- `cargo clippy --workspace --all-targets -- -D warnings`：0 警告；`cargo test --workspace`：26/26 全部通过
- 实机启动 `target\release\avg-player-desktop.exe --project examples\white-night-lighthouse`：`PLAYER_OK`，零 stderr 报错。
