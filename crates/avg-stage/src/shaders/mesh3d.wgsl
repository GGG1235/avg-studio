// 原生 wgpu 实时 3D 模型渲染着色器（支持 .glb / .gltf 透视投影、深度测试与柔和三点光照）。

struct Mesh3dUniforms {
    mvp: mat4x4<f32>,
    model: mat4x4<f32>,
    light_dir: vec4<f32>,
    ambient_sky: vec4<f32>,
    ambient_ground: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u3d: Mesh3dUniforms;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_normal: vec3<f32>,
    @location(1) base_color: vec4<f32>,
};

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip_pos = u3d.mvp * vec4<f32>(v.position, 1.0);
    out.world_normal = normalize((u3d.model * vec4<f32>(v.normal, 0.0)).xyz);
    out.base_color = v.color;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let n = normalize(in.world_normal);
    let l = normalize(u3d.light_dir.xyz);
    let ndotl = max(dot(n, l), 0.0);
    let hemi = clamp(n.y * 0.5 + 0.5, 0.0, 1.0);
    let ambient = mix(u3d.ambient_ground.rgb, u3d.ambient_sky.rgb, hemi);
    let rim = pow(1.0 - max(abs(n.z), 0.0), 2.5) * 0.22;
    let lit = in.base_color.rgb * (ambient * 0.65 + vec3<f32>(ndotl * 0.85)) + vec3<f32>(rim);
    return vec4<f32>(clamp(lit, vec3<f32>(0.0), vec3<f32>(1.0)), in.base_color.a);
}
