# 0026 — 引擎三路线动态/3D 能力全接入（默认纯 2D 零开销 + 动态 GIF/APNG + 2.5D 透视呼吸 + 原生 wgpu `.glb/.gltf` 3D 渲染）

- **时间**：2026-12-10 17:32
- **AI Agent**：Antigravity
- **里程碑**：Phase 18

## 背景与目标
在严格保持**默认最基础 2D 静态图像零额外开销**的前提下，为 `avg-stage` / `avg-vm` / `avg-player-desktop` / Windows 素材库完整接入三条进阶视觉演出路线，且全程纯 Rust 零 C 动态库膨胀（独立播放器仍控制在 7.22 MB）：
1. **动态循环图（GIF / APNG 含透明通道）**：零 FFmpeg 膨胀，支持把 3D 预渲染循环动图直接当作背景或动态立绘播放；
2. **2.5D 透视舞台与立绘呼吸动效**：支持 `stage_3d_perspective` 深度视差、`StagePortrait.z_depth` 近大远小与 `breath_amplitude` Live2D 风格柔和呼吸；
3. **原生 `wgpu` 实时 3D 模型渲染（`.glb` / `.gltf`）**：内置独立 `Depth32Float` 深度缓冲与三点光照着色器，可无缝叠加渲染实时 3D 模型场景并响应鼠标视差与自动旋转。

## 核心变更
1. **动态 GIF / APNG 多帧循环纹理缓存 (`crates/avg-stage/src/texture_cache.rs`, `Cargo.toml`)**
   - 为 `image` 开启纯 Rust `gif` 解码特征，新增 `decode_animation_frames`（支持多帧 GIF 与含 `acTL` 块的 APNG，单条上限 120 帧）与 `GpuTextureCache::touch_slot_at(uri, elapsed_ms)` 零堆分配按帧时长循环播放；普通静态 PNG/JPEG/WebP 保持单帧零开销直出。
2. **2.5D 深度视差与立绘呼吸动效 (`crates/avg-stage/src/lib.rs`, `crates/avg-stage/src/renderer.rs`, `crates/avg-vm/src/lib.rs`)**
   - `StageState` 新增 `stage_3d_perspective: f32`（默认 `0.0` 纯 2D），`StagePortrait` 新增 `z_depth: f32` 与 `breath_amplitude: f32`（默认均为 `0.0` 静态 2D）。
   - `avg-player-desktop` 在鼠标移动时实时同步归一化坐标 `mouse_norm_offset`，驱动 2.5D/3D 视差，并仅在存在动图/3D/呼吸/粒子时按帧驱动重绘。
3. **原生 `wgpu` `.glb` / `.gltf` 实时 3D 渲染管线 (`crates/avg-stage/src/mesh3d.rs`, `shaders/mesh3d.wgsl`)**
   - 新增纯 Rust `gltf` 解析与 `Stage3dMeshPass`（自动居中与单位半径归一化、透视矩阵、`Depth32Float` 深度测试与半球环境光 + 边缘光着色器）。
   - `StageState.active_3d_scene` 默认 `None`（完全跳过 3D Pass）；当 `StoryBlock::Scene` 的 `background_uri` 以 `.glb`/`.gltf` 结尾时自动启用实时 3D 场景，`avg-player-desktop` 自动流式上传网格至 GPU。
   - Windows WPF 素材库 (`apps/studio-win/State/StudioViewStore.cs`) 同步识别 `.gif`（`ANIM` 角标）与 `.glb`/`.gltf`（`3D` 角标）。
4. **自动化无头 GPU 回归测试 (`crates/avg-stage/src/lib.rs`)**
   - 新增 `default_stage_is_pure_2d_and_supports_animated_gif_25d_and_glb_3d`，实测验证默认纯 2D 状态、2 帧动态 GIF 解码上传与二进制 `.glb` 三角形模型通过 `wgpu` 深度缓冲渲染输出正确像素。

## 验证结果
- `cargo fmt --all`：通过
- `cargo clippy --workspace --all-targets -- -D warnings`：0 警告通过
- `cargo test --workspace`：25/25 全部通过
- `cargo build -p avg-ffi` & `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告 0 错误通过
- `cargo build --release -p avg-player-desktop`：**7.22 MB**（`7,566,848` 字节，远低于 `< 10 MB` 预算）
