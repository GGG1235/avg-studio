# 0019 — 游戏内 SDF 抗锯齿圆角毛玻璃 UI 美化、独立悬浮名牌与可视化皮肤自定义面板

- **时间**：2026-12-10 16:37
- **执行者**：Antigravity
- **所属阶段**：Phase 14（游戏内 UI 视觉美化与可视化皮肤定制）

## 变更动机
消除此前游戏内对话框、选项卡片与 HUD 按钮的直角硬边感，让游戏内 UI 具备圆角抗锯齿毛玻璃与独立悬浮角色名牌的商业级质感，并允许作者直接在编辑器内实时自定义配色、底色、透明度与圆角半径并随工程保存。

## 核心改动清单
1. **SDF 抗锯齿圆角毛玻璃着色器（`crates/avg-stage/src/stage.wgsl` & `renderer.rs`）**：
   - 新增 `mode = 4.0` 程序化 SDF 圆角毛玻璃面板（零额外纹理、零额外管线），内置抗锯齿圆角裁剪、顶部微光渐变与 1.5px 玻璃边缘高光描边。
   - 重绘对话框：拆出位于左上角上方的**独立悬浮角色名牌胶囊**、正文内缩排版、顶部强调色细光线与右下角呼吸推进提示光点；同步美化分支卡片、底部 HUD 胶囊、漂浮标题与进度树节点。
2. **可持久化自定义皮肤契约（`avg-schema` / `avg-vm` / `avg-studio-core`）**：
   - 在 `Project` 与 `StageState` 新增 `InGameUiSkin`（`accent_hex`、`dialogue_bg_hex`、`dialogue_opacity`、`text_hex`、`corner_radius_px`、`hud_visible`），并新增 `EditorCommand::UpdateInGameUiSkin` 实时刷新预览舞台并随 `project.json` 保存。
3. **Windows 编辑器「游戏 UI 皮肤」实时定制面板（`apps/studio-win` + `i18n/locales/`）**：
   - 新增第 5 个标签页 `游戏 UI 皮肤`：提供 6 种一键强调色色块（珊瑚红/蔚蓝/樱粉/翡翠/琥珀/紫罗兰）、4 套磨砂底色预设（深曜石/暮夜蓝/暖咖啡/浅磨砂白）、实时透明度滑块与圆角半径滑块（0–28px），拖动即时在 16:9 GPU 舞台所见即所得。

## 验证结果
- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`：13 个 crate 零警告通过。
- `cargo test --workspace`：**23/23 项测试全绿**（含零硬编码扫描与无头 GPU 渲染测试）。
- `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告、0 错误；实机启动验证 `HasExited=False`（`MainWindowHandle=4391274`）。
- `cargo build --release -p avg-player-desktop`：**6.69 MB**（`7,019,008` 字节）。
