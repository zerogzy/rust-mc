// 原版的后处理着色器（26.3 assets/minecraft/shaders/post/*.fsh、rotscale.vsh），在 src/post/chain.rs 里一步一步跑。
// 照原版在 8 位的 sRGB 数值上算。图的第 0 行在最上面，原版的纹理坐标 y 朝上，取样时翻过来。

struct Push {
    // 片元着色器的参数，按写的次序
    a: vec4<f32>,
    b: vec4<f32>,
    c: vec4<f32>,
    // rotscale 的缩放和偏移
    turn: vec4<f32>,
    // rotscale 的角度、菜单背景模糊的半径、空、哪一种着色器
    more: vec4<f32>,
}

var<immediate> push: Push;

@group(0) @binding(0) var tex_a: texture_2d<f32>;
@group(0) @binding(1) var tex_b: texture_2d<f32>;
@group(0) @binding(2) var samp_a: sampler;
@group(0) @binding(3) var samp_b: sampler;
@group(0) @binding(4) var out8: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(5) var out_hdr: texture_storage_2d<rgba16float, write>;

fn from_a(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(tex_a, samp_a, vec2(uv.x, 1.0 - uv.y), 0.0);
}

fn from_b(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(tex_b, samp_b, vec2(uv.x, 1.0 - uv.y), 0.0);
}

fn invert(uv: vec2<f32>) -> vec4<f32> {
    let c = from_a(uv);
    return vec4(mix(c, 1.0 - c, push.a.x).rgb, 1.0);
}

fn color_convolve(uv: vec2<f32>) -> vec4<f32> {
    let c = from_a(uv).rgb;
    let o = vec3(dot(c, push.a.xyz), dot(c, vec3(push.a.w, push.b.xy)), dot(c, vec3(push.b.zw, push.c.x)));
    let luma = dot(o, vec3(0.3, 0.59, 0.11));
    return vec4((o - luma) * 1.8 + luma, 1.0);
}

fn bits(uv: vec2<f32>) -> vec4<f32> {
    let mosaic = vec2<f32>(textureDimensions(tex_a)) / push.a.y;
    let c = from_a(uv - fract(uv * mosaic) / mosaic).rgb;
    let f = c - fract(c * push.a.x) / push.a.x;
    let luma = dot(f, vec3(0.3, 0.59, 0.11));
    return vec4(luma + (f - luma) * 1.5, 1.0);
}

fn box_blur(uv: vec2<f32>) -> vec4<f32> {
    let dir = push.a.xy / vec2<f32>(textureDimensions(tex_a));
    let r = select(push.more.y, round(push.a.z), push.a.z >= 0.5);
    var sum = vec4(0.0);
    for (var at = 0.5 - r; at <= r; at += 2.0) {
        sum += from_a(uv + dir * at);
    }
    sum += from_a(uv + dir * r) / 2.0;
    return sum / (r + 0.5);
}

fn spiderclip(uv: vec2<f32>) -> vec4<f32> {
    let t = push.more.x * 0.0174532925;
    let s = vec2(uv.x * cos(t) - uv.y * sin(t), uv.y * cos(t) + uv.x * sin(t)) * push.turn.xy + push.turn.zw;
    let cut = push.a;
    let fade = push.b;
    let blur = from_b(uv);
    var o = from_a(s);
    if any(s < cut.xy) || any(s > cut.zw) {
        o = blur;
    }
    if s.x < fade.x { o = mix(blur, o, (cut.x - s.x) / (cut.x - fade.x)); }
    if s.y < fade.y { o = mix(blur, o, (cut.y - s.y) / (cut.y - fade.y)); }
    if s.x > fade.z { o = mix(blur, o, (cut.z - s.x) / (cut.z - fade.z)); }
    if s.y > fade.w { o = mix(blur, o, (cut.w - s.y) / (cut.w - fade.w)); }
    return vec4(o.rgb, 1.0);
}

@compute @workgroup_size(8, 8)
fn step_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let size = textureDimensions(out8);
    if any(gid.xy >= size) {
        return;
    }
    let at = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(size);
    let uv = vec2(at.x, 1.0 - at.y);
    var c = vec4(0.0);
    switch u32(push.more.w) {
        case 0u: { c = from_a(uv) * push.a; }
        case 1u: { c = invert(uv); }
        case 2u: { c = color_convolve(uv); }
        case 3u: { c = bits(uv); }
        case 4u: { c = box_blur(uv); }
        default: { c = spiderclip(uv); }
    }
    textureStore(out8, gid.xy, c);
}

// 引擎的画面（线性）→ 原版的主画面
@compute @workgroup_size(8, 8)
fn take_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if any(gid.xy >= textureDimensions(out8)) {
        return;
    }
    let x = clamp(textureLoad(tex_a, gid.xy, 0).rgb, vec3(0.0), vec3(1.0));
    let c = select(1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, 12.92 * x, x <= vec3(0.0031308));
    textureStore(out8, gid.xy, vec4(c, 1.0));
}

// 反过来
@compute @workgroup_size(8, 8)
fn give_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if any(gid.xy >= textureDimensions(out_hdr)) {
        return;
    }
    let x = textureLoad(tex_a, gid.xy, 0).rgb;
    let c = select(pow((x + 0.055) / 1.055, vec3(2.4)), x / 12.92, x <= vec3(0.04045));
    textureStore(out_hdr, gid.xy, vec4(c, 1.0));
}
