// 光影包用的实体顶点：把 mobs.wgsl 那种"模型 + 骨头 + 实例"展开成一个个顶点，一次处理一个四边形，顺便算切线。
// 输出 12 个字一个顶点：位置 3、颜色（unorm8×4）、uv 2、覆盖层坐标（i16×2）、光照（i16×2）、法线（snorm8）、切线（snorm8）、贴图块中心 2。

struct Mob { root: array<vec4<f32>, 3>, uv_light: vec4<f32>, tint: vec4<f32>, info: vec4<u32> }
struct Bone { m: array<vec4<f32>, 3> }
struct Push {
    first_quad: u32,
    quads: u32,
    first_mob: u32,
    // 写到第几个四边形起
    out_quad: u32,
    total: u32,
    pad: u32,
    // 贴图坐标乘多少
    scale: vec2<f32>,
}

@group(0) @binding(0) var<storage, read> vertices: array<u32>;
@group(0) @binding(1) var<storage, read> mobs: array<Mob>;
@group(0) @binding(2) var<storage, read> bones: array<Bone>;
@group(0) @binding(3) var<storage, read_write> out: array<u32>;
var<immediate> push: Push;

fn mul(m: array<vec4<f32>, 3>, v: vec4<f32>) -> vec3<f32> {
    return vec3(dot(m[0], v), dot(m[1], v), dot(m[2], v));
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= push.total {
        return;
    }
    let mob = mobs[push.first_mob + id.x / push.quads];
    let start = (push.first_quad + id.x % push.quads) * 24u;
    var pos: array<vec3<f32>, 4>;
    var uv: array<vec2<f32>, 4>;
    var normal = vec3(0.0);
    for (var i = 0u; i < 4u; i++) {
        let v = start + i * 6u;
        let last = vertices[v + 5u];
        let bone = bones[mob.info.x + (last >> 24u)];
        let p = vec3(bitcast<f32>(vertices[v]), bitcast<f32>(vertices[v + 1u]), bitcast<f32>(vertices[v + 2u]));
        pos[i] = mul(mob.root, vec4(mul(bone.m, vec4(p / 16.0, 1.0)), 1.0));
        uv[i] = (vec2(bitcast<f32>(vertices[v + 3u]), bitcast<f32>(vertices[v + 4u])) + mob.uv_light.xy) * push.scale;
        normal = mul(mob.root, vec4(mul(bone.m, vec4(unpack4x8snorm(last).xyz, 0.0)), 0.0));
    }
    let n = normalize(normal + vec3(0.0, 1e-9, 0.0));
    let e1 = pos[1] - pos[0];
    let e2 = pos[2] - pos[0];
    let d1 = uv[1] - uv[0];
    let d2 = uv[2] - uv[0];
    let den = d1.x * d2.y - d2.x * d1.y;
    let f = select(1.0 / den, 1.0, den == 0.0);
    var t = f * (d2.y * e1 - d1.y * e2);
    let b = f * (d1.x * e2 - d2.x * e1);
    t = select(vec3(1.0, 0.0, 0.0), normalize(t), dot(t, t) > 0.0);
    let side = select(1.0, -1.0, dot(b, cross(t, n)) < 0.0);
    let mid = (uv[0] + uv[1] + uv[2] + uv[3]) * 0.25;
    // 自己发光的给满方块光
    var light = vec2<u32>(round(clamp(mob.uv_light.wz, vec2(0.0), vec2(1.0)) * 240.0));
    if mob.info.y == 1u {
        light = vec2(240u, 240u);
    }
    // 受伤变红：覆盖层贴图上半边是红的（OverlayTexture.java）
    let overlay = select(10u, 3u, mob.tint.w > 0.0) << 16u;
    for (var i = 0u; i < 4u; i++) {
        let o = ((push.out_quad + id.x) * 4u + i) * 12u;
        out[o] = bitcast<u32>(pos[i].x);
        out[o + 1u] = bitcast<u32>(pos[i].y);
        out[o + 2u] = bitcast<u32>(pos[i].z);
        out[o + 3u] = pack4x8unorm(vec4(mob.tint.rgb, 1.0));
        out[o + 4u] = bitcast<u32>(uv[i].x);
        out[o + 5u] = bitcast<u32>(uv[i].y);
        out[o + 6u] = overlay;
        out[o + 7u] = light.x | light.y << 16u;
        out[o + 8u] = pack4x8snorm(vec4(n, 0.0));
        out[o + 9u] = pack4x8snorm(vec4(t, side));
        out[o + 10u] = bitcast<u32>(mid.x);
        out[o + 11u] = bitcast<u32>(mid.y);
    }
}
