//! 确定性无状态环境粒子实例生成器（飘雪、樱花、细雨、萤火虫、浮尘光斑、火星）。
//!
//! 设计要点：
//! 直接基于粒子编号与累计时间参数化推算每颗粒子在当前帧的位置与尺寸，写入预分配的 `QuadInstance` 缓冲，
//! 帧循环内零堆分配、零可变粒子数组搬移，且任意时刻执行 Rollback 均可确定性复现画面。

use crate::pipeline::{MAX_STAGE_QUADS, QuadInstance};
use avg_schema::ParticlePreset;

/// 单屏同时生成的环境粒子最大数量上限。
pub const MAX_STAGE_PARTICLES: usize = 96;

/// 将当前帧的环境粒子直接追加进预分配的 `QuadInstance` 暂存池。
pub(crate) fn emit_particles_into_scratch(
    preset: ParticlePreset,
    intensity: f32,
    time_sec: f32,
    viewport_w: f32,
    viewport_h: f32,
    out: &mut Vec<QuadInstance>,
) {
    let clamped = intensity.clamp(0.1, 1.0);
    let count = ((MAX_STAGE_PARTICLES as f32) * clamped) as usize;

    for idx in 0..count {
        if out.len() >= MAX_STAGE_QUADS {
            break;
        }
        let seed = (idx as f32) * 1.618_034;
        let phase = fract_f32(seed * 13.37);
        let (x, y, w, h, color) =
            compute_particle_quad(preset, seed, phase, time_sec, viewport_w, viewport_h);
        let mode = match preset {
            ParticlePreset::Rain => 3.0,
            ParticlePreset::Snow
            | ParticlePreset::Sakura
            | ParticlePreset::Fireflies
            | ParticlePreset::DustMotes
            | ParticlePreset::Embers => 2.0,
        };
        out.push(QuadInstance {
            rect_px: [x, y, w, h],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            color,
            mode,
        });
    }
}

fn compute_particle_quad(
    preset: ParticlePreset,
    seed: f32,
    phase: f32,
    t: f32,
    vw: f32,
    vh: f32,
) -> (f32, f32, f32, f32, [f32; 4]) {
    match preset {
        ParticlePreset::Snow => {
            let fall = fract_f32(phase + t * (0.08 + fract_f32(seed) * 0.06));
            let sway = (t * 1.5 + seed * 4.0).sin() * 18.0;
            let x = fract_f32(seed * 0.73) * vw + sway;
            let size = 4.0 + fract_f32(seed * 3.1) * 5.0;
            (x, fall * vh, size, size, [0.96, 0.98, 1.0, 0.82])
        }
        ParticlePreset::Sakura => {
            let fall = fract_f32(phase + t * 0.11);
            let drift = fract_f32(seed * 0.59 + t * 0.04) * vw + (t * 2.1 + seed).sin() * 24.0;
            let w = 8.0 + fract_f32(seed * 2.3) * 6.0;
            (
                drift % vw.max(1.0),
                fall * vh,
                w,
                w * 0.65,
                [1.0, 0.72, 0.82, 0.86],
            )
        }
        ParticlePreset::Rain => {
            let fall = fract_f32(phase + t * 0.65);
            let x = fract_f32(seed * 0.81) * vw;
            (x, fall * vh, 2.0, 26.0, [0.68, 0.80, 0.96, 0.52])
        }
        ParticlePreset::Fireflies => {
            let x = fract_f32(seed * 0.47) * vw + (t * 0.8 + seed * 3.0).cos() * 32.0;
            let y = fract_f32(phase) * vh + (t * 0.9 + seed * 2.0).sin() * 28.0;
            let pulse = 0.35 + 0.65 * (0.5 + 0.5 * (t * 3.2 + seed * 5.0).sin());
            let size = 12.0 + fract_f32(seed * 2.7) * 8.0;
            (x, y, size, size, [0.85, 1.0, 0.42, pulse * 0.9])
        }
        ParticlePreset::DustMotes => {
            let x = fract_f32(seed * 0.67 + t * 0.015) * vw;
            let y = fract_f32(phase - t * 0.02 + 10.0) * vh;
            let size = 7.0 + fract_f32(seed * 4.1) * 7.0;
            (x, y, size, size, [1.0, 0.92, 0.72, 0.42])
        }
        ParticlePreset::Embers => {
            let rise = 1.0 - fract_f32(phase + t * 0.18);
            let x = fract_f32(seed * 0.53) * vw + (t * 2.8 + seed).sin() * 20.0;
            (x, rise * vh, 5.0, 5.0, [1.0, 0.42, 0.12, 0.88])
        }
    }
}

fn fract_f32(v: f32) -> f32 {
    v - v.floor()
}
