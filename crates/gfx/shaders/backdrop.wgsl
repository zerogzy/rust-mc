// 菜单背景：全景图（原版 CubeMap）、游戏画面的副本、方框模糊（post/box_blur.fsh）。
// 中间图是 RGBA8_UNORM，存 sRGB 数值（原版就在 sRGB 数值上模糊和叠界面）。

struct Params {
    // 全景图：cube 空间 = m × 视线方向；列向量放在 xyz。
    m0: vec4<f32>,
    m1: vec4<f32>,
    m2: vec4<f32>,
    // x,y = 1/尺寸；z = 宽高比；w = tan(fov/2)
    size: vec4<f32>,
    // x,y = 模糊方向，z = 半径
    blur: vec4<f32>,
    rect: vec4<f32>,
    color: vec4<f32>,
}

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var pano: texture_cube<f32>;
@group(0) @binding(3) var samp: sampler;
@group(0) @binding(4) var atlas: texture_2d<f32>;

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3(0.0), vec3(1.0));
    return select(1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, 12.92 * x, x <= vec3(0.0031308));
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3(0.0), vec3(1.0));
    return select(pow((x + 0.055) / 1.055, vec3(2.4)), x / 12.92, x <= vec3(0.04045));
}

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(uv * 2.0 - 1.0, 0.0, 1.0);
}

// 线性的最终画面 → sRGB 数值。
@fragment
fn fs_scene(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    var world = to_srgb(textureLoad(src, vec2<i32>(pos.xy), 0).rgb);
    if p.rect.z > 0.0 {
        let at = vec2<i32>(p.rect.xy + pos.xy * p.size.xy * p.rect.zw);
        world *= 1.0 - textureLoad(atlas, at, 0).a * p.color.rgb;
    }
    return vec4(world, 1.0);
}

@fragment
fn fs_pano(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = pos.xy * p.size.xy;
    let ndc = vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let v = vec3(ndc.x * p.size.z * p.size.w, ndc.y * p.size.w, -1.0);
    let d = p.m0.xyz * v.x + p.m1.xyz * v.y + p.m2.xyz * v.z;
    return vec4(textureSampleLevel(pano, samp, d, 0.0).rgb, 1.0);
}

// 每次在两个像素中间采样（线性过滤一次取两个），最后一个像素半权重。
@fragment
fn fs_blur(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = pos.xy * p.size.xy;
    let st = p.blur.xy * p.size.xy;
    let r = p.blur.z;
    var c = vec3(0.0);
    for (var a = -r + 0.5; a <= r; a += 2.0) {
        c += textureSampleLevel(src, samp, uv + st * a, 0.0).rgb;
    }
    c += textureSampleLevel(src, samp, uv + st * r, 0.0).rgb / 2.0;
    return vec4(c / (r + 0.5), 1.0);
}
