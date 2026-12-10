# 0012 — 修复 Windows 顶栏双组窗口按钮、右对齐漂移及舞台标题栏拥挤问题

- **时间**：2026-12-10 15:51
- **执行者**：Antigravity
- **所属阶段**：Phase 9 UI 精修

## 问题定位与修复
1. **双组最小化/最大化/关闭按钮及未贴齐右上角**：
   - 根因：顶部栏此前使用默认 `LastChildFill="True"` 的 `<DockPanel>`，导致右侧操作区被拉伸左偏；同时 `<Window>` 未设 `WindowStyle="None"`，令 Windows 11 DWM 在最右上角额外绘出了一组幽灵系统按钮。
   - 修复：将顶栏改为三列 `<Grid>`（`Auto / * / Auto`）令右侧胶囊与窗口按钮严格贴齐右上角、中间保留自由拖拽区；设置 `WindowStyle="None"` 彻底消除系统幽灵按钮，并将字符 `— / □ / ✕` 替换为锐利的 1px 矢量 `Path` / `Rectangle` 图标。
2. **舞台预览顶栏窄屏防挤占**：
   - 将舞台预览标题栏改为双列 `<Grid>` 并对标题启用 `TextTrimming="CharacterEllipsis"`，避免与右侧播放控制按钮碰撞。

## 验证结果
- `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告、0 错误。
- 实机启动 `AvgStudio.Win.exe` 验证：`HasExited=False`，窗口句柄正常创建（`MainWindowHandle=2297430`）。
