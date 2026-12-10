// 舞台统一实例化 2D 渲染着色器（单批次同时绘制背景层、立绘、SDF 圆角毛玻璃 UI 面板、柔和粒子与字形图集）。
// 设计目的：通过实例化渲染将常规多图层加长段文字的绘制压缩至极少 DrawCall，兼顾电影级圆角磨砂质感与极致帧率。

struct StageUniforms {
    viewport_size: vec2<f32>,
    _padding: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> uniforms: StageUniforms;

@group(0) @binding(1)
var glyph_atlas_tex: texture_2d<f32>;

@group(0) @binding(2)
var glyph_atlas_sampler: sampler;

struct QuadInstance {
    // 屏幕像素空间矩形：xy 为左上角坐标，zw 为宽高。
    @location(0) rect_px: vec4<f32>,
    // 纹理 UV 矩形（在 mode >= 3.5 圆角毛玻璃模式下，x 存储圆角半径 px，y 存储玻璃高光强度）。
    @location(1) uv_rect: vec4<f32>,
    // 线性空间 RGBA 颜色乘子。
    @location(2) color: vec4<f32>,
    // 渲染模式：0 = 纯色矩形，1 = 纹理/字形图集，2 = 圆形散景粒子，3 = 雨丝粒子，4 = SDF 抗锯齿圆角毛玻璃面板。
    @location(3) mode: f32,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) mode: f32,
    @location(3) panel_meta: vec4<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vertex_idx: u32,
    instance: QuadInstance,
) -> VertexOutput {
    // 使用 6 顶点三角形带展开单位正方形，无需额外绑定静态顶点缓冲区。
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let unit = corners[vertex_idx];
    let pixel_pos = instance.rect_px.xy + unit * instance.rect_px.zw;

    let ndc_x = (pixel_pos.x / uniforms.viewport_size.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (pixel_pos.y / uniforms.viewport_size.y) * 2.0;

    var out: VertexOutput;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    if instance.mode > 3.5 {
        out.uv = unit;
        out.panel_meta = vec4<f32>(instance.rect_px.z, instance.rect_px.w, instance.uv_rect.x, instance.uv_rect.y);
    } else {
        out.uv = instance.uv_rect.xy + unit * instance.uv_rect.zw;
        out.panel_meta = vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    out.color = instance.color;
    out.mode = instance.mode;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // mode >= 4.0：SDF 抗锯齿圆角毛玻璃面板（带顶部微光渐变 + 1.5px 玻璃高光描边）
    if in.mode > 3.5 {
        let size = max(in.panel_meta.xy, vec2<f32>(2.0, 2.0));
        let half_size = size * 0.5;
        let radius = clamp(in.panel_meta.z, 0.0, min(half_size.x, half_size.y));
        let p = (in.uv - vec2<f32>(0.5, 0.5)) * size;
        let q = abs(p) - half_size + vec2<f32>(radius, radius);
        let sdf = length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - radius;

        let alpha_mask = smoothstep(0.9, -0.8, sdf);
        let rim_strength = max(in.panel_meta.w, 0.14);
        let rim = smoothstep(-2.2, -0.7, sdf) * (1.0 - smoothstep(-0.3, 0.7, sdf));
        let top_sheen = (1.0 - in.uv.y) * 0.055;
        let rim_light = rim * rim_strength * (1.0 - in.uv.y * 0.45);
        let rgb = clamp(in.color.rgb + vec3<f32>(top_sheen + rim_light), vec3<f32>(0.0), vec3<f32>(1.0));
        return vec4<f32>(rgb, in.color.a * alpha_mask);
    }

    // mode > 1.5：程序化柔和粒子（2.0 = 柔和圆形散景光斑/萤火虫/飘雪，3.0 = 柔和斜向雨丝/花瓣）
    if in.mode > 2.5 {
        let centered = in.uv - vec2<f32>(0.5, 0.5);
        let streak = max(abs(centered.x) * 2.2, abs(centered.y) * 1.1);
        let alpha = smoothstep(0.5, 0.05, streak);
        return vec4<f32>(in.color.rgb, in.color.a * alpha);
    }
    if in.mode > 1.5 {
        let dist = length(in.uv - vec2<f32>(0.5, 0.5)) * 2.0;
        let soft = smoothstep(1.0, 0.12, dist);
        let core = smoothstep(0.45, 0.0, dist) * 0.35;
        let alpha = clamp(soft + core, 0.0, 1.0);
        return vec4<f32>(in.color.rgb + vec3<f32>(core * 0.4), in.color.a * alpha);
    }
    if in.mode > 0.5 {
        let texel = textureSample(glyph_atlas_tex, glyph_atlas_sampler, in.uv);
        return vec4<f32>(in.color.rgb * texel.rgb, in.color.a * texel.a);
    }
    return in.color;
}
