//! name: 原版天空
//! kind: sky
//!
//! 照原版 26.3 SkyRenderer 写，逐像素用视线去求原版那些几何体的交点（结果和原版画三角形一样）：
//! 天空盘（y=16、半径 512 的八边形扇，sky.fsh 的雾，雾距离按顶点插值）→ 日出日落扇（16 个三角形，半透明）
//! → 太阳（边长 60、距离 100）→ 月亮（边长 40，8 个月相）→ 星星（1500 颗，种子 10842，叠加）→ 地平线下暗盘。
//! 盘外面是清屏色（雾色）。在 sRGB 数值上算，最后转线性。只改天空像素。
//!
//! load tex2d_1 = vanilla/celestial.png
//! load tex2d_3 = vanilla/stars.png
//!
//! section: 天空
//! param sun_on: bool = true "太阳"
//! param moon_on: bool = true "月亮"
//! param stars_on: bool = true "星星"
//! param sunrise_on: bool = true "日出日落的红晕"
//! param dark_disc: bool = true "地平线下暗盘（眼睛低于 63 时）"
//! param fog_mode: enum = 1 [原版（按视距）|超视距（按远景最远距离）] "雾的距离（和原版光照模块一致）"
//! param fog_scale: float = 1.0 [0.1, 10] "雾距离倍数"

struct VFog {
    color: vec3<f32>,
    env_start: f32,
    env_end: f32,
    rd_start: f32,
    rd_end: f32,
    sky_end: f32,
}

fn vanilla_fog(mode: i32, scale: f32) -> VFog {
    var f: VFog;
    let view_blocks = frame.env[10].x;
    let reach = max(frame.env[10].z, view_blocks);
    var rd = view_blocks;
    var env_k = 1.0;
    if mode == 1 && frame.env[10].z > 0.0 {
        rd = reach;
        env_k = reach / 512.0;
    }
    rd *= scale;
    env_k *= scale;
    f.env_start = frame.env[9].x * env_k;
    f.env_end = frame.env[9].y * env_k;
    let span = clamp(rd / 10.0, 4.0, 64.0);
    f.rd_start = rd - span;
    f.rd_end = rd;
    f.sky_end = min(view_blocks, frame.env[9].z);
    var c = frame.env[1].rgb;
    let rd_chunks = view_blocks / 16.0;
    if rd_chunks >= 4.0 {
        let sun_angle = radians(frame.env[8].x);
        let sun_x = select(1.0, -1.0, sin(sun_angle) > 0.0);
        let fwd = view_dir(vec2(0.5));
        let look = fwd.x * sun_x;
        let sr = frame.env[6];
        if look > 0.0 && sr.a > 0.0 {
            c = mix(c, sr.rgb, look * sr.a);
        }
    }
    let sky_fog_end = min(frame.env[9].z / 16.0, rd_chunks);
    let k = 1.0 - pow(0.25 + 0.75 * clamp(sky_fog_end / 32.0, 0.0, 1.0), 0.25);
    c = mix(c, frame.env[0].rgb * (vec3(1.0) - frame.env[0].w * vec3(0.5, 0.5, 0.4)) * (1.0 - frame.env[1].w * 0.5), k);
    let dark = clamp((32.0 - frame.cam_pos.y) / 32.0, 0.0, 1.0);
    if dark > 0.0 {
        c *= (1.0 - dark) * (1.0 - dark);
    }
    f.color = c;
    return f;
}

fn linear_fog_value(d: f32, s: f32, e: f32) -> f32 {
    if d <= s {
        return 0.0;
    } else if d >= e {
        return 1.0;
    }
    return (d - s) / (e - s);
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3(2.4)), c / 12.92, c <= vec3(0.04045));
}

// 视线打到天空盘（y = h 的平面，半径 512 的八边形扇）上的“扇面插值比例”：中心 0，外圈 1，>1 在盘外。
// 顶点在 -180°, -135°, … 处，所以每个扇形三角形的中线在 θ = k·45° + 22.5°。
fn disc_s(d: vec3<f32>, h: f32) -> f32 {
    if d.y * h <= 0.0 {
        return 2.0;
    }
    let t = h / d.y;
    let q = d.xz * t;
    let r = length(q);
    if r < 1e-6 {
        return 0.0;
    }
    let phi = atan2(q.y, q.x);
    let sector = floor((phi + PI) / (PI / 4.0));
    let mid = -PI + (sector + 0.5) * (PI / 4.0);
    return r * cos(phi - mid) / (512.0 * cos(PI / 8.0));
}

// sky.fsh：apply_fog(颜色, 球面, 柱面, 0, skyEnd, skyEnd, skyEnd, 雾色)，距离是顶点值的插值
// （中心顶点距离 16，外圈顶点球面 √(512²+16²)、柱面 512）。
fn sky_fog_value(s: f32, sky_end: f32) -> f32 {
    let sph = mix(16.0, sqrt(512.0 * 512.0 + 256.0), s);
    let cyl = mix(16.0, 512.0, s);
    var b = 0.0;
    if cyl >= sky_end {
        b = 1.0;
    }
    return max(linear_fog_value(sph, 0.0, sky_end), b);
}

// 世界方向 → 天体自己的坐标（原版：Ry(-90°)·Rx(角度)，这里求逆）。
fn to_body(d: vec3<f32>, angle_deg: f32) -> vec3<f32> {
    let a = vec3(d.z, d.y, -d.x);
    let th = radians(angle_deg);
    let c = cos(th);
    let s = sin(th);
    return vec3(a.x, a.y * c + a.z * s, -a.y * s + a.z * c);
}

fn texel(x: i32, y: i32) -> vec4<f32> {
    return textureLoad(tex2d_1, vec2(x, y), 0);
}

// 射线（从原点）和三角形求交，返回 (t, 重心 u, v)；没交到 t = -1。
fn tri_hit(d: vec3<f32>, a: vec3<f32>, b: vec3<f32>, c: vec3<f32>) -> vec3<f32> {
    let e1 = b - a;
    let e2 = c - a;
    let p = cross(d, e2);
    let det = dot(e1, p);
    if abs(det) < 1e-8 {
        return vec3(-1.0, 0.0, 0.0);
    }
    let inv = 1.0 / det;
    let s = -a;
    let u = dot(s, p) * inv;
    if u < 0.0 || u > 1.0 {
        return vec3(-1.0, 0.0, 0.0);
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return vec3(-1.0, 0.0, 0.0);
    }
    let t = dot(e2, q) * inv;
    return vec3(t, u, v);
}

// 日出日落扇：中心 (0,100,0) 白、alpha 1，外圈 17 个点 (sin a·120, cos a·120, -cos a·40) alpha 0；
// 变换 Rx(90°)·Rz(angle+90°)·Scale(1,1,alpha)。颜色 = 日出色，TRANSLUCENT 混合，按三角形顺序画。
fn fan_vertex(v: vec3<f32>, beta: f32, alpha: f32) -> vec3<f32> {
    let s = vec3(v.x, v.y, v.z * alpha);
    let cb = cos(beta);
    let sb = sin(beta);
    let r = vec3(s.x * cb - s.y * sb, s.x * sb + s.y * cb, s.z);
    return vec3(r.x, -r.z, r.y);
}

fn sunrise(d: vec3<f32>, dst: vec3<f32>) -> vec3<f32> {
    let sr = frame.env[6];
    if sr.a <= 0.001 {
        return dst;
    }
    var angle = 0.0;
    if sin(radians(frame.env[8].x)) < 0.0 {
        angle = 180.0;
    }
    let beta = radians(angle + 90.0);
    let center = fan_vertex(vec3(0.0, 100.0, 0.0), beta, sr.a);
    var c = dst;
    var prev = vec3(0.0);
    for (var i = 0; i <= 16; i++) {
        let a = f32(i) * 2.0 * PI / 16.0;
        let v = fan_vertex(vec3(sin(a) * 120.0, cos(a) * 120.0, -cos(a) * 40.0), beta, sr.a);
        if i > 0 {
            let h = tri_hit(d, center, prev, v);
            if h.x > 0.0 {
                let w_center = 1.0 - h.y - h.z;
                let al = sr.a * w_center;
                if al > 0.0 {
                    c = sr.rgb * al + c * (1.0 - al);
                }
            }
        }
        prev = v;
    }
    return c;
}

// 太阳 / 月亮：天体坐标里 y = 100 的平面上的正方形，半边长 size。
fn celestial(d: vec3<f32>, angle: f32, size: f32, moon: bool) -> vec4<f32> {
    let l = to_body(d, angle);
    if l.y <= 0.0 {
        return vec4(0.0);
    }
    let p = l * (100.0 / l.y);
    if abs(p.x) > size || abs(p.z) > size {
        return vec4(0.0);
    }
    var u = (p.x / size + 1.0) * 0.5;
    var v = (p.z / size + 1.0) * 0.5;
    var ox = 0;
    var oy = 0;
    if moon {
        u = 1.0 - u;
        v = 1.0 - v;
        let ph = i32(frame.env[8].w);
        ox = 32 + (ph % 4) * 32;
        oy = (ph / 4) * 32;
    }
    let tx = min(i32(u * 32.0), 31);
    let ty = min(i32(v * 32.0), 31);
    return texel(ox + tx, oy + ty);
}

// ---- 星星（数据由程序启动时按原版算法生成：shaders/vanilla/stars.png，见 client/src/stars.rs）----
fn star_px(i: u32) -> vec4<u32> {
    let v = textureLoad(tex2d_3, vec2(i32(i % 256u), i32(i / 256u)), 0);
    return vec4<u32>(round(v * 255.0));
}

fn u16_at(p: vec4<u32>, hi: bool) -> u32 {
    if hi {
        return p.z | (p.w << 8u);
    }
    return p.x | (p.y << 8u);
}

fn unorm16(x: u32) -> f32 {
    return f32(x) / 65535.0 * 2.0 - 1.0;
}

fn cube_cell(d: vec3<f32>) -> u32 {
    let a = abs(d);
    var face = 0u;
    var uv = vec2(0.0);
    if a.x >= a.y && a.x >= a.z {
        face = select(1u, 0u, d.x > 0.0);
        uv = d.yz / a.x;
    } else if a.y >= a.z {
        face = select(3u, 2u, d.y > 0.0);
        uv = d.xz / a.y;
    } else {
        face = select(5u, 4u, d.z > 0.0);
        uv = d.xy / a.z;
    }
    let c = vec2<u32>(clamp(floor((uv + 1.0) * 0.5 * 16.0), vec2(0.0), vec2(15.0)));
    return face * 256u + c.y * 16u + c.x;
}

fn stars(d: vec3<f32>) -> f32 {
    let b = frame.env[7].y;
    if b <= 0.0 {
        return 0.0;
    }
    let l = to_body(d, frame.env[8].z);
    let cell = star_px(cube_cell(l));
    let start = u16_at(cell, false);
    let count = u16_at(cell, true);
    var acc = 0.0;
    for (var k = 0u; k < count; k++) {
        let base = 1536u + (start + k) * 4u;
        let p0 = star_px(base);
        let p1 = star_px(base + 1u);
        let p2 = star_px(base + 2u);
        let p3 = star_px(base + 3u);
        let c = vec3(unorm16(u16_at(p0, false)), unorm16(u16_at(p0, true)), unorm16(u16_at(p1, false)));
        let ex = vec3(unorm16(u16_at(p1, true)), unorm16(u16_at(p2, false)), unorm16(u16_at(p2, true)));
        let size = f32(u16_at(p3, false)) / 65535.0 * 0.5;
        let den = dot(l, c);
        if den <= 0.0 {
            continue;
        }
        let q = l * (100.0 / den) - c * 100.0;
        let ey = cross(c, ex);
        if abs(dot(q, ex)) <= size && abs(dot(q, ey)) <= size {
            acc += b * b;
        }
    }
    return acc;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<u32>(frame.resolution.xy);
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    let p = vec2<i32>(id.xy);
    let depth = textureLoad(g_depth, p, 0);
    if depth > 0.0 {
        textureStore(hdr_out, p, textureLoad(hdr_in, p, 0));
        return;
    }
    let d = view_dir(pixel_uv(id.xy));
    let f = vanilla_fog(P.fog_mode, P.fog_scale);

    // 清屏色 = 雾色；天空盘。
    var c = f.color;
    let s = disc_s(d, 16.0);
    if s <= 1.0 {
        c = mix(frame.env[0].rgb, f.color, sky_fog_value(s, f.sky_end));
    }
    if P.sunrise_on != 0u {
        c = sunrise(d, c);
    }
    // OVERLAY 混合：dst += src.rgb × src.a（贴图透明处丢弃），每次写进 8 位缓冲时夹到 1。
    if P.sun_on != 0u {
        let t = celestial(d, frame.env[8].x, 30.0, false);
        c = min(c + t.rgb * t.a * (1.0 - frame.env[0].w), vec3(1.0));
    }
    if P.moon_on != 0u {
        let t = celestial(d, frame.env[8].y, 20.0, true);
        c = min(c + t.rgb * t.a * (1.0 - frame.env[0].w), vec3(1.0));
    }
    if P.stars_on != 0u {
        c = min(c + vec3(stars(d)), vec3(1.0));
    }
    // 地平线下暗盘：眼睛 Y < 63 时，y = -4 平面（雾距离按 y = -16 的顶点算），黑色 + 天空雾。
    if P.dark_disc != 0u && frame.cam_pos.y < 63.0 {
        let s2 = disc_s(d, -4.0);
        if s2 <= 1.0 {
            c = mix(vec3(0.0), f.color, sky_fog_value(s2, f.sky_end));
        }
    }
    textureStore(hdr_out, p, vec4(srgb_to_linear(clamp(c, vec3(0.0), vec3(1.0))), 1.0));
}
