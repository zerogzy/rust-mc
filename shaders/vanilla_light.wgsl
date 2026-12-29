//! name: 原版光照和雾
//! kind: lighting
//!
//! 照原版 26.3 写：顶点色（平滑光照 AO × 方向明暗 0.5/1/0.8/0.6）× 光照贴图（lightmap.fsh，双线性采样）× 贴图，
//! 再加雾（fog.glsl：环境雾用球面距离，渲染距离雾用柱面距离；雾色照 AtmosphericFogEnvironment + FogRenderer）。
//! 整条计算在 sRGB 数值上做（原版就是这样），最后转回线性交给后面。天空像素写 0，由“原版天空”补。
//!
//! section: 光照贴图
//! param flicker: bool = true "方块光闪烁"
//! section: 雾
//! param fog_on: bool = true "开雾"
//! param fog_mode: enum = 1 [原版（按视距）|超视距（按远景最远距离）] "雾的距离"
//! param fog_scale: float = 1.0 [0.1, 10] "雾距离倍数"

// ---- 原版雾色和雾距离（三个原版模块各算一遍，结果一样）----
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
    // 雾用的“渲染距离”。超视距时环境雾按 32 区块时原版的比例放大到远景最远处；没有远景（env[10].z 是 0）就照原版。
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
    f.color = frame.env[1].rgb; // 客户端照 AtmosphericFogEnvironment、FogRenderer 算好的（client 的 fog.rs）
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

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, 12.92 * x, x <= vec3(0.0031308));
}

// ---- lightmap.fsh ----
fn get_brightness(l: f32) -> f32 {
    return l / (4.0 - 3.0 * l);
}

fn not_gamma(c: vec3<f32>) -> vec3<f32> {
    let m = max(max(c.x, c.y), c.z);
    if m <= 0.0 {
        return vec3(0.0);
    }
    let inv = 1.0 - m;
    let scaled = 1.0 - inv * inv * inv * inv;
    return c * (scaled / m);
}

// 光照贴图一个纹素：i = 方块光等级，j = 天空光等级。结果按 8 位量化（原版存在 RGBA8 里）。
fn lightmap_texel(i: f32, j: f32) -> vec3<f32> {
    let block_level = i / 15.0;
    let sky_level = j / 15.0;
    let block_brightness = get_brightness(block_level) * select(1.4, frame.env[7].w, P.flicker != 0u);
    let sky_brightness = get_brightness(sky_level) * frame.env[7].x;
    var color = frame.env[4].rgb; // 环境光（没有夜视）
    color += frame.env[3].rgb * sky_brightness;
    let pm = (2.0 * block_level - 1.0) * (2.0 * block_level - 1.0);
    let block_color = mix(frame.env[5].rgb, vec3(1.0), 0.9 * pm);
    color += block_color * block_brightness;
    // 夜视（NightVisionFactor）：env[11].w 的小数部分 / 0.99
    let night = fract(frame.env[11].w) / 0.99;
    let top = max(color.r, max(color.g, color.b));
    if night > 0.0 && top < 1.0 && top > 0.0 {
        color = mix(color, color / top, night);
    }
    color = clamp(color, vec3(0.0), vec3(1.0));
    color = mix(color, not_gamma(color), frame.env[10].y);
    return round(color * 255.0) / 255.0;
}

// sample_lightmap：uv = 平滑光照值（0..240）/256 + 0.5/16，夹在 [0.5/16, 15.5/16]，线性过滤。
fn sample_lightmap(blk240: f32, sky240: f32) -> vec3<f32> {
    let x = clamp(blk240 / 16.0, 0.0, 15.0);
    let y = clamp(sky240 / 16.0, 0.0, 15.0);
    let x0 = floor(x);
    let y0 = floor(y);
    let x1 = min(x0 + 1.0, 15.0);
    let y1 = min(y0 + 1.0, 15.0);
    let fx = x - x0;
    let fy = y - y0;
    let a = mix(lightmap_texel(x0, y0), lightmap_texel(x1, y0), fx);
    let b = mix(lightmap_texel(x0, y1), lightmap_texel(x1, y1), fx);
    return mix(a, b, fy);
}

// 一个像素算完光和雾的颜色（线性）。albedo 是 sRGB 数值，depth 不能是 0（天空）。
fn shade_pixel(id: vec2<u32>, depth: f32, albedo: vec3<f32>) -> vec3<f32> {
    let p = vec2<i32>(id);
    let uv = pixel_uv(id);
    let n = textureLoad(g_normal, p, 0).xyz * 2.0 - 1.0;
    let lt = textureLoad(g_light, p, 0);

    // G-buffer 光照 a 通道 = 材质类别：1 方块，0.5 实体，0.25 粒子。
    var vcol = 1.0;
    if lt.a > 0.75 {
        // CardinalLighting.DEFAULT：下 0.5 上 1 南北 0.8 东西 0.6；顶点色 = AO 灰度 × 方向明暗，8 位截断。
        var shade = 0.6;
        if n.y > 0.5 {
            shade = 1.0;
        } else if n.y < -0.5 {
            shade = 0.5;
        } else if abs(n.z) > 0.5 {
            shade = 0.8;
        }
        vcol = floor(lt.b * shade * 255.0) / 255.0;
    } else if lt.a > 0.375 {
        // light.glsl：两盏方向光（Lighting 的主世界方向），0.6 强度 + 0.4 环境，最多 1。
        let l0 = normalize(vec3(0.2, 1.0, -0.7));
        let l1 = normalize(vec3(-0.2, 1.0, 0.7));
        let nn = normalize(n);
        vcol = min(1.0, (max(dot(l0, nn), 0.0) + max(dot(l1, nn), 0.0)) * 0.6 + 0.4);
    }
    var c = albedo * vcol * sample_lightmap(lt.g * 240.0, lt.r * 240.0);
    // 闪电自己发光，也不进雾
    let glow = lt.a < 0.15;
    if glow {
        c = albedo;
    }

    if P.fog_on != 0u && !glow {
        let f = vanilla_fog(P.fog_mode, P.fog_scale);
        let rel = rel_pos(uv, depth);
        let sph = length(rel);
        let cyl = max(length(rel.xz), abs(rel.y));
        let v = max(linear_fog_value(sph, f.env_start, f.env_end), linear_fog_value(cyl, f.rd_start, f.rd_end));
        c = mix(c, f.color, v);
    }
    return srgb_to_linear(clamp(c, vec3(0.0), vec3(1.0)));
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<u32>(frame.resolution.xy);
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    let p = vec2<i32>(id.xy);
    let depth = textureLoad(g_depth, p, 0);
    if depth <= 0.0 {
        textureStore(hdr_out, p, vec4(0.0));
        return;
    }
    let albedo = linear_to_srgb(textureLoad(g_albedo, p, 0).rgb);
    textureStore(hdr_out, p, vec4(shade_pixel(id.xy, depth, albedo), 1.0));
}

// 存进半精度图再读出来的值：显卡写图时直接截掉低位（NVIDIA 实测；quantizeToF16 是四舍五入，约 15% 的水面像素会差一级）。
fn half3(c: vec3<f32>) -> vec3<f32> {
    return bitcast<vec3<f32>>(bitcast<vec3<u32>>(c) & vec3(0xffffe000u));
}

// 半透明物体（水、玻璃）一遍做完：还原底色、算光、盖到画面上（在 sRGB 数值上混合，原版的方式）。
// 和 glass_resolve.wgsl → main → glass_over.wgsl 三遍算出来的一样，half3 就是那三遍中间存进半精度图的那一下。
@compute @workgroup_size(8, 8)
fn glass_over(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<u32>(frame.resolution.xy);
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    let p = vec2<i32>(id.xy);
    let src = textureLoad(hdr_in, p, 0);
    let g = textureLoad(g_albedo, p, 0);
    // 头在水里、岩浆里、细雪里：叠加层按半透明物体自己的颜色算雾。没有半透明物体的像素也要写（写 0）：
    // 只写一部分的图显卡压缩不了，叠加层读它要慢一倍，省下的又赔回去
    let keep = frame.env[11].x > 0.5;
    if g.a <= 0.0 {
        if keep {
            textureStore(glass_lit_w, p, vec4(0.0));
        }
        textureStore(hdr_out, p, src);
        return;
    }
    let depth = textureLoad(g_depth, p, 0);
    var lit = vec3(0.0);
    if depth > 0.0 {
        let albedo = linear_to_srgb(half3(srgb_to_linear(g.rgb / g.a)));
        lit = half3(shade_pixel(id.xy, depth, albedo));
    }
    if keep {
        textureStore(glass_lit_w, p, vec4(lit, 1.0));
    }
    let c = mix(linear_to_srgb(src.rgb), linear_to_srgb(lit), half3(vec3(g.a)));
    textureStore(hdr_out, p, vec4(srgb_to_linear(c), src.a));
}
