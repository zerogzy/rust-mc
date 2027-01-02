// 把光影模块链的最终结果（已经是 0..1 的线性颜色）拷到交换链（sRGB 格式，写入时自动编码），
// 同时叠上界面层（sRGB 数值、预乘 alpha）：结果 = 界面 + 画面 × (1 − 界面 alpha)，在 sRGB 数值上算。

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var ui: texture_2d<f32>;
@group(0) @binding(2) var atlas: texture_2d<f32>;
struct Vignette { rect: vec4<f32>, color: vec4<f32> }
var<immediate> vignette: Vignette;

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

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let c = textureLoad(src, p, 0).rgb;
    let u = textureLoad(ui, p, 0);
    // 只加亮的（反胃的绿）alpha 是 0，颜色不是
    if vignette.rect.z == 0.0 && all(u <= vec4(0.0)) {
        return vec4(c, 1.0);
    }
    var world = to_srgb(c);
    if vignette.rect.z > 0.0 {
        let uv = pos.xy / vec2<f32>(textureDimensions(src));
        let at = vec2<i32>(vignette.rect.xy + uv * vignette.rect.zw);
        world *= 1.0 - textureLoad(atlas, at, 0).a * vignette.color.rgb;
    }
    return vec4(to_linear(u.rgb + world * (1.0 - u.a)), 1.0);
}

// 源已经是 sRGB 数值（菜单背景）。
@fragment
fn fs_menu(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let u = textureLoad(ui, p, 0);
    return vec4(to_linear(u.rgb + textureLoad(src, p, 0).rgb * (1.0 - u.a)), 1.0);
}
