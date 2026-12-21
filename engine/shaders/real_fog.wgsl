//! name: 体积光和雾
//! kind: generic
//!
//! 自己写的。放在天空和云后面。
//! 1. 半分辨率沿视线走，每一步查阴影贴图：有光的雾亮、影子里的雾暗 → 光柱；贴地的雾随高度变薄。
//! 2. 远处空气透视：越远越偏天空的颜色（蓝光先散射），远景和天空自然接上。
//!
//! section: 雾和光柱
//! param fog_density: float = 0.5 [0, 10] "雾的浓度"
//! param fog_base: float = 64 [-64, 512] "雾面高度（格）"
//! param fog_height: float = 45 [2, 400] "往上变薄的高度（格）"
//! param fog_noon: float = 0.35 [0, 1] "正午剩下多少（早晚为 1）"
//! param light_shaft: float = 1.0 [0, 5] "光柱亮度"
//! param forward_g: float = 0.65 [0, 0.95] "朝太阳看时的亮度集中程度"
//! param fog_ambient: float = 0.8 [0, 5] "雾里的天空光"
//! param march_dist: float = 600 [50, 4000] "步进距离（格）"
//! param march_steps: int = 16 [4, 64] "步进次数"
//! section: 远处空气
//! param air: float = 1.0 [0, 10] "空气浓度"
//! param air_color: color = 0.25 0.5 1.0 "散射颜色（蓝多 = 远处偏蓝）"

fn hg(c: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / (4.0 * PI * pow(max(1.0 + g2 - 2.0 * g * c, 1e-4), 1.5));
}

// 从“天空”模块的查找表取某个方向的天空颜色（坐标换算和 sky.wgsl 一致）。
fn sky_color(d: vec3<f32>) -> vec3<f32> {
    let rb = shared_data[4].x;
    if rb <= 0.0 {
        return shared_data[1].rgb;
    }
    let r = max(rb + max((frame.cam_pos.y - shared_data[4].w) * shared_data[4].z * 0.001, 0.0) + 0.001, rb + 0.001);
    var sh = frame.sun_dir.xz;
    if dot(sh, sh) < 1e-8 {
        sh = vec2(1.0, 0.0);
    }
    sh = normalize(sh);
    let local = vec3(dot(d.xz, sh), d.y, dot(d.xz, vec2(-sh.y, sh.x)));
    let beta = acos(clamp(sqrt(max(r * r - rb * rb, 0.0)) / r, -1.0, 1.0));
    let hz = PI - beta;
    let vza = acos(clamp(local.y, -1.0, 1.0));
    let v = (1.0 - sqrt(max(1.0 - min(vza, hz) / hz, 0.0))) * 0.5;
    let uv = vec2((atan2(local.z, local.x) + PI) / (2.0 * PI), v);
    return textureSampleLevel(skyview_lut, samp_clamp, uv, 0.0).rgb * shared_data[5].x;
}

// 这一帧第 y 行算的是单数列还是双数列。
fn fog_phase(y: i32) -> i32 {
    return (y + i32(frame.time.w)) & 1;
}

// 沿一条直线反复查阴影：每级的阴影坐标是 t 的一次函数，先把两头算好（起点都是相机），每步只剩乘加。
var<private> ray_o: array<vec3<f32>, 4>;
var<private> ray_d: array<vec3<f32>, 4>;

fn ray_begin(d: vec3<f32>) {
    for (var i = 0; i < 4; i++) {
        ray_o[i] = frame.shadow_mats[i][3].xyz;
        ray_d[i] = (frame.shadow_mats[i] * vec4(d, 0.0)).xyz;
    }
}

// 和 shadow_lookup(d * t) 一样。
fn ray_shadow(t: f32) -> f32 {
    if frame.shadow_info.x < 0.5 {
        return 1.0;
    }
    for (var i = 0; i < 4; i++) {
        let c = ray_o[i] + ray_d[i] * t;
        if max(abs(c.x), abs(c.y)) < 0.99 && c.z > 0.0 && c.z < 1.0 {
            return textureSampleCompareLevel(shadow_map, samp_shadow, vec2(c.x * 0.5 + 0.5, 0.5 - c.y * 0.5), i, c.z - 0.0002);
        }
    }
    return 1.0;
}

@compute @workgroup_size(8, 8)
fn half_fog(@builtin(global_invocation_id) id: vec3<u32>) {
    let full = vec2<i32>(frame.resolution.xy);
    // 开着时间抗锯齿时像棋盘一样每帧只走一半，挤在左半边算（右半边整组直接退出）。
    var at = vec2<i32>(id.xy);
    if frame.shadow_info.w > 0.5 {
        at.x = at.x * 2 + fog_phase(at.y);
    }
    let p = at * 2;
    if p.x >= full.x || p.y >= full.y {
        return;
    }
    let uv = (vec2<f32>(p) + 0.5) * frame.resolution.zw;
    let depth = textureLoad(g_depth, p, 0);
    var len = P.march_dist;
    if depth > 0.0 {
        len = min(len, length(surface_pos(p, uv, depth)));
    }
    let d = view_dir(uv);
    let l = main_light_dir();
    let day = frame.sun_dir.y > 0.0;
    var sun = select(shared_data[3].rgb * 0.12, shared_data[2].rgb, day) * PI * smoothstep(0.0, 0.05, l.y);
    let c = dot(d, l);
    sun *= (hg(c, P.forward_g) * 0.8 + hg(c, -0.2) * 0.2) * P.light_shaft;
    let amb = mix(shared_data[1].rgb, shared_data[0].rgb, 0.5) * P.fog_ambient * frame.env[10].w;
    let time_k = mix(1.0, P.fog_noon, smoothstep(0.1, 0.6, l.y));
    // 下雨：雾浓、也不太随高度变薄
    let rain = frame.env[0].w * frame.env[10].w;
    let sigma0 = P.fog_density * 0.001 * mix(time_k, 3.0 + 2.0 * frame.env[1].w, rain);
    let fog_height = P.fog_height * (1.0 + 3.0 * rain);
    let rnd = ign(vec2<f32>(at), select(0.0, frame.time.w, frame.shadow_info.w > 0.5));
    let n = f32(P.march_steps);
    var T = 1.0;
    var L = vec3(0.0);
    var prev = 0.0;
    ray_begin(d);
    for (var i = 0; i < P.march_steps; i++) {
        // 近处步子小，远处步子大。
        let x1 = (f32(i) + 1.0) / n;
        let t1 = len * x1 * x1;
        let dt = t1 - prev;
        let t = prev + dt * rnd;
        prev = t1;
        let y = frame.cam_pos.y + d.y * t - P.fog_base;
        let sigma = sigma0 * exp(-max(y, 0.0) / fog_height);
        let st = exp(-sigma * dt);
        // 稀薄到看不出来的地方不查影子
        var s = 1.0;
        if 1.0 - st > 1e-4 {
            s = ray_shadow(t);
        }
        L += T * (1.0 - st) * (sun * s + amb);
        T *= st;
    }
    textureStore(scratch_b_w, at, vec4(L, T));
}

fn dist_at(p: vec2<i32>) -> f32 {
    let d = textureLoad(g_depth, p, 0);
    return select(linear_depth(d), 1e6, d <= 0.0);
}

// 一组 8×8 像素用到的半分辨率雾（4×4 加外圈 = 6×6）和它们的距离只读一次。
var<workgroup> near_fog: array<vec4<f32>, 36>;
var<workgroup> near_dist: array<f32, 36>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>, @builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>, @builtin(local_invocation_index) li: u32) {
    if li < 36u {
        let lim = (vec2<i32>(frame.resolution.xy) + 1) / 2 - 1;
        let q = clamp(vec2<i32>(wid.xy) * 4 - 1 + vec2(i32(li) % 6, i32(li) / 6), vec2(0), lim);
        near_fog[li] = textureLoad(scratch_b, q, 0);
        // 这一帧没算的标成负数，不用
        let skip = frame.shadow_info.w > 0.5 && (q.x & 1) != fog_phase(q.y);
        near_dist[li] = select(dist_at(q * 2), -1.0, skip);
    }
    workgroupBarrier();
    let size = vec2<u32>(frame.resolution.xy);
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    let p = vec2<i32>(id.xy);
    var c = textureLoad(hdr_in, p, 0).rgb;
    let uv = pixel_uv(id.xy);
    let depth = textureLoad(g_depth, p, 0);
    if depth > 0.0 && depth < 0.9 && P.air > 0.0 {
        let rel = surface_pos(p, uv, depth);
        let dist = length(rel);
        // 蓝光大约 1.2 万格衰减到 1/e（浓度 1）。
        let T = exp(-mix(P.air_color, vec3(8.0), frame.env[0].w) * dist * P.air / 12000.0);
        let dir = normalize(vec3(rel.x, max(rel.y, dist * 0.015), rel.z));
        c = c * T + sky_color(dir) * (1.0 - T) * mix(1.0, frame.env[10].w, exp(-dist / 200.0));
    }
    // 按深度加权放大半分辨率的雾。
    let z = dist_at(p);
    let h = vec2<i32>(lid.xy) / 2 + 1;
    var f = vec4(0.0);
    var w = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let q = (h.y + y) * 6 + h.x + x;
            if near_dist[q] < 0.0 {
                continue;
            }
            let k = exp(-abs(near_dist[q] - z) / (0.05 * z + 0.1)) + 1e-5;
            f += near_fog[q] * k;
            w += k;
        }
    }
    f /= w;
    textureStore(hdr_out, p, vec4(c * f.a + f.rgb, 1.0));
}
