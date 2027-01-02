// 实体、掉落物、粒子、第一人称手：CPU 每帧把顶点算好（相对相机），这里只做投影和贴图，写进 G-buffer。
// 贴图：tex = 0 用玩家皮肤，1 用方块贴图数组（第 layer 层），2 用 64×64 的大图数组，3 用界面图集，4 纯白，5 竖着切成 4 层的雨雪（uv.y 一轮 = 4 层），6 大图一格一格重复铺。fs_glass 画半透明的那些（手里的玻璃、冰）。颜色在 sRGB 数值上乘（原版的顶点色）。
// G-buffer 光照的 a 通道写材质类别给原版光照模块：1 = 方块（原版方向明暗 + AO），0.5 = 实体（light.glsl 两盏方向光），
// 0.25 = 粒子（不做明暗），0.2 = 雨雪和水花（也当粒子），0.1 = 自己发光（闪电）。第一人称手（hand = 1）用自己的投影，深度压到最前面（原版画手之前清深度）。

struct EntityFrame {
    view_proj: mat4x4<f32>,
    hand_proj: mat4x4<f32>,
    light0: vec4<f32>, // w = 这一帧抖动的 x（裁剪空间）
    light1: vec4<f32>, // w = 抖动的 y
    ticks: f32, // //!glint
}

@group(0) @binding(0) var<uniform> frame: EntityFrame;
@group(0) @binding(1) var skin: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var blocks: texture_2d_array<f32>;
@group(0) @binding(4) var big: texture_2d_array<f32>;
@group(0) @binding(5) var solid_depth: texture_depth_2d;
// 方块贴图第二、三、四张（层号每过 2048 换下一张）
@group(0) @binding(7) var blocks2: texture_2d_array<f32>;
@group(0) @binding(8) var blocks3: texture_2d_array<f32>;
@group(0) @binding(9) var blocks4: texture_2d_array<f32>;
@group(0) @binding(6) var gui_atlas: texture_2d<f32>; // 存的是 sRGB 数值（告示牌的字）

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) light: vec2<f32>,
    @location(4) @interpolate(flat) info: vec4<u32>,
    @location(5) @interpolate(flat) foil: u32,
    @location(6) foil_uv: vec2<f32>,
}

struct GOut {
    @location(0) albedo: vec4<f32>,
    @location(1) normal: vec4<f32>,
    @location(2) light: vec4<f32>,
}

@vertex
fn vs_main(
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) normal: vec3<f32>,
    @location(3) color: vec4<f32>,
    @location(4) light: vec2<f32>,
    @location(5) info: vec4<u32>,
) -> VOut {
    var o: VOut;
    if info.w == 1u {
        o.pos = frame.hand_proj * vec4(pos, 1.0);
        // 反向 Z：把手的深度挤到 [0.9, 1]，永远在场景前面。
        o.pos.z = o.pos.w * 0.9 + o.pos.z * 0.1;
    } else {
        o.pos = frame.view_proj * vec4(pos, 1.0);
        // 沉浸原油投影仪的投影和框线（hand = 2、3）：DEPTH_ALWAYS，深度也挤到最前面。
        if info.w >= 2u {
            o.pos.z = o.pos.w * 0.9 + o.pos.z * 0.1;
        }
    }
    // 世界里的字（类别 6）不跟着画面抖：时间抗锯齿不给它留历史，抖了会一直闪
    if info.z == 6u {
        o.pos = vec4(o.pos.xy - vec2(frame.light0.w, frame.light1.w) * o.pos.w, o.pos.zw);
    }
    o.uv = uv;
    o.normal = normal;
    o.color = color;
    o.light = light;
    o.info = info;
    o.foil = (info.z >> 8u) & 3u;
    o.foil_uv = uv;
    if info.x == 3u && o.foil == 1u {
        o.foil_uv = vec2<f32>(f32(info.y & 65535u), f32(info.y >> 16u)) / 65535.0;
    }
    if info.x == 0u && o.foil == 2u {
        o.foil_uv = vec2<f32>(f32(info.y & 65535u), f32(info.y >> 16u)) / 64.0;
    }
    if o.foil == 3u {
        o.foil_uv = (vec2(f32((info.z >> 10u) & 2047u), f32(info.z >> 21u)) - 1024.0) / 4096.0;
    }
    o.info.z = info.z & 255u;
    return o;
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, 12.92 * x, x <= vec3(0.0031308));
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3(0.0), vec3(1.0));
    return select(pow((x + 0.055) / 1.055, vec3(2.4)), x / 12.92, x <= vec3(0.04045));
}

fn texel(v: VOut) -> vec4<f32> {
    let flat_uv = v.uv;
    switch v.info.x {
        case 0u: { return textureSampleLevel(skin, samp, flat_uv, 0.0); }
        case 1u: {
            if v.info.y >= 2048u {
                if v.info.y >= 6144u {
                    return textureSampleLevel(blocks4, samp, flat_uv, v.info.y - 6144u, 0.0);
                }
                if v.info.y >= 4096u {
                    return textureSampleLevel(blocks3, samp, flat_uv, v.info.y - 4096u, 0.0);
                }
                return textureSampleLevel(blocks2, samp, flat_uv, v.info.y - 2048u, 0.0);
            }
            return textureSampleLevel(blocks, samp, flat_uv, v.info.y, 0.0);
        }
        case 3u: {
            let c = textureSampleLevel(gui_atlas, samp, flat_uv, 0.0);
            return vec4(to_linear(c.rgb), c.a);
        }
        case 4u: { return vec4(1.0); }
        case 6u: { return textureSampleLevel(big, samp, fract(flat_uv), v.info.y, 0.0); }
        case 5u: {
            let y = fract(flat_uv.y) * 4.0;
            return textureSampleLevel(big, samp, vec2(fract(flat_uv.x), fract(y)), v.info.y + min(u32(y), 3u), 0.0);
        }
        default: { return textureSampleLevel(big, samp, flat_uv, v.info.y, 0.0); }
    }
}

fn shade(v: VOut) -> GOut {
    var o: GOut;
    o.normal = vec4(normalize(v.normal) * 0.5 + 0.5, 1.0);
    var kind = 0.5;
    if v.info.z == 2u || v.info.z == 7u {
        kind = 0.25;
    }
    if v.info.z == 3u {
        kind = 1.0;
    }
    if v.info.z == 4u {
        kind = 0.1;
    }
    if v.info.z == 5u {
        kind = 0.2;
    }
    if v.info.z == 6u {
        kind = 0.25;
        o.normal.a = 0.5;
    }
    o.light = vec4(v.light, 1.0, kind);
    return o;
}

fn painted(v: VOut, rgb: vec3<f32>) -> vec3<f32> {
    if v.foil == 0u { return rgb; }
    // 物品用单张模型的坐标，成人盔甲贴在 64×64 层的上半张。
    let armor = v.foil == 2u;
    // RenderTypes.itemCutoutGlint：8 倍图集坐标。16 像素的普通物品和界面图标同密度，大图为 64 像素。
    let item_scale = select(0.5, 0.125, v.info.x == 1u);
    let scale = select(select(vec2(item_scale), vec2(0.16, 0.32), armor), vec2(1.0), v.foil == 3u);
    return rgb + glint_rgb(gui_atlas, glint_uv(v.foil_uv * scale, frame.ticks), armor);
}

@fragment
fn fs_main(v: VOut) -> GOut {
    let c = texel(v);
    if c.a < 0.1 {
        discard;
    }
    var o = shade(v);
    o.albedo = vec4(to_linear(painted(v, to_srgb(c.rgb) * v.color.rgb)), 1.0);
    return o;
}

// 半透明：和 terrain.wgsl 的 fs_glass 写同一套图（sRGB 数值上预乘透明度）。
@fragment
fn fs_glass(v: VOut) -> GOut {
    let t = texel(v);
    let c = vec4(t.rgb, t.a * v.color.a);
    // 阴影随亮度渐隐，不走普通模型的 ALPHA_CUTOUT。
    if (c.a < 0.1 && v.info.z != 7u) || c.a == 0.0 || textureLoad(solid_depth, vec2<i32>(v.pos.xy), 0) > v.pos.z {
        discard;
    }
    var o = shade(v);
    var rgb = painted(v, to_srgb(c.rgb) * v.color.rgb);
    if v.info.w >= 2u {
        // 满亮（LightTexture.FULL_BRIGHT）
        o.light = vec4(1.0, 1.0, 1.0, o.light.w);
    }
    if v.info.w == 2u {
        // rendertype_projection.fsh：每个贴图像素按时间随机亮一点（×1 ~ ×1.25）；时间放在 light.y
        let size = vec2<f32>(textureDimensions(blocks).xy);
        let cell = floor(size * fract(v.uv)) * v.light.y;
        let n = fract(sin(dot(cell, vec2(12.9898, 78.233))) * 43758.5453);
        rgb = rgb * (1.0 + 0.25 * n);
    }
    o.albedo = vec4(rgb * c.a, c.a);
    return o;
}
