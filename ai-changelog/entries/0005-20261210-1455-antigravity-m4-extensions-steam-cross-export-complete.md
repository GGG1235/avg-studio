# 0005 - 完成里程碑 M4 收官：沙箱化扩展宿主与 TS SDK、Steamworks 永不抛错降级、离线 Win/Mac/Web 三端交叉出包与显存审计

## 1. 变更元信息
- **序号**：0005
- **时间**：2026-12-10 14:55 (UTC+8)
- **执行 Agent / 模型**：Antigravity (Gemini 4 Neon)
- **所属里程碑**：M4（沙箱扩展 SDK、Steamworks 商业发行、多端离线交叉出包与静态显存诊断——M1~M4 全部收官）
- **任务目标**：交付里程碑 M4 全部核心能力——新增 `avg-ext-host` 扩展命名空间隔离宿主与 `sdk/avg-sdk.d.ts` 类型定义、实现 `SteamConfig` 与永不抛错降级客户端、扩展离线交叉打包器支持 Windows 桌面 / macOS `.app` Bundle / Web 试玩版三端导出，并新增静态显存（VRAM）与缺失素材诊断中心。

## 2. 变更文件清单
- **新增 (Added)**：
  - `crates/avg-ext-host/Cargo.toml` & `src/lib.rs`：扩展清单边界校验（禁止冒用 `internal.*` 前缀，强制动作/积木/方法带有 `<extId>.` 命名空间前缀）、独立隔离存档切片、扩展内嵌多语言查询及永不崩溃方法调用。
  - `sdk/avg-sdk.d.ts`：面向社区插件作者的完整 TypeScript SDK 公开契约（含 11 系统槽位、`SteamApi` 与 `ExtensionContext`）。
  - `crates/avg-studio-core/src/steam.rs`：Steamworks 商业发行配置校验与非 Steam 预览/Web/离线环境下稳定返回 `{ ok: false, reason: "unavailable" }` 的永不抛错降级客户端（含 Overlay 自动暂停演出段钩子）。
  - `crates/avg-studio-core/src/diagnostics.rs`：静态显存（VRAM）峰值估算与磁盘缺失素材诊断器（默认对标 1080p `<= 256 MB` SLA 水位）。
  - `crates/avg-studio-core/tests/m4_extensions_steam_cross_export.rs`：M4 端到端集成测试（Steam 非法 App ID 拦截与降级、扩展注册、显存 SLA 校验、Windows 宿主机离线生成 macOS `.app` Bundle + `Info.plist` + `steam_appid.txt` 与 Web 试玩包）。
  - `ai-changelog/entries/0005-20261210-1455-antigravity-m4-extensions-steam-cross-export-complete.md`：本次变更审计档案。
- **修改 (Modified)**：
  - `Cargo.toml` & `README.md`：注册第 12 个工作区 Crate `avg-ext-host` 并更新仓库全量架构总览。
  - `crates/avg-schema/src/lib.rs`：为 `Project` 聚合根新增默认兼容的 `steam: SteamConfig` 配置字段。
  - `crates/avg-studio-core/Cargo.toml`、`src/export.rs`、`src/commands.rs` & `src/lib.rs`：升级 `ExportTarget`（`WindowsDesktop` / `MacOsAppBundle` / `WebPlayableDemo`）离线交叉出包与 `steam_appid.txt` 自动生成，接入 `UpdateSteamConfig`、`RegisterExtensionManifest` 与 `RunPerformanceAudit` 指令。
  - `i18n/locales/zh-CN.json` & `i18n/locales/en-US.json`：新增 macOS `.app` 离线导出、Web 试玩版导出及静态显存诊断菜单双语词条，中英键 100% 对齐。
  - `apps/studio-win/` & `apps/studio-mac/`：在“文件”与“数据库与工具”菜单同步接入三端交叉导出与静态显存诊断入口。
  - `ai-changelog/INDEX.md`：追加 `0005` 号记录索引。
- **删除 (Deleted)**：
  - 无。

## 3. 核心实现与设计说明
- **真离线跨平台出包（Cross-Packaging）**：在 Windows 环境下无需安装 Xcode 即可直接生成符合 macOS 规范的 `<Name>.app/Contents/{Info.plist, MacOS/, Resources/game.avgpak}` 完整应用包，并同时支持生成包含 `index.html`、`manifest.json` 与加密 `game.avgpak` 的 Web 静态试玩目录。
- **全里程碑（M1 → M4）零警告与零硬编码收官**：全仓库 12 个 Rust Crate + Windows `.NET 9 WPF` 原生壳实现 `clippy -D warnings` 0 警告、`dotnet build -warnaserror` 0 警告、注释感知零硬编码扫描 0 违规。

## 4. 编译与测试验证结果
- `cargo fmt --all -- --check`：通过（0 差异）。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过（全 12 个 Crate 0 警告）。
- `cargo test --workspace`：通过（18 项单元与 M1~M4 全链路集成测试 100% 通过）。
- `dotnet format` & `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：通过（0 警告，0 错误）。
- `swift build --package-path apps/studio-mac`：待 macOS 实机环境编译验证。

## 5. 后续交接事项（Handoff Notes）
- 企划书与主控规范定义的 **M1 / M2 / M3 / M4 四个核心里程碑已全部完成闭环**。
- 后续进入产品打磨与实机发布阶段时，建议优先推进：
  1. 在 macOS 实机上运行 `cargo build -p avg-ffi && swift build --package-path apps/studio-mac` 验证 Metal 交换链实机渲染，并将 macOS Universal 独立播放器空壳预编译存入发布模板目录。
  2. 为 `avg-stage` 接入真实 `image`（WebP/PNG）纹理异步解码上传与 Live2D/Spine 原生 C-FFI 绑定，并在 `avg-audio` 中对接 `kira` 实时声卡混音输出。
