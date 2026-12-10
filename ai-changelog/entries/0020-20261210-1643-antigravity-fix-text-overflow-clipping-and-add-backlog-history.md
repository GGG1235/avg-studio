# 0020 — 根治全场景文字超框（多字号排版 + 严格框内裁剪）并新增局内历史对话回看（Backlog）

- **时间**：2026-12-10 16:43
- **执行者**：Antigravity
- **所属阶段**：Phase 14 排版与玩家回看补全

## 问题根因与变更动机
1. **HUD 按钮文字超框与 `进度树` 截断**：`TypographyAtlas` 此前全局写死 `28px/38px` 大字号，导致 `32px` 高的底部 HUD 胶囊、角色名牌、浮字标题与进度树卡片均存在纵向或横向溢出风险。
2. **缺失局内历史对话回看（Backlog）**：补齐商业 Galgame 标配的可滚动历史台词回看弹层。

## 核心改动清单
1. **分容器精细字号 + 全量严格框内裁剪（`crates/avg-stage/src/typography.rs` & `renderer.rs`）**：
   - 新增 `shape_ephemeral_sized_into` 与 `push_sized_clipped_text`：支持按容器显式指定字号/行高、可选水平居中，并在字形发射阶段严格按目标矩形 `[x, y, w, h]` 做像素级裁剪，彻底杜绝任何面板文字越界：
     - 底部 HUD 胶囊：`14.5px` 居中（高度 30px、宽度 68–90px）；
     - 悬浮角色名牌：`17px` 居中（高度 34px、按字数自适应宽度）；
     - 对话框正文：`24px / 34px`（上移至 `66%` 留出与底部 HUD 间距，严格裁剪在框内）；
     - 分支卡片：`20px`；漂浮标题：`19px` 动态宽度居中；进度树节点：`16px`；历史回看：`16.5px` / 名牌 `13.5px`。
2. **局内历史对话回看（Backlog）全链路接入（`avg-vm` / `avg-stage` / `avg-player-desktop`）**：
   - `StoryVm` 自动记录最近 200 条台词与旁白至 `dialogue_history`；
   - `StageGpuRenderer` 渲染全屏磨砂历史对话卡片列表（带角色名牌与滚轮翻页偏移）；
   - `avg-player-desktop` 底部 HUD 新增 `历史` 按钮（快捷键 `L`），支持滚轮上下滚动浏览、按 `L` / `Esc` / 左键 / 右键关闭。
- 同步补齐 `i18n/locales/{zh-CN,en-US}.json` 新增 3 条双语词条。

## 验证结果
- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`：13 个 crate 零警告通过。
- `cargo test --workspace`：**23/23 项测试全绿**（含零硬编码扫描）。
- `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告、0 错误。
- `cargo build --release -p avg-player-desktop`：**6.70 MB**（`7,029,248` 字节）。
