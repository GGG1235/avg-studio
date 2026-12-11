# AVG Studio

新一代跨平台视觉小说 / Galgame / 互动叙事创作工坊与高性能运行时引擎。

采用 **“厚 Rust 公用内核（Headless Core）+ 薄双平台原生外壳（Windows C# / macOS Swift）”** 架构，实现毫秒级冷启动、跨操作系统像素级一致的排版与滤镜演出、四语实时热切换（默认 `zh-CN`），以及 **7.24 MB**（`< 10 MB`）原生独立加密游戏播放器。

## 核心亮点

- **商业级独立游戏运行时（`avg-player-desktop`，Release 7.24 MB）**
  - **完整游戏闭环**：主标题画面（开始新游戏 / 继续游玩 / 读档 / 设置 / 退出）、6 槽位可视化存读档网格（`slot_1..6.json`）+ `F5`/`F9` 快存快读、60fps 逐字打字机（支持 15–100 cps 调节与点击先补全再推进）。
  - **Galgame 标配交互**：底部 SDF 毛玻璃 HUD、自动播放（`A`）、快进已读 / 按住 `Ctrl` 强制快进（`S`/`Ctrl`）、暂停（`P`）、隐藏对话框（`H`/右键）、可滚轮翻页的历史对话回看（Backlog，`L`）、柚子社风格可点击时空跳转剧情进度树（`F`），以及带音量/自动间隔/文字速度/四语热切的系统设置菜单（`Esc`/`O`）。
- **多维度硬件加速舞台（`avg-stage`，默认纯 2D 零开销 + 三路线按需进阶）**
  - **基础 2D**：256 MB 显存受控 LRU 纹理池（PNG/JPEG/WebP）、`cosmic-text` 严格框内裁剪排版、22 参数 WGSL 滤镜与 55 种规则遮罩转场、SDF 抗锯齿圆角毛玻璃游戏内 UI 与可自定义皮肤（`InGameUiSkin`）。
  - **动态循环图**：纯 Rust 解码多帧 GIF / APNG（含透明通道）作为动态背景或立绘。
  - **2.5D 透视舞台**：支持多层视差 `parallax_layers`、`z_depth` 景深视差与 Live2D 风格柔和呼吸动效。
  - **原生 `wgpu` 实时 3D**：内置 `.glb` / `.gltf` 网格解析与 `Depth32Float` 深度缓冲渲染管线，支持 3D 场景叠加与鼠标视差联动。
- **三轨低延迟软件混音（`avg-audio`）**
  - 支持 WAV 与纯 Rust OGG Vorbis（`lewton`）解码、BGM 采样级 `Intro + Loop` 循环点与零堆分配平滑淡入淡出交叉渐变（Crossfade），以及 50 FPS 离线 `.lipsync` 口型包络。
- **双语/四语全链路国际化（UI + 剧本正文）**
  - 内置 **简体中文（`zh-CN`）、English（`en-US`）、日本語（`ja-JP`）、Deutsch（`de-DE`）** 四套严格键对齐词典，支持编辑器与游戏内一键热切换。
  - 支持 `Project.script_translations` 按语言配置剧本台词/旁白/浮字/分支选项译文，未配置时自动回退默认原文；可在 WPF 检查器切换语言后直接编辑对应译文。
- **现代化原生桌面编辑器 + AI MCP 协作**
  - **Windows / macOS 双平台原生工作台完全对齐**：Windows 11 DWM Acrylic/Mica 与 macOS AppKit `NSVisualEffectView` 原生毛玻璃双外观工作台；内置启动欢迎页（新建空白项目 / 打开项目 / 历史与示例工程列表）、可缩放/平移/全屏的贝塞尔叙事地图、3×5 距离站位矩阵、按分类筛选的实时缩略图素材库、多语言剧本译文编辑器、游戏 UI 皮肤实时预览面板，以及外部修改热重载。
  - **零代码创作者闭环与多平台一键导出**：支持 `+ 新建片段`、可视化分支选项与跳转编辑、检查器独立「译文语种」下拉框（无需切换编辑器界面语言即可编辑四语或自定义语种译文）；支持一键导出 Windows 独立桌面版（`<游戏名>.exe + game.avgpak`）、零依赖自包含 HTML5 Web 试玩版（`index.html + assets/`，本地双击 `file://` 或静态托管即可直接游玩）与 macOS `.app` Bundle。
  - **Windows 安装包（v0.4.0）**：可在 [GitHub Releases (`v0.4.0`)](https://github.com/GGG1235/avg-studio/releases/tag/v0.4.0) 下载轻量绿色发布包 `AVG-Studio-v0.4.0-win-x64.zip`（约 6.65 MB，内置 Release 版 `avg_ffi.dll` 与 `avg-player-desktop.exe`；运行编辑器需预先安装 [.NET 9 Desktop Runtime (x64)](https://dotnet.microsoft.com/download/dotnet/9.0)，导出的独立游戏 `<游戏名>.exe + game.avgpak` 为纯原生 Rust 程序，玩家运行无需安装 .NET）。
  - **macOS 安装包**：可在 [GitHub Releases (`v0.1.0-mac`)](https://github.com/GGG1235/avg-studio/releases/tag/v0.1.0-mac) 直接下载 `AVG-Studio-macOS-arm64.dmg`（9.1 MB 自包含 `AVG Studio.app`）。
  - 内置标准 stdio `avg-mcp-server`（JSON-RPC 2.0，9 项工具 + 2 项资源），支持 Claude Desktop / Cursor / Codex / Antigravity 直接读写剧本并一键复制配置。

## 架构文档与 AI 协作入口

- **AI Agent 主控工程规范（必读）**：[`docs/SPEC-MASTER-PROMPT.md`](docs/SPEC-MASTER-PROMPT.md)
- **产品与技术架构企划书（中文）**：[`docs/PROPOSAL-ZH.md`](docs/PROPOSAL-ZH.md)
- **AI 变更记录与交接台账（每次修改必读必写）**：[`ai-changelog/INDEX.md`](ai-changelog/INDEX.md)

## 仓库目录结构

- `ai-changelog/`：多 AI Agent 协作修改台账（只追加、不覆盖）
- `i18n/locales/`：全局唯一四语词典源（`zh-CN.json`、`en-US.json`、`ja-JP.json`、`de-DE.json`）
- `crates/`：Rust 公用核心层（13 个零警告 Crate）
  - `avg-i18n`：四语内置词典加载、占位符格式化、轮换热切换与回退引擎
  - `avg-schema`：28 种指令积木、Visual UI、11 大系统槽位、自定义游戏 UI 皮肤、多语言剧本译文表与边界校验契约
  - `avg-vfs`：`Zstd` 压缩 + `ChaCha20-Poly1305` 分块 AEAD 加密 `.avgpak` 虚拟文件系统与 `BLAKE3` 块级去重
  - `avg-vm`：确定性剧本虚拟机、`CallFragment` 调用栈、`PerformanceSegment` 时间轴、跨周目已读/进度树与 COW Rollback 快照栈
  - `avg-stage`：`wgpu` 2D/2.5D/GIF/3D(`.glb`) 渲染管线、256 MB LRU 纹理池、SDF 毛玻璃 UI、柔光粒子与 `cosmic-text` 防超框排版
  - `avg-database`：10 种创作者友好列类型的可视化游戏数据库与确定性权重日程事件池
  - `avg-audio`：WAV/OGG 解码、3 轨零分配软件混音器（含 BGM Crossfade）、采样级循环点与 50 FPS `.lipsync` 生成器
  - `avg-ai`：中/日/英混合台词离线配音自动对齐引擎与结构化 MCP 创作清单导出
  - `avg-ext-host`：强制 `internal.*` 保留前缀隔离与独立存档切片的沙箱化扩展宿主
  - `avg-studio-core`：无头编辑器内核（CQRS `EditorCommand`、SQLite CAS 时光机、Excel CSV/MD 双向同步、BFS 流程图诊断与跨平台离线导出）
  - `avg-ffi`：面向 C# 与 Swift 的 C-ABI 跨语言桥接与原生窗口表面挂载层
  - `avg-player-desktop`：**7.24 MB**（Release）跨平台独立桌面播放器（直连目录预览或流式运行 `game.avgpak`）
  - `avg-mcp-server`：标准 stdio JSON-RPC 2.0 MCP 服务（2.89 MB，支持外部 AI Agent 协同创作）
- `examples/`：内置可玩原创示例工程
  - `examples/white-night-lighthouse/`：**《白夜灯塔》**全功能综合 Demo（自制 2D CG、透明双立绘、海雾视差层、16 帧灯塔动态 GIF、3D 水晶棱镜 `.glb`、6 轨 WAV、双结局与四语剧本）
  - `examples/starlight-atelier/`：**《星穹画室》**原创双分支 AVG 示例
  - `examples/showcase-galgame/`：`.avgpak` 加密打包与基础流式媒体示例
- `sdk/avg-sdk.d.ts`：面向社区扩展作者的公开 TypeScript SDK 类型契约
- `extensions/builtin-default-shell/`：官方内置 11 槽位 × 4 主题默认游戏 UI 扩展清单
- `apps/studio-win/`：Windows 原生工作台外壳（C# 13 / .NET 9 WPF，DWM Acrylic/Mica 无边框毛玻璃、项目启动台、分类素材库、可缩放叙事地图）
- `apps/studio-mac/`：macOS 原生工作台外壳（Swift 6 / SwiftUI + AppKit `NSVisualEffectView` 毛玻璃、`CAMetalLayer` 舞台宿主，与 Windows 版全功能对齐）

## 下载与快速使用（Windows Release）

前往本仓库右侧 **Releases** 页面下载最新 Windows 轻量绿色发布包（`AVG-Studio-v0.4.0-win-x64.zip`，约 6.65 MB）：

1. 解压压缩包到任意目录（内置 Release 版 `avg_ffi.dll` 与独立播放器 `avg-player-desktop.exe`；运行编辑器需预先安装 [.NET 9 Desktop Runtime (x64)](https://dotnet.microsoft.com/download/dotnet/9.0)，导出的独立游戏 `<游戏名>.exe` 为纯原生 Rust 程序，玩家运行无需安装 .NET）。
2. 双击运行 **`AvgStudio.Win.exe`** 打开编辑器（可在欢迎页新建项目或打开仓库 `examples/` 下的示例工程）。
3. 编辑完成后点击右上角 **「打包导出」**：
   - **Windows 独立桌面版**：生成 `<游戏名>.exe` + `game.avgpak`，压缩即可直接分发给玩家双击游玩。
   - **Web 试玩版**：生成零依赖自包含 HTML5 `index.html` + `assets/` + `game.avgpak`，本地双击 `index.html`（`file://`）或部署到静态网站即可直接在浏览器中游玩。
   - **macOS `.app` 包**：生成标准 `.app` 目录结构与 `game.avgpak`（原生 Mach-O 可执行文件需在 macOS 下编译后放入 `Contents/MacOS/`）。

## 快速构建与运行

```powershell
# 1. Rust 核心层格式化、零警告静态检查与全量测试（26 项全绿）
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 2. 构建 FFI 动态库并编译运行 Windows 原生编辑器 (.NET 9)
cargo build -p avg-ffi
dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror
.\apps\studio-win\bin\Debug\net9.0-windows\AvgStudio.Win.exe

# 3. 编译并直接试玩独立桌面播放器（《白夜灯塔》全功能 Demo）
cargo build --release -p avg-player-desktop
.\target\release\avg-player-desktop.exe --project .\examples\white-night-lighthouse
```

macOS 环境编译与运行 Swift 6 原生壳（Release）：

```bash
cargo build --release -p avg-ffi -p avg-player-desktop -p avg-mcp-server
swift build -c release --package-path apps/studio-mac
./apps/studio-mac/.build/release/StudioMac
```
