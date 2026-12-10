// 舞台统一实例化 2D 渲染着色器（单批次同时绘制背景层、立绘矩形、对话框底板与字形图集实例）。
// 设计目的：通过实例化渲染将常规多图层加长段文字的绘制压缩至 1 次 DrawCall，杜绝状态切换开销。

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
    // 字形图集归一化 UV 矩形：xy 为左上角 UV，zw 为 UV 宽高。
    @location(1) uv_rect: vec4<f32>,
    // 线性空间 RGBA 颜色乘子。
    @location(2) color: vec4<f32>,
    // 渲染模式：0.0 表示纯色/渐变面板或占位立绘，1.0 表示采样 R8/RGBA 字形图集。
    @location(3) mode: f32,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) mode: f32,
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
    out.uv = instance.uv_rect.xy + unit * instance.uv_rect.zw;
    out.color = instance.color;
    out.mode = instance.mode;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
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
