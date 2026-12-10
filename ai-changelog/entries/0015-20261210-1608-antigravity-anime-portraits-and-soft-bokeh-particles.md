# 0015 — 升级专业二次元立绘抠像资产与 WGSL 柔和散景/萤火虫光晕粒子着色器

- **时间**：2026-12-10 16:08
- **执行者**：Antigravity
- **所属阶段**：Phase 11 美术与粒子效果精修

## 问题定位与变更动机
1. **程序绘制几何人物立绘过于简陋**：替换为高质量日系赛璐璐二次元立绘并经边缘防绿溢色（Spill Suppression）洪水填充抠像为透明通道 PNG。
2. **环境粒子呈锐利方块**：`stage.wgsl` 此前对粒子统一使用 `mode = 0.0` 纯色矩形着色，导致飘尘、萤火虫与雪花显示为像素小方块。

## 核心改动清单
- **WGSL 柔和粒子着色器（`crates/avg-stage/src/stage.wgsl` & `particles.rs`）**：
  - 新增 `mode = 2.0`（径向 `smoothstep` 柔和圆形散景光斑 + 中心微亮核，用于 `Snow`/`Sakura`/`Fireflies`/`DustMotes`/`Embers`）与 `mode = 3.0`（柔和斜向雨丝渐变，用于 `Rain`）。
  - 在 `particles.rs` 为圆形光斑与萤火虫赋予更自然的散景半径与 `0.0..=1.0` UV 映射。
- **专业二次元透明立绘替换（`examples/starlight-atelier/assets/characters/`）**：
  - 生成并抠像导出 640px 高清透明 PNG：`sora_calm.png` 与 `sora_happy.png`（深靛青长发、金色星形发卡、藏蓝校服西装与绯红领结，背景完全透明无绿边）。

## 验证结果
- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`：全部通过（22/22 全绿）。
- `dotnet build apps/studio-win/AvgStudio.Win.sln -warnaserror`：0 警告、0 错误。
- `cargo build --release -p avg-player-desktop`：**6.61 MB**（`6,928,896` 字节）。
