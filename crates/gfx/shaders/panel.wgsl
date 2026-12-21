// 界面里的立体模型（改枪界面、打印机预览）：顶点格式和 mobs.wgsl 一样，直接算好亮暗画到最终画面上。
// fx：枪口火焰、曳光、爆炸、烟、血、镜片上的准星。顶点在 CPU 上已经投影好，只贴图、查深度、混合。

struct Mob { root: array<vec4<f32>, 3>, uv_light: vec4<f32>, tint: vec4<f32>, info: vec4<u32> }
struct Bone { m: array<vec4<f32>, 3> }
struct Push { mat: mat4x4<f32>, atlas: vec4<f32> }

@group(0) @binding(0) var<storage, read> mobs: array<Mob>;
@group(0) @binding(1) var<storage, read> bones: array<Bone>;
@group(0) @binding(2) var tex: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;
@group(1) @binding(0) var depth: texture_depth_2d;
@group(2) @binding(2) var mask: texture_2d<f32>;
var<immediate> push: Push;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) @interpolate(flat) tint: vec4<f32>,
    @location(3) @interpolate(flat) glow: u32,
}

fn mul(m: array<vec4<f32>, 3>, v: vec4<f32>) -> vec3<f32> {
    return vec3(dot(m[0], v), dot(m[1], v), dot(m[2], v));
}
fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, 12.92 * x, x <= vec3(0.0031308));
}
fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3(0.0), vec3(1.0));
    return select(pow((x + 0.055) / 1.055, vec3(2.4)), x / 12.92, x <= vec3(0.04045));
}

@vertex
fn vs_main(@location(0) pos: vec3<f32>, @location(1) uv: vec2<f32>, @location(2) normal: vec4<f32>, @location(3) bone: vec4<u32>, @builtin(instance_index) i: u32) -> VOut {
    let mob = mobs[i];
    let b = bones[mob.info.x + bone.w];
    var o: VOut;
    o.pos = push.mat * vec4(mul(mob.root, vec4(mul(b.m, vec4(pos / 16.0, 1.0)), 1.0)), 1.0);
    o.uv = uv;
    o.normal = mul(mob.root, vec4(mul(b.m, vec4(normal.xyz, 0.0)), 0.0));
    o.tint = mob.tint;
    o.glow = mob.info.y;
    return o;
}

// Lighting.setupFor3DItems 的两盏灯。
@fragment
fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    let c = textureSampleLevel(tex, samp, v.uv, 0.0);
    if c.a < 0.1 {
        discard;
    }
    let n = normalize(v.normal);
    let l = min(1.0, 0.6 * (max(0.0, dot(n, vec3(0.16169, 0.80845, -0.565915))) + max(0.0, dot(n, vec3(-0.16169, 0.80845, 0.565915)))) + 0.4);
    let k = select(l, 1.0, v.glow == 1u);
    return vec4(to_linear(to_srgb(c.rgb) * v.tint.rgb * k), 1.0);
}

struct FOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) uv2: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) @interpolate(flat) flags: u32,
}

@vertex
fn vs_fx(@location(0) pos: vec4<f32>, @location(1) uv: vec4<f32>, @location(2) color: vec4<f32>, @location(3) flags: u32) -> FOut {
    return FOut(pos, uv.xy, uv.zw, color, flags);
}

// flags：1 = 看深度（被挡住就不画），2 = 乘遮罩的透明度。
@fragment
fn fs_fx(v: FOut) -> @location(0) vec4<f32> {
    if (v.flags & 1u) != 0u && textureLoad(depth, vec2<i32>(v.pos.xy), 0) > v.pos.z {
        discard;
    }
    let c = textureSampleLevel(tex, samp, v.uv, 0.0);
    var a = c.a * v.color.a;
    if (v.flags & 2u) != 0u {
        if any(v.uv2 < vec2(0.0)) || any(v.uv2 > vec2(1.0)) {
            discard;
        }
        a *= textureSampleLevel(mask, samp, v.uv2, 0.0).a;
    }
    if a <= 0.001 {
        discard;
    }
    return vec4(to_linear(min(to_srgb(c.rgb) * v.color.rgb, vec3(1.0))) * a, a);
}
