// 光影包阴影这一遍的剔除：挑出落在阴影范围里的区段，出三份绘制命令：近处实心的 6 个朝向、近处其余的、远景。
// 朝着光的面后面一定还有背光的面，背光的画了也赢不了深度测试，所以只画朝光的。

struct Cull {
    mat: mat4x4<f32>,     // 相对相机的位置 → 裁剪空间，z 是 OpenGL 的 -1～1
    cam_block: vec4<i32>,
    cam_frac: vec4<f32>,
    params: vec4<u32>,    // x 槽位上限 y 每份最多几条命令 z 这一帧的物体变换从第几个起 w 画不画远景
    distance: vec4<f32>,  // x 离相机多远（每个轴）以外的不画，负数是不限
}
struct Body {
    r0: vec4<f32>,
    r1: vec4<f32>,
    r2: vec4<f32>,
    dry_lo: vec4<i32>,
    dry_dim: vec4<u32>,
    dry_s: vec4<f32>,
}

@group(0) @binding(0) var<uniform> c: Cull;
@group(0) @binding(1) var<storage, read> metas: array<u32>;
@group(0) @binding(2) var<storage, read_write> draws: array<u32>;
@group(0) @binding(3) var<storage, read_write> counters: array<atomic<u32>>;
@group(0) @binding(4) var<storage, read> bodies: array<Body>;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let slot = id.x;
    let m = slot * 16u;
    let sc = metas[m + 13u];
    let far = (sc >> 16u) != 0u;
    if slot >= c.params.x || (far && c.params.w == 0u) {
        return;
    }
    let origin = vec3<i32>(i32(metas[m]), i32(metas[m + 1u]), i32(metas[m + 2u]));
    var ext = vec3(8.0);
    if far {
        ext = vec3(f32(8u << (sc & 0xffu)), f32(8u << ((sc >> 8u) & 0xffu)), f32(8u << (sc & 0xffu)));
    }
    var mid = vec3<f32>(origin - c.cam_block.xyz) - c.cam_frac.xyz + ext;
    let row = array(vec3(c.mat[0].x, c.mat[1].x, c.mat[2].x), vec3(c.mat[0].y, c.mat[1].y, c.mat[2].y), vec3(c.mat[0].z, c.mat[1].z, c.mat[2].z));
    // 指向光源
    var l = -row[2];
    let body = metas[m + 14u];
    if body != 0u {
        let b = bodies[c.params.z + body - 1u];
        let lc = vec3<f32>(origin) + ext;
        mid = vec3(dot(b.r0.xyz, lc) + b.r0.w, dot(b.r1.xyz, lc) + b.r1.w, dot(b.r2.xyz, lc) + b.r2.w);
        ext = vec3(dot(abs(b.r0.xyz), ext), dot(abs(b.r1.xyz), ext), dot(abs(b.r2.xyz), ext));
        l = l.x * b.r0.xyz + l.y * b.r1.xyz + l.z * b.r2.xyz;
    }
    if !far && c.distance.x >= 0.0 && any(abs(mid) - ext > vec3(c.distance.x)) {
        return;
    }
    // 透视的阴影（shadowMapFov）很少见，不按范围剔除，6 个朝向都画
    let flat_view = c.mat[0].w == 0.0 && c.mat[1].w == 0.0 && c.mat[2].w == 0.0;
    if flat_view {
        let p = (c.mat * vec4(mid, 1.0)).xyz;
        let e = vec3(dot(abs(row[0]), ext), dot(abs(row[1]), ext), dot(abs(row[2]), ext));
        if any(abs(p) - e > vec3(1.0)) {
            return;
        }
    }
    let lit = array<bool, 6>((l.x > 0.0), (l.x < 0.0), (l.y > 0.0), (l.y < 0.0), (l.z > 0.0), (l.z < 0.0));
    let detail = metas[m + 11u] > 0u || metas[m + 12u] == 0u;
    var off = metas[m + 3u];
    for (var d = 0u; d < 9u; d++) {
        let count = metas[m + 4u + d];
        var on = true;
        if d < 6u {
            on = !flat_view || lit[min(d, 5u)];
        } else if d > 6u {
            on = detail == (d == 7u);
        }
        if count > 0u && on {
            let list = select(select(1u, 0u, d < 6u), 2u, far);
            let k = atomicAdd(&counters[list], 1u);
            if k < c.params.y {
                let b = (list * c.params.y + k) * 5u;
                draws[b] = count * 6u;
                draws[b + 1u] = 1u;
                draws[b + 2u] = 0u;
                draws[b + 3u] = off * 4u;
                draws[b + 4u] = slot;
            }
        }
        off += count;
    }
}
