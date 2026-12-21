//! name: 夜视仪 / 望远镜（系统）
//! kind: generic
//!
//! WarBorn Renewed 的四个后期效果（shaders/program/gpngv、pnv10t、fc-b2200、binocular.fsh），光影模块链之后、准星之前整屏跑一遍。
//! frame.env[11].w 的第 8..10 位 = 哪一种：1 GPNVG-18 白磷四目、2 PNV-10T 绿色单目、3 FC-B2200 双目、4 望远镜。
//! 原版在 sRGB 数值上算（8 位主画面，最近点采样），这里也一样：读进来转 sRGB，算完转回线性。
//! 噪声图 textures/effect/noise.png（512²，灰度）换成按像素哈希、同样分布的噪声（分布表 NOISE_Q 从原图统计）。
//! 原着色器把结果按 alpha 混到清空的黑底上：gpngv、fc-b2200 最终是 颜色 × 遮罩²，望远镜 × 遮罩，pnv10t 原样。

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, 12.92 * x, x <= vec3(0.0031308));
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3(0.0), vec3(1.0));
    return select(pow((x + 0.055) / 1.055, vec3(2.4)), x / 12.92, x <= vec3(0.04045));
}

// GL 纹理坐标（y 朝上），夹在 0..1，最近点
fn sample_rgb(uv: vec2<f32>) -> vec3<f32> {
    let size = frame.resolution.xy;
    let u = clamp(uv, vec2(0.0), vec2(1.0));
    let p = clamp(vec2<i32>(floor(vec2(u.x, 1.0 - u.y) * size)), vec2(0), vec2<i32>(size) - 1);
    return to_srgb(textureLoad(hdr_in, p, 0).rgb);
}

const NOISE_Q: array<f32, 17> = array<f32, 17>(0.0, 0.0, 0.0, 0.0, 0.0, 0.067, 0.337, 0.616, 0.859, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0);

// noise.png 的一个像素（钳在边上）
fn noise_tex(uv: vec2<f32>) -> vec3<f32> {
    let t = clamp(vec2<u32>(floor(clamp(uv, vec2(0.0), vec2(1.0)) * 512.0)), vec2(0u), vec2(511u));
    var h = t.x * 0x27d4eb2du ^ (t.y + 0x9e3779b9u) * 0x165667b1u;
    h = (h ^ (h >> 15u)) * 0x85ebca6bu;
    h = h ^ (h >> 13u);
    let f = f32(h & 0xffffu) / 65536.0 * 16.0;
    let i = u32(f);
    return vec3(mix(NOISE_Q[i], NOISE_Q[i + 1u], fract(f)));
}

fn rnd(st: vec2<f32>) -> f32 {
    return fract(sin(dot(st, vec2(12.9898, 78.233))) * 43758.5453123);
}

fn lum(c: vec3<f32>) -> f32 {
    return dot(c, vec3(0.299, 0.587, 0.114));
}

// ---------- gpngv.fsh（post/gpngv.json 的参数） ----------
const G_BRIGHT: f32 = 0.70;
const G_NOISE_AMP: f32 = 1.2;
const G_INTENSITY: f32 = 12.0;
const G_RADIUS: f32 = 0.42;
const G_SOFT: f32 = 0.06;
const G_FISHEYE: f32 = 0.12;
const G_EDGE_BLUR: f32 = 0.35;
const G_TINT: vec3<f32> = vec3(0.95, 1.00, 1.10);
const G_PIXELS: f32 = 0.12;
const G_NOISE_TIME: f32 = 0.20;
const G_HIGH_EXP: f32 = 280.0;
const G_BASE_GAIN: f32 = 0.40;
const G_HIGH_GAIN: f32 = 1.4;

fn g_warp(uv: vec2<f32>, center: vec2<f32>, k: f32, aspect: f32) -> vec2<f32> {
    var p = uv - center;
    p.x *= aspect;
    let r = length(p);
    if r < 1e-5 {
        return uv;
    }
    var w = p / r * (r + k * r * r);
    w.x /= aspect;
    return center + w;
}

fn g_mask(uv: vec2<f32>, center: vec2<f32>, aspect: f32) -> f32 {
    var p = uv - center;
    p.x *= aspect;
    return 1.0 - smoothstep(G_RADIUS - G_SOFT, G_RADIUS, length(p));
}

fn g_edge(uv: vec2<f32>, center: vec2<f32>, aspect: f32) -> f32 {
    var p = uv - center;
    p.x *= aspect;
    return smoothstep(G_RADIUS * 0.65, G_RADIUS * 0.95, length(p));
}

fn g_tonemap(rgb: vec3<f32>) -> vec3<f32> {
    let l = lum(rgb);
    let bloom = smoothstep(0.4, 0.75, l) * 4.0;
    var x = clamp(l * G_INTENSITY, 0.0, 64.0);
    x = pow(x / (1.0 + x), 0.85);
    return G_TINT * x + vec3(bloom);
}

// ChromaticAberration 没在 post 里给，按 0 算（只剩中间那次采样）
fn g_tube(uv: vec2<f32>, c: vec2<f32>, aspect: f32, noise: vec3<f32>, one: vec2<f32>) -> vec3<f32> {
    let w = g_warp(uv, c, G_FISHEYE, aspect);
    let e = g_edge(uv, c, aspect);
    let col = g_tonemap(sample_rgb(w) * G_BRIGHT + noise);
    let blur = (sample_rgb(w + one * vec2(1.5, 0.0)) + sample_rgb(w - one * vec2(1.5, 0.0)) + sample_rgb(w + one * vec2(0.0, 1.5)) + sample_rgb(w - one * vec2(0.0, 1.5))) * 0.25;
    return mix(col, g_tonemap(blur * G_BRIGHT), e * G_EDGE_BLUR);
}

fn gpngv(uv: vec2<f32>, time: f32) -> vec3<f32> {
    let size = frame.resolution.xy;
    let aspect = size.x / max(1.0, size.y);
    let one = frame.resolution.zw;
    let cl = vec2(0.25, 0.5);
    let cc = vec2(0.5, 0.5);
    let cr = vec2(0.75, 0.5);
    let ml = g_mask(uv, cl, aspect);
    let mc = g_mask(uv, cc, aspect);
    let mr = g_mask(uv, cr, aspect);
    // thermalNoiseAt
    let grey = lum(sample_rgb(uv));
    let res = 1440.0 / max(1.0, size.y);
    let px = select(G_PIXELS * 0.2, G_PIXELS, G_PIXELS < 1.0) * res;
    let t = (time * G_NOISE_TIME) % 10.0;
    let base = rnd(uv / res + t);
    let nuv = floor(uv * size * px) / size / px;
    let high = pow(rnd(nuv + t), G_HIGH_EXP) * G_HIGH_GAIN;
    let vign = pow(1.0 - dot(uv - 0.5, uv - 0.5), 3.0);
    let n = (base * G_BASE_GAIN + high) * smoothstep(0.0, 0.3, grey) * (0.2 + 0.8 * vign) * G_NOISE_AMP;
    let noise = vec3(n);
    let sum = ml + mc + mr + 1e-6;
    var col = vec3(0.0);
    if ml > 0.0 {
        col += g_tube(uv, cl, aspect, noise, one) * ml;
    }
    if mc > 0.0 {
        col += g_tube(uv, cc, aspect, noise, one) * mc;
    }
    if mr > 0.0 {
        col += g_tube(uv, cr, aspect, noise, one) * mr;
    }
    let mask = clamp(sum, 0.0, 1.0);
    return clamp(col / sum * mask, vec3(0.0), vec3(1.0)) * mask;
}

// ---------- pnv10t.fsh（IntensityAdjust 6） ----------
fn pnv10t(uv: vec2<f32>, time: f32) -> vec3<f32> {
    let size = frame.resolution.xy;
    let aspect = size.x / size.y;
    var cc = uv - 0.5;
    cc.x *= aspect;
    let dist = length(cc);
    let radius = 0.35 * aspect;
    if dist > radius {
        return vec3(0.0);
    }
    let vignette = smoothstep(radius, radius - 0.25, dist);
    var coord = uv - 0.5;
    coord.x *= aspect;
    let d = length(coord);
    if d < radius && d > 0.0 {
        let nd = d / radius;
        coord *= 1.0 + 0.3 * nd * nd;
    }
    coord.x /= aspect;
    let dc = clamp(0.5 + coord, vec2(0.0), vec2(1.0));
    var tex = pow(sample_rgb(dc), vec3(0.5)) * 0.6;
    let nuv = 0.35 * vec2(sin(time * 10.0), cos(time * 10.0));
    let noise = noise_tex(dc + nuv) * 0.6;
    tex = vec3(tex.xy + noise.xy * 0.05, tex.z) * vignette;
    var intensity = dot(vec3(0.30, 0.59, 0.11), tex);
    intensity = clamp(0.8 * (intensity - 0.5) + 0.5, 0.0, 1.0);
    let color = clamp(intensity / 0.59, 0.0, 1.0) * 6.0;
    return clamp(vec3(lum(tex)) * vec3(0.2, 1.0, 0.2) * color, vec3(0.0), vec3(1.0));
}

// ---------- fc-b2200.fsh（IntensityAdjust 6，别的是程序默认值） ----------
const F_BRIGHT: f32 = 0.6;
const F_NOISE_AMP: f32 = 0.6;
const F_RADIUS: f32 = 0.35;
const F_SOFT: f32 = 0.25;
const F_FISHEYE: f32 = 0.3;
const F_TINT: vec3<f32> = vec3(0.2, 1.0, 0.3);
const F_PIXEL: f32 = 4.0;
const F_BLOOM_T: f32 = 0.5;
const F_BLOOM_I: f32 = 2.0;

fn f_circle(uv: vec2<f32>, center: vec2<f32>, aspect: f32, time: f32) -> vec3<f32> {
    let size = frame.resolution.xy;
    var ft = uv - center;
    ft.x *= aspect;
    let dist = length(ft);
    let maxr = F_RADIUS * aspect;
    var cs = uv - 0.5;
    cs.x *= aspect;
    if dist < maxr && dist > 0.0 {
        let nd = dist / maxr;
        cs *= 1.0 + F_FISHEYE * nd * nd;
    }
    cs.x /= aspect;
    let dc = clamp(0.5 + cs, vec2(0.0), vec2(1.0));
    var tex = pow(sample_rgb(dc), vec3(0.5)) * F_BRIGHT;
    let nuv = 0.35 * vec2(sin(time * 10.0), cos(time * 10.0));
    let noise = noise_tex(dc + nuv) * F_NOISE_AMP;
    tex = vec3(tex.xy + noise.xy * 0.05, tex.z);
    var intensity = dot(vec3(0.30, 0.59, 0.11), tex);
    intensity = clamp(0.8 * (intensity - 0.5) + 0.5, 0.0, 1.0);
    var r = vec3(lum(tex)) * F_TINT * clamp(intensity / 0.59, 0.0, 1.0) * 6.0;
    let l1 = lum(r);
    if l1 > F_BLOOM_T {
        r += vec3((l1 - F_BLOOM_T) * F_BLOOM_I) * F_TINT * 0.8;
    }
    let l2 = lum(r);
    if l2 > 0.6 {
        r += F_TINT * (l2 - 0.6) * 2.0 * 1.5;
    }
    // grainNoise
    let pix = floor(uv * size / F_PIXEL) * F_PIXEL / size;
    let t = (time * 2.0) % 100.0;
    let g = ((rnd(pix * t) - 0.5) + (rnd(uv * t * 3.7) - 0.5) * 0.3) * F_NOISE_AMP;
    return r + g;
}

fn f_mask(uv: vec2<f32>, center: vec2<f32>, aspect: f32) -> f32 {
    var p = uv - center;
    p.x *= aspect;
    let r = F_RADIUS * aspect;
    return smoothstep(r, r - F_SOFT, length(p));
}

fn fcb2200(uv: vec2<f32>, time: f32) -> vec3<f32> {
    let size = frame.resolution.xy;
    let aspect = size.x / max(1.0, size.y);
    let cl = vec2(0.33, 0.5);
    let cr = vec2(0.67, 0.5);
    let ml = f_mask(uv, cl, aspect);
    let mr = f_mask(uv, cr, aspect);
    let mask = max(ml, mr);
    if mask <= 0.0 {
        return vec3(0.0);
    }
    // mix(colorR, colorL, step(maskR, maskL))：只算用得上的那个
    let c = select(f_circle(uv, cr, aspect, time), f_circle(uv, cl, aspect, time), ml >= mr);
    return clamp(c * mask, vec3(0.0), vec3(1.0)) * mask;
}

// ---------- binocular.fsh（post/binocular.json 的参数） ----------
const B_RADIUS: f32 = 0.48;
const B_SOFT: f32 = 0.03;
const B_FISHEYE: f32 = 0.06;
const B_SPACING: f32 = 0.28;
const B_VIGNETTE: f32 = 0.4;
const B_EDGE_DARK: f32 = 0.6;
const B_BRIGHT: f32 = 1.0;
const B_CHROMA: f32 = 1.5;

fn b_mask(uv: vec2<f32>, center: vec2<f32>, aspect: f32) -> f32 {
    var p = uv - center;
    p.x *= aspect;
    return 1.0 - smoothstep(B_RADIUS - B_SOFT, B_RADIUS, length(p));
}

fn binocular(uv: vec2<f32>) -> vec3<f32> {
    let size = frame.resolution.xy;
    let aspect = size.x / max(1.0, size.y);
    let one = frame.resolution.zw;
    let spacing = B_SPACING / aspect;
    let cl = vec2(0.5 - spacing, 0.5);
    let cr = vec2(0.5 + spacing, 0.5);
    let mask = clamp(b_mask(uv, cl, aspect) + b_mask(uv, cr, aspect), 0.0, 1.0);
    if mask < 0.01 {
        return vec3(0.0);
    }
    // 从屏幕中心的鱼眼
    var p = uv - 0.5;
    p.x *= aspect;
    let r = length(p);
    var w = uv;
    if r >= 1e-5 {
        var q = p / r * (r + B_FISHEYE * r * r);
        q.x /= aspect;
        w = 0.5 + q;
    }
    var pl = uv - cl;
    pl.x *= aspect;
    var pr = uv - cr;
    pr.x *= aspect;
    let md = min(length(pl), length(pr));
    let edge = smoothstep(B_RADIUS * 0.3, B_RADIUS * 0.95, md);
    // 色差
    var dir = w - 0.5;
    dir.x *= aspect;
    let dd = length(dir);
    var color = sample_rgb(w);
    if dd >= 1e-5 {
        dir = normalize(dir);
        dir.x /= aspect;
        let shift = B_CHROMA * edge * dd * 0.015;
        color = vec3(sample_rgb(w + dir * shift).r, color.g, sample_rgb(w - dir * shift).b);
    }
    color *= B_BRIGHT;
    let vd = md / B_RADIUS;
    color *= clamp(1.0 - vd * vd * B_VIGNETTE, 0.0, 1.0);
    color *= mix(1.0, 1.0 - B_EDGE_DARK, edge);
    if edge > 0.7 {
        let blur = (sample_rgb(w + one * vec2(2.0, 0.0)) + sample_rgb(w - one * vec2(2.0, 0.0)) + sample_rgb(w + one * vec2(0.0, 2.0)) + sample_rgb(w - one * vec2(0.0, 2.0))) * 0.25 * B_BRIGHT;
        color = mix(color, blur, smoothstep(0.7, 1.0, edge) * 0.4);
    }
    return clamp(color * mask, vec3(0.0), vec3(1.0));
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let size = vec2<u32>(frame.resolution.xy);
    if gid.x >= size.x || gid.y >= size.y {
        return;
    }
    let p = vec2<i32>(gid.xy);
    let mode = (u32(frame.env[11].w) >> 8u) & 7u;
    // GL 的 texCoord：左下角是 0
    let uv = vec2((f32(gid.x) + 0.5) / frame.resolution.x, 1.0 - (f32(gid.y) + 0.5) / frame.resolution.y);
    let time = frame.time.z / 20.0;
    var c = vec3(0.0);
    switch mode {
        case 1u: { c = gpngv(uv, time); }
        case 2u: { c = pnv10t(uv, time); }
        case 3u: { c = fcb2200(uv, time); }
        default: { c = binocular(uv); }
    }
    textureStore(hdr_out, p, vec4(to_linear(c), 1.0));
}
