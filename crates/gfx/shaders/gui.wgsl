// 界面层（快捷栏、物品栏、文字、物品图标）：屏幕像素坐标的贴图四边形，画进一张 RGBA8_UNORM 图（存 sRGB 数值，预乘 alpha），
// 最后在 blit 里叠到画面上（原版界面在 sRGB 数值上混合）。

struct Gui {
    // x,y = 屏幕尺寸，z = 附魔光效时钟（//!glint）
    size: vec4<f32>,
}

@group(0) @binding(0) var<uniform> g: Gui;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var map: texture_2d_array<f32>;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) layer: f32,
}

@vertex
fn vs_main(@location(0) pos: vec2<f32>, @location(1) uv: vec2<f32>, @location(2) color: vec4<f32>, @location(3) layer: f32) -> VOut {
    var o: VOut;
    o.pos = vec4(pos.x / g.size.x * 2.0 - 1.0, 1.0 - pos.y / g.size.y * 2.0, 0.0, 1.0);
    o.uv = uv;
    o.color = color;
    if layer == -2.0 {
        // 白色物品图标的红绿通道传图标内坐标。图集一格 16/1024，原版 GLINT_TEXTURING 放大 8 倍。
        o.color = vec4(glint_uv(color.xy * 0.125, g.size.z), 1.0, color.a);
    }
    o.layer = layer;
    return o;
}

// 地图图块：放大时格子边缘保持清楚（只在一个屏幕像素宽的地方过渡），缩小时等于双线性。
fn map_at(uv: vec2<f32>, w: vec2<f32>, layer: i32) -> vec4<f32> {
    let p = uv - 0.5;
    let i = floor(p);
    let f = clamp((p - i - 0.5) / clamp(w, vec2(0.001), vec2(1.0)) + 0.5, vec2(0.0), vec2(1.0));
    let a = vec2<i32>(clamp(i, vec2(0.0), vec2(255.0)));
    let b = vec2<i32>(clamp(i + 1.0, vec2(0.0), vec2(255.0)));
    let top = mix(textureLoad(map, a, layer, 0), textureLoad(map, vec2(b.x, a.y), layer, 0), f.x);
    let low = mix(textureLoad(map, vec2(a.x, b.y), layer, 0), textureLoad(map, b, layer, 0), f.x);
    return mix(top, low, f.y);
}

// 原版 gui 着色器：颜色 = 贴图 × 顶点色，alpha 为 0 的丢掉。uv 是图集里的纹素坐标，最近点采样。
@fragment
fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    let w = fwidth(v.uv);
    var t: vec4<f32>;
    if v.layer > 0.5 {
        t = map_at(v.uv, w, i32(v.layer) - 1);
    } else {
        t = textureLoad(atlas, vec2<i32>(floor(v.uv)), 0);
    }
    if v.layer == -2.0 {
        if t.a < 0.1 { discard; }
        let a = t.a * v.color.a;
        return vec4((t.rgb + glint_rgb(atlas, v.color.xy, false)) * a, a);
    }
    let c = t * v.color;
    if c.a <= 0.0 {
        discard;
    }
    // 层号 −1：只加亮，不盖住下面的（`BlendFunction.ADDITIVE`）
    if v.layer < -0.5 {
        return vec4(c.rgb, 0.0);
    }
    return vec4(c.rgb * c.a, c.a);
}
