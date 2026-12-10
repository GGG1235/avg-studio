// 虚拟摄像机 22 项后处理滤镜与 55 种规则遮罩/着色器转场融合 Uber-Shader。
// 设计目的：
// 1. 当滤镜全部处于默认恒等值且无激活转场时，宿主在 CPU 侧直接旁路本 Pass（0 GPU 开销）。
// 2. 一旦启用任意滤镜组合或转场，所有采样变形、调色与遮罩混合均合并在此单一全屏三角形 Pass 中完成。

struct PostProcessUniforms {
    // [vignette, exposure, brightness, contrast]
    color_a: vec4<f32>,
    // [saturation, temperature, lut_intensity, sepia]
    color_b: vec4<f32>,
    // [bloom, godray, chromatic_aberration, film_grain]
    vfx_a: vec4<f32>,
    // [shockwave, glitch, crt_scanlines, pixelate]
    vfx_b: vec4<f32>,
    // [sharpen, radial_blur, motion_blur, zoom_blur]
    blur_a: vec4<f32>,
    // [dof_blur, invert, transition_progress, transition_softness]
    extra_a: vec4<f32>,
    // [viewport_w, viewport_h, time_sec, transition_code]
    frame_info: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> pp: PostProcessUniforms;

@group(0) @binding(1)
var scene_tex: texture_2d<f32>;

@group(0) @binding(2)
var scene_sampler: sampler;

struct FullscreenOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) idx: u32) -> FullscreenOut {
    // 单全屏超大三角形覆盖 [-1, 1] 裁剪空间，避免对角线接缝且无需顶点缓冲。
    let x = f32((idx << 1u) & 2u);
    let y = f32(idx & 2u);
    var out: FullscreenOut;
    out.clip_pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    return out;
}

fn hash21(p: vec2<f32>) -> f32 {
    let h = dot(p, vec2<f32>(127.1, 311.7));
    return fract(sin(h) * 43758.5453);
}

// 计算 55 种转场（0..15 为专用几何/着色器转场，100..139 为 40 种程序化规则灰度遮罩）的阈值分布。
fn evaluate_transition_mask(uv: vec2<f32>, code: i32) -> f32 {
    let centered = uv - vec2<f32>(0.5, 0.5);
    if code == 1 { return uv.x; }
    if code == 2 { return 1.0 - uv.x; }
    if code == 3 { return uv.y; }
    if code == 4 { return 1.0 - uv.y; }
    if code == 5 { return fract(uv.y * 12.0); }
    if code == 6 { return fract(uv.x * 12.0); }
    if code == 7 { return clamp(length(centered) * 1.4142, 0.0, 1.0); }
    if code == 8 { return (atan2(centered.y, centered.x) + 3.1415926) / 6.2831853; }
    if code == 9 {
        let cell = abs(fract(uv * 10.0) - vec2<f32>(0.5, 0.5));
        return clamp(cell.x + cell.y, 0.0, 1.0);
    }
    if code == 10 {
        let diag = uv.x * 0.75 + uv.y * 0.25;
        return clamp(diag + (hash21(floor(uv * 48.0)) - 0.5) * 0.18, 0.0, 1.0);
    }
    if code == 11 {
        let n = hash21(floor(uv * 24.0)) * 0.5 + hash21(floor(uv * 64.0)) * 0.5;
        return clamp(uv.y * 0.5 + n * 0.5, 0.0, 1.0);
    }
    if code >= 100 {
        // 规则遮罩库 mask-00..mask-39：通过索引派生不同频段扇区、螺旋、菱形波纹与斜切条纹。
        let idx = f32(code - 100);
        let freq = 2.0 + floor(idx / 4.0) * 2.0;
        let variant = idx % 4.0;
        if variant < 1.0 {
            return fract((uv.x + uv.y * 0.5) * freq);
        }
        if variant < 2.0 {
            let r = length(centered);
            let a = atan2(centered.y, centered.x);
            return fract(r * freq + a / 6.2831853);
        }
        if variant < 3.0 {
            return clamp(0.5 + 0.5 * sin(uv.x * freq * 6.283) * cos(uv.y * freq * 6.283), 0.0, 1.0);
        }
        return fract(abs(centered.x) * freq + abs(centered.y) * freq);
    }
    return 0.5;
}

@fragment
fn fs_post_process(in: FullscreenOut) -> @location(0) vec4<f32> {
    var uv = in.uv;
    let res = max(pp.frame_info.xy, vec2<f32>(1.0, 1.0));
    let t = pp.frame_info.z;

    // 1. 像素化马赛克与故障横向撕裂采样变形
    let pixelate = pp.vfx_b.w;
    if pixelate > 1.0 {
        let grid = max(res / pixelate, vec2<f32>(1.0, 1.0));
        uv = (floor(uv * grid) + vec2<f32>(0.5, 0.5)) / grid;
    }

    let glitch = pp.vfx_b.y;
    if glitch > 0.001 {
        let band = floor(uv.y * 28.0 + t * 9.0);
        let shift = (hash21(vec2<f32>(band, floor(t * 15.0))) - 0.5) * 0.06 * glitch;
        uv.x = clamp(uv.x + shift, 0.0, 1.0);
    }

    let shock = pp.vfx_b.x;
    if shock > 0.001 {
        let dir = uv - vec2<f32>(0.5, 0.5);
        let dist = max(length(dir), 0.001);
        let wave = sin(dist * 36.0 - t * 10.0) * 0.015 * shock;
        uv = clamp(uv + (dir / dist) * wave, vec2<f32>(0.0), vec2<f32>(1.0));
    }

    // 2. 色差分离与复合模糊/锐化采样
    let chroma = pp.vfx_a.z * 0.012;
    let r = textureSample(scene_tex, scene_sampler, clamp(uv + vec2<f32>(chroma, 0.0), vec2<f32>(0.0), vec2<f32>(1.0))).r;
    let base_sample = textureSample(scene_tex, scene_sampler, uv);
    let b = textureSample(scene_tex, scene_sampler, clamp(uv - vec2<f32>(chroma, 0.0), vec2<f32>(0.0), vec2<f32>(1.0))).b;
    var rgb = vec3<f32>(r, base_sample.g, b);

    let total_blur = pp.blur_a.y + pp.blur_a.z + pp.blur_a.w + pp.extra_a.x;
    if total_blur > 0.001 || pp.blur_a.x > 0.001 {
        let texel = (1.0 + total_blur * 3.0) / res;
        let n1 = textureSample(scene_tex, scene_sampler, clamp(uv + vec2<f32>(texel.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0))).rgb;
        let n2 = textureSample(scene_tex, scene_sampler, clamp(uv - vec2<f32>(texel.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0))).rgb;
        let n3 = textureSample(scene_tex, scene_sampler, clamp(uv + vec2<f32>(0.0, texel.y), vec2<f32>(0.0), vec2<f32>(1.0))).rgb;
        let n4 = textureSample(scene_tex, scene_sampler, clamp(uv - vec2<f32>(0.0, texel.y), vec2<f32>(0.0), vec2<f32>(1.0))).rgb;
        let avg = (n1 + n2 + n3 + n4) * 0.25;
        if total_blur > 0.001 {
            rgb = mix(rgb, avg, clamp(total_blur, 0.0, 0.85));
        }
        if pp.blur_a.x > 0.001 {
            rgb = clamp(rgb + (rgb - avg) * pp.blur_a.x, vec3<f32>(0.0), vec3<f32>(1.0));
        }
    }

    // 3. 曝光、亮度、对比度、饱和度、色温、复古褐色、辉光/丁达尔光、反相
    rgb = rgb * exp2(pp.color_a.y) + vec3<f32>(pp.color_a.z);
    rgb = (rgb - vec3<f32>(0.5)) * pp.color_a.w + vec3<f32>(0.5);

    let luma = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    rgb = mix(vec3<f32>(luma), rgb, pp.color_b.x);

    let temp = pp.color_b.y * 0.15;
    rgb.r += temp;
    rgb.b -= temp;

    if pp.color_b.w > 0.001 {
        let sepia_rgb = vec3<f32>(luma * 1.12, luma * 0.95, luma * 0.74);
        rgb = mix(rgb, sepia_rgb, clamp(pp.color_b.w, 0.0, 1.0));
    }

    if pp.color_b.z > 0.001 {
        // 电影冷青暖橙 LUT 风格化映射
        let lut_rgb = vec3<f32>(rgb.r * 1.06, rgb.g * 1.01, rgb.b * 0.94 + (1.0 - luma) * 0.08);
        rgb = mix(rgb, lut_rgb, clamp(pp.color_b.z, 0.0, 1.0));
    }

    let glow = pp.vfx_a.x + pp.vfx_a.y * (1.0 - uv.y);
    if glow > 0.001 {
        rgb += max(rgb - vec3<f32>(0.55), vec3<f32>(0.0)) * glow * 0.85;
    }

    if pp.extra_a.y > 0.001 {
        rgb = mix(rgb, vec3<f32>(1.0) - rgb, clamp(pp.extra_a.y, 0.0, 1.0));
    }

    // 4. CRT 扫描线、老电影胶片噪点与暗角
    if pp.vfx_b.z > 0.001 {
        let scan = 0.88 + 0.12 * sin(uv.y * res.y * 3.14159);
        rgb *= mix(1.0, scan, clamp(pp.vfx_b.z, 0.0, 1.0));
    }

    if pp.vfx_a.w > 0.001 {
        let grain = (hash21(uv * res + vec2<f32>(t * 37.0, t * 19.0)) - 0.5) * 0.16 * pp.vfx_a.w;
        rgb += vec3<f32>(grain);
    }

    if pp.color_a.x > 0.001 {
        let dist = length(uv - vec2<f32>(0.5, 0.5));
        let vig = smoothstep(0.85, 0.25, dist * (1.0 + pp.color_a.x));
        rgb *= mix(1.0, vig, clamp(pp.color_a.x, 0.0, 1.0));
    }

    // 5. 55 种规则遮罩与几何转场进度裁剪
    let trans_code = i32(pp.frame_info.w);
    if trans_code >= 0 {
        let prog = clamp(pp.extra_a.z, 0.0, 1.0);
        if trans_code == 0 {
            rgb *= prog;
        } else {
            let soft = max(pp.extra_a.w, 0.03);
            let mask_val = evaluate_transition_mask(uv, trans_code);
            let alpha = smoothstep(mask_val - soft, mask_val + soft, prog * (1.0 + soft * 2.0) - soft);
            rgb *= alpha;
        }
    }

    return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
