# AVG Studio

新一代跨平台视觉小说 / Galgame / 互动叙事创作工坊与高性能运行时引擎。

采用 **“厚 Rust 公用内核（Headless Core）+ 薄双平台原生外壳（Windows C# / macOS Swift）”** 架构，实现毫秒级冷启动、跨操作系统像素级一致的排版与滤镜演出、零硬编码实时多语言切换（默认 `zh-CN`），以及 `< 10 MB` 独立加密游戏包导出。

## 架构文档与 AI 协作入口

- **AI Agent 主控工程规范（必读）**：[`docs/SPEC-MASTER-PROMPT.md`](docs/SPEC-MASTER-PROMPT.md)
- **产品与技术架构企划书（中文）**：[`docs/PROPOSAL-ZH.md`](docs/PROPOSAL-ZH.md)
- **AI 变更记录与交接台账（每次修改必读必写）**：[`ai-changelog/INDEX.md`](ai-changelog/INDEX.md)

## 仓库目录结构

- `ai-changelog/`：多 AI Agent 协作修改台账（只追加、不覆盖）
- `i18n/locales/`：全局唯一多语言词典源（默认激活 `zh-CN`，支持运行时热切换至 `en-US` 及扩展语种）
- `crates/`：Rust 公用核心层
  - `avg-i18n`：多语言加载、占位符格式化与回退引擎
  - `avg-schema`：工程、章节、片段与指令积木强类型模型与边界解析
  - `avg-vfs`：`Zstd` 压缩 + `ChaCha20-Poly1305` 分块 AEAD 加密 `.avgpak` 虚拟文件系统与 `BLAKE3` 块级去重
  - `avg-vm`：确定性剧本虚拟机、`SaveSlot` 存读档与基于 `Arc` 写时复制（COW）的 Rollback 快照栈
  - `avg-stage`：零每帧堆分配的 `wgpu` 单批次实例化渲染管线与 `cosmic-text` 持久化字形图集（支持原生 `HWND` / `NSView` 直通与无头离屏回读）
  - `avg-studio-core`：无头编辑器内核（CQRS `EditorCommand`、撤销重做栈、增量 `StudioDelta` 与 `.avgpak` 独立出包管线）
  - `avg-ffi`：面向 C# 与 Swift 的 C-ABI 跨语言桥接与原生窗口表面挂载层
  - `avg-player-desktop`：仅 **~5.7 MB**（Release）的跨平台原生独立桌面游戏播放器空壳（零明文落盘直接流式运行 `game.avgpak`）
- `apps/studio-win/`：Windows 原生工作台外壳（C# 13 / .NET 9 WPF，虚拟化积木列表与实时多语言菜单）
- `apps/studio-mac/`：macOS 原生工作台外壳（Swift 6 / SwiftUI + AppKit，`CAMetalLayer` 舞台宿主）
- `templates/blank/`：标准空白工程模板

## 快速构建与验证

```bash
# 1. Rust 核心层格式化、零警告静态检查与全量测试（含注释感知的零硬编码 UI 扫描）
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 2. 构建 FFI 动态库并编译 Windows 原生壳 (.NET 9)
cargo build -p avg-ffi
dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror

# 3. 在 macOS 环境下编译 Swift 6 原生壳
cargo build -p avg-ffi
swift build --package-path apps/studio-mac
```
