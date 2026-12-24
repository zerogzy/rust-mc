//!foliage
//!cover
// 阴影贴图：从主光源方向正交看过去，只写深度。一次处理一级（push 的是动态 uniform 偏移）。
// cs_cull：挑出落在这一级范围里的区段，只画朝着光的面；vs_main / fs_main：和 terrain.wgsl 一样从面缓冲现算顶点。
// 每级两份绘制命令：实心的 6 个朝向一份（只写深度，没有片元着色器），
// 镂空和斜面、跨在远景两级交界上的一份（fs_cut 查贴图透明度、裁圈）。最近一级全用 fs_cut：树叶照着洞漏光。

struct Cascade {
    mat: mat4x4<f32>,       // 相对相机的位置 → 阴影裁剪空间（z：0 = 离光最近，1 = 最远）
    cam_block: vec4<i32>,
    cam_frac: vec4<f32>,
    light: vec4<f32>,       // 指向光源；w = 1 有的地方该画的那级远景还没到
    params: vec4<u32>,      // x 槽位上限 y 最多绘制数 z 最高远景级 w 第几级阴影
    radii: array<vec4<f32>, 2>,
    wind: vec4<f32>,
}

@group(0) @binding(0) var<uniform> c: Cascade;
@group(0) @binding(1) var<storage, read> faces: array<vec2<u32>>;
@group(0) @binding(2) var<storage, read> metas: array<u32>;
@group(0) @binding(3) var<storage, read_write> draws: array<u32>;
@group(0) @binding(4) var<storage, read_write> counters: array<atomic<u32>>;

struct Quad {
    pos: array<f32, 12>,
    uv: array<f32, 8>,
    layer: u32,
    flags: u32,
    tint: u32,
    _pad: u32,
}
struct Material {
    base: u32,
    overlay: u32,
    flags: u32,
    _pad: u32,
    tint: vec4<f32>,
}
@group(0) @binding(5) var<storage, read> quads: array<Quad>;
@group(0) @binding(6) var<storage, read> materials: array<Material>;
@group(0) @binding(7) var tex: texture_2d_array<f32>;
@group(0) @binding(8) var big: texture_2d_array<f32>;
@group(0) @binding(9) var samp: sampler;

@group(0) @binding(10) var<storage, read> cover: array<u32>;
// 方块贴图第二、三、四张（层号每过 2048 换下一张）
@group(0) @binding(11) var tex2: texture_2d_array<f32>;
@group(0) @binding(13) var tex3: texture_2d_array<f32>;
@group(0) @binding(14) var tex4: texture_2d_array<f32>;

// 物体（船）的变换，见 terrain.wgsl 的 Body；c.wind.z = 这一帧从第几个起（位模式）。区段元数据第 14 字 = 物体编号 + 1。
struct Body {
    r0: vec4<f32>,
    r1: vec4<f32>,
    r2: vec4<f32>,
    dry_lo: vec4<i32>,
    dry_dim: vec4<u32>,
    dry_s: vec4<f32>,
}
@group(0) @binding(12) var<storage, read> bodies: array<Body>;

fn body_at(k: u32) -> Body {
    return bodies[bitcast<u32>(c.wind.z) + k];
}

fn small_alpha(uv: vec2<f32>, layer: u32) -> f32 {
    if layer >= 2048u {
        if layer >= 6144u {
            return textureSampleLevel(tex4, samp, uv, layer - 6144u, 0.0).a;
        }
        if layer >= 4096u {
            return textureSampleLevel(tex3, samp, uv, layer - 4096u, 0.0).a;
        }
        return textureSampleLevel(tex2, samp, uv, layer - 2048u, 0.0).a;
    }
    return textureSampleLevel(tex, samp, uv, layer, 0.0).a;
}

fn top_level() -> u32 {
    return c.params.z;
}
fn gaps() -> bool {
    return c.light.w != 0.0;
}

fn radius(level: u32) -> f32 {
    return c.radii[level / 4u][level % 4u];
}

fn ring(level: u32) -> vec2<f32> {
    let band = 4.0 * f32(1u << level);
    let inner = select(0.0, radius(max(level, 1u) - 1u) - band, level > 0u);
    let outer = select(radius(level), 3.0e38, level >= c.params.z);
    return vec2(inner, outer);
}

// 叶片、花草的影子画到多远（格）；再远的用替身，影子本来就糊。
const FINE: f32 = 12.0;

@compute @workgroup_size(64)
fn cs_cull(@builtin(global_invocation_id) id: vec3<u32>) {
    let slot = id.x;
    if slot >= c.params.x {
        return;
    }
    let m = slot * 16u;
    var total = 0u;
    for (var d = 0u; d < 9u; d++) {
        total += metas[m + 4u + d];
    }
    if total == 0u {
        return;
    }
    let sc = metas[m + 13u];
    let h = f32(16u << (sc & 0xffu));
    var ext = vec3(h, f32(16u << ((sc >> 8u) & 0xffu)), h) * 0.5;
    let origin = vec3<i32>(i32(metas[m]), i32(metas[m + 1u]), i32(metas[m + 2u]));
    var mid = vec3<f32>(origin - c.cam_block.xyz) - c.cam_frac.xyz + ext;
    let body = metas[m + 14u];
    var l = c.light.xyz;
    if body != 0u {
        // 船的区段：中心转过去，半边长按 |R| 放大；朝光的面按船局部坐标里的光方向挑。
        let b = body_at(body - 1u);
        let lc = vec3<f32>(origin) + ext;
        mid = vec3(dot(b.r0.xyz, lc) + b.r0.w, dot(b.r1.xyz, lc) + b.r1.w, dot(b.r2.xyz, lc) + b.r2.w);
        ext = vec3(dot(abs(b.r0.xyz), ext), dot(abs(b.r1.xyz), ext), dot(abs(b.r2.xyz), ext));
        l = l.x * b.r0.xyz + l.y * b.r1.xyz + l.z * b.r2.xyz;
    }
    // 正交投影：中心 ± 半边长在各轴上的投影。
    let p = (c.mat * vec4(mid, 1.0)).xyz;
    let ax = vec3(c.mat[0].x, c.mat[1].x, c.mat[2].x);
    let ay = vec3(c.mat[0].y, c.mat[1].y, c.mat[2].y);
    let az = vec3(c.mat[0].z, c.mat[1].z, c.mat[2].z);
    let e = vec3(dot(abs(ax), ext), dot(abs(ay), ext), dot(abs(az), ext));
    if abs(p.x) - e.x > 1.0 || abs(p.y) - e.y > 1.0 || p.z - e.z > 1.0 || p.z + e.z < 0.0 {
        return;
    }
    // 不归这一级远景负责的区段不画。
    let r = ring(sc >> 16u);
    let near = length(max(abs(mid.xz) - ext.xz, vec2(0.0)));
    let far = length(abs(mid.xz) + ext.xz);
    if body == 0u && !gaps() && (near >= r.y || far < r.x) {
        return;
    }
    var lit = array<bool, 6>((l.x > 0.0), (l.x < 0.0), (l.y > 0.0), (l.y < 0.0), (l.z > 0.0), (l.z < 0.0));
    let casc = c.params.w;
    let whole = casc > 0u && (body != 0u || near >= r.x + 0.5 && far < r.y - 0.5);
    // 只有最近一级看得出细节，其余用替身
    let gap = max(abs(mid) - ext, vec3(0.0));
    let detail = casc < 1u && dot(gap, gap) < FINE * FINE && (metas[m + 11u] > 0u || metas[m + 12u] == 0u);
    var off = metas[m + 3u];
    // 紧挨着的几桶并成一条命令；实心的（0..6）和后面的不混
    var start = off;
    var run = 0u;
    for (var d = 0u; d < 9u; d++) {
        let cnt = metas[m + 4u + d];
        var on = true;
        if d < 6u {
            on = lit[min(d, 5u)];
        } else if d > 6u {
            on = detail == (d == 7u);
        }
        if cnt > 0u && on {
            if run == 0u {
                start = off;
            }
            run += cnt;
        }
        off += cnt;
        if run > 0u && (d == 5u || d == 8u || !on && cnt > 0u) {
            let list = casc * 2u + select(1u, 0u, d < 6u && whole);
            let k = atomicAdd(&counters[list], 1u);
            if k < c.params.y {
                let b = (list * c.params.y + k) * 5u;
                draws[b] = run * 6u;
                draws[b + 1u] = 1u;
                draws[b + 2u] = 0u;
                draws[b + 3u] = start * 4u;
                draws[b + 4u] = slot;
            }
            run = 0u;
        }
    }
}

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) rel: vec2<f32>,
    @location(1) @interpolate(flat) level: u32,
    @location(2) uv: vec2<f32>,
    @location(3) @interpolate(flat) face: vec2<u32>,
    // 物体编号 + 1（船不按远景级数裁圈）
    @location(4) @interpolate(flat) body: u32,
}

fn model_offset(w0: u32) -> vec3<f32> {
    if (w0 & 0x10000000u) == 0u {
        return vec3(0.0);
    }
    let maxv = select(0.2, 0.1, (w0 & 0x40000000u) != 0u);
    return vec3(
        (f32((w0 >> 12u) & 15u) / 15.0 - 0.5) * 0.5,
        (f32((w0 >> 24u) & 15u) / 15.0 - 1.0) * maxv,
        (f32((w0 >> 16u) & 15u) / 15.0 - 0.5) * 0.5,
    );
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) slot: u32) -> VOut {
    let f = faces[vi >> 2u];
    let w0 = f.x;
    let corner = vi & 3u;
    let lp = vec3<i32>(i32(w0 & 15u), i32((w0 >> 4u) & 15u), i32((w0 >> 8u) & 15u));
    let m = slot * 16u;
    let origin = vec3<i32>(i32(metas[m]), i32(metas[m + 1u]), i32(metas[m + 2u]));
    let body = metas[m + 14u];
    var cam_b = c.cam_block.xyz;
    var cam_f = c.cam_frac.xyz;
    if body != 0u {
        cam_b = vec3(0);
        cam_f = vec3(0.0);
    }
    var o: VOut;
    o.face = f;
    o.body = body;
    if (w0 & 0x800000u) != 0u {
        let k = corner * 3u;
        var at = vec3(quads[f.y].pos[k], quads[f.y].pos[k + 1u], quads[f.y].pos[k + 2u]);
        let cell = vec3<f32>(origin - cam_b + lp) - cam_f;
        let kind = (quads[f.y].flags >> 22u) & 3u;
        // 叶片正反两张叠在一起，影子只要一张
        if kind == 3u && quads[f.y]._pad != 0u {
            o.pos = vec4(0.0, 0.0, 0.0, 1.0);
            return o;
        }
        if kind != 0u {
            at = sway(kind, at, vec2<f32>(origin.xz + lp.xz), cell + 0.5, c.wind, vec3(0.0));
        }
        var rel = cell + at + model_offset(w0);
        if body != 0u {
            let b = body_at(body - 1u);
            rel = vec3(dot(b.r0.xyz, rel) + b.r0.w, dot(b.r1.xyz, rel) + b.r1.w, dot(b.r2.xyz, rel) + b.r2.w);
        }
        o.pos = c.mat * vec4(rel, 1.0);
        o.rel = rel.xz;
        o.level = 0u;
        o.uv = vec2(quads[f.y].uv[corner * 2u], quads[f.y].uv[corner * 2u + 1u]);
        return o;
    }
    let w = i32(((w0 >> 12u) & 15u) + 1u);
    let h = i32(((w0 >> 16u) & 15u) + 1u);
    var n = vec3<i32>(0);
    var u = vec3<i32>(0);
    var v = vec3<i32>(0);
    switch (w0 >> 20u) & 7u {
        case 0u: { n = vec3(1, 0, 0); u = vec3(0, 1, 0); v = vec3(0, 0, 1); }
        case 1u: { u = vec3(0, 0, 1); v = vec3(0, 1, 0); }
        case 2u: { n = vec3(0, 1, 0); u = vec3(0, 0, 1); v = vec3(1, 0, 0); }
        case 3u: { u = vec3(1, 0, 0); v = vec3(0, 0, 1); }
        case 4u: { n = vec3(0, 0, 1); u = vec3(1, 0, 0); v = vec3(0, 1, 0); }
        default: { u = vec3(0, 1, 0); v = vec3(1, 0, 0); }
    }
    let cell = lp + n + u * select(0, w, corner == 1u || corner == 2u) + v * select(0, h, corner >= 2u);
    let sc = metas[m + 13u];
    let hs = sc & 0xffu;
    let vs = (sc >> 8u) & 0xffu;
    let p = vec3<i32>(cell.x << hs, cell.y << vs, cell.z << hs);
    var rel = vec3<f32>(origin - cam_b + p) - cam_f;
    if body != 0u {
        let b = body_at(body - 1u);
        rel = vec3(dot(b.r0.xyz, rel) + b.r0.w, dot(b.r1.xyz, rel) + b.r1.w, dot(b.r2.xyz, rel) + b.r2.w);
    }
    // 镂空的整格方块（树叶）：只管有没有洞，不用管转向。
    let cf = vec3<f32>(cell);
    switch (w0 >> 20u) & 7u {
        case 0u, 1u: { o.uv = vec2(cf.z, -cf.y); }
        case 2u, 3u: { o.uv = cf.xz; }
        default: { o.uv = vec2(cf.x, -cf.y); }
    }
    o.pos = c.mat * vec4(rel, 1.0);
    o.rel = rel.xz;
    o.level = sc >> 16u;
    return o;
}

// 镂空方块、斜着的面：按贴图透明度挖洞。
@fragment
fn fs_cut(v: VOut) {
    if v.body == 0u && !mine(v.level, length(v.rel), c.cam_block.xz + vec2<i32>(floor(c.cam_frac.xz + v.rel))) {
        discard;
    }
    if (v.face.x & 0x800000u) != 0u {
        if (quads[v.face.y].flags & 32u) != 0u {
            let layer = quads[v.face.y].layer;
            var a = 0.0;
            if ((quads[v.face.y].flags >> 22u) & 3u) == 3u {
                if ragged(v.uv) || small_alpha(fract(v.uv), layer) < 0.5 {
                    discard;
                }
                return;
            }
            if (layer & 0x80000000u) != 0u {
                a = textureSampleLevel(big, samp, v.uv, layer & 0x7fffffffu, 0.0).a;
            } else {
                a = small_alpha(v.uv, layer);
            }
            if a < 0.5 {
                discard;
            }
        }
    } else if v.level == 0u && (materials[v.face.y].flags & select(0x100u, 0x80100u, c.params.w == 0u)) != 0u {
        if small_alpha(fract(v.uv), materials[v.face.y].base) < 0.5 {
            discard;
        }
    }
}

// 玩家、掉落物：顶点是实体渲染器那种格式，只用位置。
@vertex
fn vs_entity(@location(0) pos: vec3<f32>) -> @builtin(position) vec4<f32> {
    return c.mat * vec4(pos, 1.0);
}
