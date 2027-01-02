//! name: 界面叠加（系统）
//! kind: generic
//!
//! 光影模块链之后跑，只跑有东西的那一块（P._unused.xy = 左上角像素，z = 有没有半透明物体：0 没有，
//! 1 有，2 有而且盖上去以后别的模块没再改过颜色）：
//! 1. 方块选中框：照原版 LevelRenderer.submitBlockOutline + rendertype_lines.vsh —— 方块轮廓形状的每条棱，
//!    黑色 alpha 102/255，线宽 max(2.5, 屏幕宽/1920 × 2.5) 像素，整体往相机缩 1/256（防止和方块面打架），做深度测试。
//! 2. 准星：照原版 Hud.extractCrosshair —— gui/sprites/hud/crosshair.png（15×15）放在 GUI 缩放后的屏幕正中，
//!    INVERT 混合（结果 = 贴图 × (1 − 底色) + 底色 × (1 − 贴图)），贴图透明处不画。
//! 都在 sRGB 数值上算。数据：选中框的棱在 frame.lines；frame.env[11].w = 标志（bit1 准星 bit2 要调亮度，bit4..7 是界面缩放，bit8..13 是模组的整屏效果），
//! frame.env[5].w = 准星偏多少像素（(x+2048)×4096 + y+2048，动态准星用）。

const CROSS_W: u32 = __CROSS_W__;
const CROSS_H: u32 = __CROSS_H__;
const CROSS: array<u32, __CROSS_N__> = array<u32, __CROSS_N__>(__CROSS_DATA__);

fn invert_sprite(c: vec3<f32>, index: u32) -> vec3<f32> {
    let w = CROSS[index];
    let t = vec3<f32>(f32(w & 255u), f32((w >> 8u) & 255u), f32((w >> 16u) & 255u)) / 255.0;
    return select(c, t * (1.0 - c) + c * (1.0 - t), (w >> 24u) != 0u);
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, 12.92 * x, x <= vec3(0.0031308));
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3(0.0), vec3(1.0));
    return select(pow((x + 0.055) / 1.055, vec3(2.4)), x / 12.92, x <= vec3(0.04045));
}

// 一条棱是否盖住这个像素（并且没被场景挡住）。端点已经投影到像素坐标。
fn edge_hit(px: vec2<f32>, a: vec3<f32>, b: vec3<f32>, scene: f32) -> bool {
    let d = b.xy - a.xy;
    let len2 = dot(d, d);
    if len2 < 1e-6 {
        return false;
    }
    let t = dot(px - a.xy, d) / len2;
    if t < 0.0 || t > 1.0 || length(px - (a.xy + d * t)) > frame.jitter.w {
        return false;
    }
    // 深度在屏幕空间线性插值（z/w），反向 Z：线比场景近（值大）才画。
    return mix(a.z, b.z, t) >= scene;
}

// 亮度选项（原版 lightmap.fsh 的 notGamma 那条曲线）。
fn not_gamma(c: vec3<f32>) -> vec3<f32> {
    let m = max(max(c.x, c.y), c.z);
    if m <= 0.0 {
        return c;
    }
    let inv = 1.0 - min(m, 1.0);
    return c * ((1.0 - inv * inv * inv * inv) / m);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let id = gid + vec3(vec2<u32>(P._unused.xy), 0u);
    let size = vec2<u32>(frame.resolution.xy);
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    let p = vec2<i32>(id.xy);
    let src = textureLoad(hdr_in, p, 0);
    var c = to_srgb(src.rgb);
    let info = frame.env[11];
    let flags = u32(info.w);
    let px = vec2<f32>(id.xy) + 0.5;
    // “原版光照”自己按亮度选项算光照贴图；别的光照在这里整体调，0.5 = 不变。
    if (flags & 4u) != 0u {
        c = clamp(mix(c, not_gamma(c), (frame.env[10].y - 0.5) * 0.6), vec3(0.0), vec3(1.0));
    }

    // 头在水 / 岩浆 / 细雪里：整个画面盖一层原版的雾（env[11]：x 哪一种，y 水下视觉 0..1，z 整数部分 = 头顶到水面几格，小数部分 = 这里有多亮）。
    // 全黑的像素不动：光影的电影黑边。
    if info.x > 0.5 && any(c > vec3(0.0)) {
        let depth = textureLoad(g_depth, p, 0);
        var d = 1e5;
        if depth > 0.0 {
            d = length(surface_pos(p, pixel_uv(id.xy), depth));
        }
        // 往上看时只算到水面为止，不然水面和天都被雾盖住
        let up = view_dir(pixel_uv(id.xy)).y;
        if up > 0.0 {
            d = min(d, (floor(info.z) + 0.5) / up);
        }
        var fog = frame.fog_in.rgb;
        var near = frame.water_fog.x;
        var far = frame.water_fog.y;
        if info.x > 2.5 {
            near = 0.0;
            far = 2.0;
        } else if info.x > 1.5 {
            near = 0.25;
            far = 1.0;
        } else {
            fog *= max(fract(info.z), 0.1);
        }
        if depth < 0.9 {
            let far_fog = clamp((d - near) / (far - near), 0.0, 1.0);
            // 半透明物体不在 g_depth 里，按它自己的远近算雾，背景按背景的（原版每个面各算各的）。几层叠着的都按最近那层算。
            // 这时 g_albedo 绑的是它叠加后的颜色（a = 覆盖率，截成半精度，和盖上去时一样），g_normal 是算完光的它，g_light 是它的深度。
            var a = 0.0;
            var near_fog = far_fog;
            var own = c;
            if P._unused.z > 0.5 {
                let z = textureLoad(g_light, p, 0).r;
                if z > 0.0 {
                    a = bitcast<f32>(bitcast<u32>(textureLoad(g_albedo, p, 0).a) & 0xffffe000u);
                    near_fog = min(far_fog, clamp((length(rel_pos(pixel_uv(id.xy), z)) - near) / (far - near), 0.0, 1.0));
                }
                // 盖上去以后颜色没再变过，画面里属于它的那一份就是它自己的颜色；不然拿画面的颜色代替
                if P._unused.z > 1.5 && (flags & 4u) == 0u {
                    own = to_srgb(textureLoad(g_normal, p, 0).rgb);
                }
            }
            c = max(c * (1.0 - far_fog) + own * a * (far_fog - near_fog) + fog * mix(far_fog, near_fog, a), vec3(0.0));
        }
    }

    let n = u32(frame.jitter.z);
    if n > 0u && all(px >= frame.line_box.xy) && all(px <= frame.line_box.zw) {
        let scene = textureLoad(g_depth, p, 0);
        for (var i = 0u; i < n; i++) {
            if edge_hit(px, frame.lines[i * 2u].xyz, frame.lines[i * 2u + 1u].xyz, scene) {
                c = c * (1.0 - 102.0 / 255.0);
            }
        }
    }

    if (flags & 10u) != 0u && CROSS_W > 0u {
        let s = f32(max((flags >> 4u) & 15u, 1u));
        let gw = ceil(frame.resolution.x / s);
        let gh = ceil(frame.resolution.y / s);
        let x0 = floor((gw - f32(CROSS_W)) / 2.0);
        let y0 = floor((gh - f32(CROSS_H)) / 2.0);
        let off = u32(frame.env[5].w);
        let shift = select(vec2<f32>(0.0), vec2<f32>(vec2<i32>(i32(off >> 12u), i32(off & 4095u)) - 2048), (flags & 2u) != 0u);
        let g = floor((vec2<f32>(id.xy) - shift) / s) - vec2(x0, y0);
        if (flags & 2u) != 0u && g.x >= 0.0 && g.y >= 0.0 && g.x < f32(CROSS_W) && g.y < f32(CROSS_H) {
            c = invert_sprite(c, u32(g.y) * CROSS_W + u32(g.x));
        }
        // Hud.extractCrosshair：准星图后接两张 16×4 的进度图和一张 16×16 满蓄力图。
        let attack = u32(frame.water_fog.z);
        let a = floor((vec2<f32>(id.xy) - shift) / s) - vec2(floor(gw / 2.0) - 8.0, floor(gh / 2.0) + 9.0);
        if attack > 0u && a.x >= 0.0 && a.x < 16.0 && a.y >= 0.0 && a.y < 16.0 {
            let base = CROSS_W * CROSS_H + u32(a.y) * 16u + u32(a.x);
            if attack == 18u {
                c = invert_sprite(c, base + 128u);
            } else if a.y < 4.0 {
                c = invert_sprite(c, base);
                if u32(a.x) + 1u < attack {
                    c = invert_sprite(c, base + 64u);
                }
            }
        }
    }
    // 枪的准星：中间一个方框，左、右、下三条线，越不准张得越开（env[5].w = 张开多少）
    if (flags & 8u) != 0u {
        let s = f32(max((flags >> 4u) & 15u, 1u));
        let q = (px - frame.resolution.xy * 0.5) / s;
        let a = max(abs(q.x), abs(q.y));
        if a >= 1.923 && a < 2.692 {
            c = mix(c, vec3(1.0), 0.157);
        }
        let off = 3.2 * frame.env[5].w;
        let l = -q.x - off;
        let r = q.x - off;
        let b = q.y - off;
        let row = abs(q.y) < 0.385;
        let left = row && (l >= 2.2 && l < 3.0 || l >= 5.4 && l < 15.0);
        let right = row && (r >= 2.19 && r < 2.96 || r >= 5.27 && r < 14.5);
        let down = abs(q.x) < 0.385 && (b >= 2.19 && b < 2.93 || b >= 5.14 && b < 14.0);
        if left || right || down {
            c = 1.0 - c;
        }
    }
    textureStore(hdr_out, p, vec4(to_linear(c), src.a));
}
