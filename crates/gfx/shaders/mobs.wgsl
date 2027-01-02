// 动物：所有模型的顶点只上传一次（每个顶点记着自己属于第几根骨头），每帧只传骨头矩阵和每只动物的几个数。
// 一种模型一次实例化绘制。写进和 entity.wgsl 一样的 G-buffer；vs_shadow 画进阴影贴图。

struct Mob {
    root: array<vec4<f32>, 3>,   // 模型空间（格）→ 相对相机
    uv_light: vec4<f32>,         // xy 皮肤在图集里的左上角（像素），zw 天空光、方块光
    tint: vec4<f32>,             // rgb 乘的颜色（sRGB 数值），w = 受伤变红多少，负的是变白多少
    info: vec4<u32>,             // x 第一根骨头，y 1 = 自己发光（夜里的眼睛），z 镜筒的洞（两个矩阵在 bones 里的位置 + 1），w 1 = 洞是椭圆
}
struct Bone { m: array<vec4<f32>, 3> }
struct Push { mat: mat4x4<f32>, atlas: vec4<f32> }

@group(0) @binding(0) var<storage, read> mobs: array<Mob>;
@group(0) @binding(1) var<storage, read> bones: array<Bone>;
@group(0) @binding(2) var skins: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;
@group(0) @binding(4) var gui_atlas: texture_2d<f32>; // //!glint
var<immediate> push: Push;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) light: vec2<f32>,
    @location(3) @interpolate(flat) tint: vec4<f32>,
    @location(4) @interpolate(flat) glow: u32,
    @location(5) near: vec3<f32>,
    @location(6) far: vec3<f32>,
    @location(7) @interpolate(flat) hole: u32,
    @location(8) foil_uv: vec2<f32>,
}
struct GOut {
    @location(0) albedo: vec4<f32>,
    @location(1) normal: vec4<f32>,
    @location(2) light: vec4<f32>,
}

fn mul(m: array<vec4<f32>, 3>, v: vec4<f32>) -> vec3<f32> {
    return vec3(dot(m[0], v), dot(m[1], v), dot(m[2], v));
}

@vertex
fn vs_main(@location(0) pos: vec3<f32>, @location(1) uv: vec2<f32>, @location(2) normal: vec4<f32>, @location(3) bone: vec4<u32>, @builtin(instance_index) i: u32) -> VOut {
    let mob = mobs[i];
    let b = bones[mob.info.x + bone.w];
    var o: VOut;
    let at = vec4(mul(mob.root, vec4(mul(b.m, vec4(pos / 16.0, 1.0)), 1.0)), 1.0);
    o.pos = push.mat * at;
    if mob.info.z != 0u {
        o.near = mul(bones[mob.info.z - 1u].m, at);
        o.far = mul(bones[mob.info.z].m, at);
        o.hole = mob.info.w + 1u;
    }
    o.uv = (uv + mob.uv_light.xy) * push.atlas.xy;
    o.normal = mul(mob.root, vec4(mul(b.m, vec4(normal.xyz, 0.0)), 0.0));
    o.light = mob.uv_light.zw;
    o.tint = mob.tint;
    o.glow = mob.info.y;
    if o.glow == 2u || o.glow == 3u {
        let size = vec2(64.0, select(32.0, 64.0, o.glow == 3u));
        o.foil_uv = glint_uv(uv / size * 0.16, push.atlas.z);
    }
    return o;
}

@vertex
fn vs_shadow(@location(0) pos: vec3<f32>, @location(3) bone: vec4<u32>, @builtin(instance_index) i: u32) -> @builtin(position) vec4<f32> {
    let mob = mobs[i];
    return push.mat * vec4(mul(mob.root, vec4(mul(bones[mob.info.x + bone.w].m, vec4(pos / 16.0, 1.0)), 1.0)), 1.0);
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, 12.92 * x, x <= vec3(0.0031308));
}
fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3(0.0), vec3(1.0));
    return select(pow((x + 0.055) / 1.055, vec3(2.4)), x / 12.92, x <= vec3(0.04045));
}

@fragment
fn fs_main(v: VOut) -> GOut {
    let c = textureSampleLevel(skins, samp, v.uv, 0.0);
    if c.a < 0.1 {
        discard;
    }
    // 瞄准镜里面的洞：镜片那一块不画枪，直接看到后面的世界
    if v.hole != 0u && v.near.z > 0.0 && v.far.z > 0.0 {
        let a = abs(v.near.xy / v.near.z);
        let b = abs(v.far.xy / v.far.z);
        let inside = select(length(a / vec2(1.0, 0.81)) < 1.0, max(a.x, a.y) < 1.0, v.hole == 1u);
        if inside && max(b.x, b.y) < 1.0 {
            discard;
        }
    }
    var o: GOut;
    var rgb = mix(to_srgb(c.rgb) * v.tint.rgb, select(vec3(1.0, 0.0, 0.0), vec3(1.0), v.tint.w < 0.0), abs(v.tint.w));
    if v.glow == 2u || v.glow == 3u {
        rgb += glint_rgb(gui_atlas, v.foil_uv, true);
    }
    o.albedo = vec4(to_linear(rgb), 1.0);
    o.normal = vec4(normalize(v.normal) * 0.5 + 0.5, 1.0);
    o.light = vec4(v.light, 1.0, select(0.5, 0.1, v.glow == 1u));
    return o;
}
