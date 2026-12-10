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
- `crates/`：Rust 公用核心层（12 个零警告 Crate）
  - `avg-i18n`：多语言加载、占位符格式化与回退引擎
  - `avg-schema`：28 种指令积木、Visual UI、11 大系统槽位、Steam 配置与边界校验契约
  - `avg-vfs`：`Zstd` 压缩 + `ChaCha20-Poly1305` 分块 AEAD 加密 `.avgpak` 虚拟文件系统与 `BLAKE3` 块级去重
  - `avg-vm`：确定性剧本虚拟机、`CallFragment` 调用栈、`PerformanceSegment` 时间轴、分支感知前瞻扫描与 COW Rollback 快照栈
  - `avg-stage`：零每帧堆分配的 `wgpu` 单批次实例化渲染管线、22 参数 WGSL 后处理与 55 种转场 Uber-Shader（恒等零开销旁路）及 `cosmic-text` 持久化字形图集
  - `avg-database`：10 种创作者友好列类型的可视化游戏数据库与确定性权重日程事件池
  - `avg-audio`：PCM WAV 波形峰值提取、采样级 BGM 循环点与 50 FPS 离线 `.lipsync` 五态口型生成器
  - `avg-ai`：中/日/英混合台词离线配音自动对齐引擎与结构化 MCP 创作清单导出
  - `avg-ext-host`：强制 `internal.*` 保留前缀隔离与独立存档切片的沙箱化扩展宿主
  - `avg-studio-core`：无头编辑器内核（CQRS `EditorCommand`、SQLite CAS 时光机、Excel CSV/MD 双向同步、BFS 流程图诊断、Steam 降级契约、静态显存审计与 Win/Mac/Web 三端离线交叉导出）
  - `avg-ffi`：面向 C# 与 Swift 的 C-ABI 跨语言桥接与原生窗口表面挂载层
  - `avg-player-desktop`：仅 **~6.0 MB**（Release）的跨平台原生独立桌面游戏播放器空壳（零明文落盘直接流式运行 `game.avgpak`）
- `sdk/avg-sdk.d.ts`：面向社区扩展作者的公开 TypeScript SDK 类型契约
- `extensions/builtin-default-shell/`：官方内置 11 槽位 × 4 主题默认游戏 UI 扩展清单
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
