//! name: 真实光照（阴影 + 环境光遮蔽）
//! kind: lighting
//!
//! 自己写的，不含别人光影包的代码。太阳 / 月亮直射光 + 阴影贴图（PCSS：离遮挡物越远影子越软）、
//! 天空环境光（按朝向，用“天空”模块算出的天空亮度）、屏幕空间环境光遮蔽、原版的天空光 / 方块光等级、地面反弹光。
//! 引擎看到 shadow_distance 这个参数就会画阴影贴图；sun_tilt 让太阳轨迹倾斜。
//!
//! section: 太阳和月亮
//! param sun_strength: float = 1.0 [0, 5] "太阳光强度"
//! param sun_tint: color = 1 1 1 "太阳光颜色"
//! param sun_tilt: float = 35 [-60, 60] "太阳轨迹倾角（度，0 = 原版正东正西）"
//! param moon_strength: float = 0.12 [0, 2] "月光强度"
//! section: 阴影
//! param shadow_distance: float = 900 [64, 3000] "阴影距离（格，越远近处越糊）"
//! param softness: float = 0.025 [0, 0.2] "影子软硬（光源大小）"
//! param shadow_samples: int = 12 [1, 32] "阴影采样数"
//! param shadow_color: color = 0 0 0 "影子里漏的光"
//! param cloud_shadow_k: float = 1.0 [0, 1] "云影强度"
//! section: 天空光
//! param sky_strength: float = 1.25 [0, 5] "天空光强度"
//! param sky_tint: color = 1 1 1 "天空光颜色"
//! param sky_falloff: float = 2.5 [0.5, 6] "洞里变暗的快慢"
//! param bounce: float = 0.18 [0, 1] "地面反弹的太阳光"
//! param min_light: float = 0.002 [0, 0.1] "最暗亮度"
//! section: 环境光遮蔽
//! param ao_strength: float = 1.0 [0, 3] "屏幕空间遮蔽强度"
//! param ao_radius: float = 1.6 [0.2, 6] "半径（格）"
//! param ao_samples: int = 10 [2, 32] "采样数"
//! param vanilla_ao: float = 0.45 [0, 1] "原版墙角暗影混合"
//! section: 方块光
//! param block_strength: float = 1.0 [0, 10] "亮度"
//! param block_color: color = 1.0 0.58 0.27 "颜色"

const GOLDEN: f32 = 2.39996323;

fn noise_at(p: vec2<f32>) -> f32 {
    // 开着时间抗锯齿就每帧换一组，靠累积去噪；没开就固定。
    return ign(p, select(0.0, frame.time.w, frame.shadow_info.w > 0.5));
}

// ---------------- 环境光遮蔽（半分辨率，写进 scratch_a：r 遮蔽，g 距离） ----------------
@compute @workgroup_size(8, 8)
fn half_ao(@builtin(global_invocation_id) id: vec3<u32>) {
    let full = vec2<i32>(frame.resolution.xy);
    let p = vec2<i32>(id.xy) * 2;
    if p.x >= full.x || p.y >= full.y {
        return;
    }
    let depth = textureLoad(g_depth, p, 0);
    if depth <= 0.0 || depth >= 0.9 || P.ao_strength <= 0.0 {
        textureStore(scratch_a_w, vec2<i32>(id.xy), vec4(1.0, select(1e6, 0.0, depth >= 0.9), 0.0, 0.0));
        return;
    }
    let uv = (vec2<f32>(p) + 0.5) * frame.resolution.zw;
    let pos = surface_pos(p, uv, depth);
    let dist = length(pos);
    let n = normalize(textureLoad(g_normal, p, 0).xyz * 2.0 - 1.0);
    // 远处半径跟着放大，不然只剩一两个像素。
    let radius = max(P.ao_radius, dist * 0.02);
    let px = clamp(radius * frame.misc.y * frame.resolution.y * 0.5 / dist, 4.0, frame.resolution.y * 0.25);
    let rot = noise_at(vec2<f32>(id.xy));
    var sum = 0.0;
    let count = P.ao_samples;
    for (var i = 0; i < count; i++) {
        let f = (f32(i) + fract(rot * 7.13 + 0.37)) / f32(count);
        let a = f32(i) * GOLDEN + rot * 2.0 * PI;
        let q = p + vec2<i32>(vec2(cos(a), sin(a)) * px * sqrt(f));
        if q.x < 0 || q.y < 0 || q.x >= full.x || q.y >= full.y {
            continue;
        }
        let d = textureLoad(g_depth, q, 0);
        if d <= 0.0 || d >= 0.9 {
            continue;
        }
        let v = surface_pos(q, (vec2<f32>(q) + 0.5) * frame.resolution.zw, d) - pos;
        let vv = dot(v, v);
        let len = sqrt(vv);
        let c = max(dot(n, v) / max(len, 1e-4) - 0.08, 0.0);
        sum += c * clamp(1.0 - vv / (radius * radius), 0.0, 1.0);
    }
    let ao = clamp(1.0 - 2.2 * P.ao_strength * sum / f32(count), 0.0, 1.0);
    textureStore(scratch_a_w, vec2<i32>(id.xy), vec4(ao, dist, 0.0, 0.0));
}

// 4×4 邻域按距离加权（正好盖住一组噪声图案）。
// lp = 像素在组里的位置。
fn ao_at(p: vec2<i32>, dist: f32) -> f32 {
    let h = p / 2;
    let lim = (vec2<i32>(frame.resolution.xy) + 1) / 2 - 1;
    var s = 0.0;
    var w = 0.0;
    for (var y = -1; y <= 2; y++) {
        for (var x = -1; x <= 2; x++) {
            let a = textureLoad(scratch_a, clamp(h + vec2(x, y), vec2(0), lim), 0).rg;
            let k = exp(-abs(a.y - dist) / (0.02 * dist + 0.05)) + 1e-4;
            s += a.x * k;
            w += k;
        }
    }
    return s / w;
}

// ---------------- 阴影 ----------------
fn sun_visibility(rel: vec3<f32>, n: vec3<f32>, ndl: f32, rnd: f32) -> f32 {
    if frame.shadow_info.x < 0.5 {
        return 1.0;
    }
    // 级与级之间用噪声过渡，看不到接缝。
    let ci = shadow_cascade(rel, 0.04 + 0.12 * rnd);
    if ci > 3 {
        return 1.0;
    }
    let r = frame.shadow_radius[ci];
    let res = frame.shadow_info.y;
    let texel = 2.0 * r / res;
    // 沿法线往外挪一点，防止自己挡自己。
    let bias = n * texel * (1.2 + 2.0 * (1.0 - clamp(ndl, 0.0, 1.0)));
    let s = shadow_coord(ci, rel + bias);
    let range = 2.0 * (r + 512.0);
    let eps = texel * 0.5 / range;
    let rot = rnd * 2.0 * PI;
    let fade = smoothstep(0.82, 0.96, max(abs(s.x * 2.0 - 1.0), abs(s.y * 2.0 - 1.0))) * select(0.0, 1.0, ci == 3);

    var pen = 1.5 / res;
    if P.softness > 0.0 {
        // 找遮挡物的平均距离，算半影宽度。
        let search = clamp(1.5 / (2.0 * r), 2.0 / res, 0.03);
        var bd = 0.0;
        var bn = 0.0;
        for (var i = 0; i < 8; i++) {
            let a = f32(i) * GOLDEN + rot;
            let o = vec2(cos(a), sin(a)) * search * sqrt((f32(i) + 0.5) / 8.0);
            let d = textureLoad(shadow_map, vec2<i32>(clamp(s.xy + o, vec2(0.0), vec2(0.9999)) * res), ci, 0);
            if d < s.z - eps {
                bd += d;
                bn += 1.0;
            }
        }
        if bn < 0.5 {
            return 1.0;
        }
        let gap = (s.z - bd / bn) * range;
        pen = clamp(gap * P.softness / (2.0 * r), 1.2 / res, 0.03);
        if bn > 7.5 && pen <= search {
            return fade; // 比半影还大的一圈全被挡住：影子正中间，不用再细查
        }
    }
    var lit = 0.0;
    for (var i = 0; i < P.shadow_samples; i++) {
        let a = f32(i) * GOLDEN + rot;
        let o = vec2(cos(a), sin(a)) * pen * sqrt((f32(i) + 0.5) / f32(P.shadow_samples));
        lit += textureSampleCompareLevel(shadow_map, samp_shadow, s.xy + o, ci, s.z - eps);
    }
    return mix(lit / f32(P.shadow_samples), 1.0, fade);
}

fn cloud_visibility(world: vec3<f32>, l: vec3<f32>) -> f32 {
    let s = shared_data[16];
    if s.z < 0.5 || l.y <= 0.01 || frame.sun_dir.y <= 0.0 {
        return 1.0;
    }
    let p = world + l * ((s.y - world.y) / l.y);
    let uv = (p.xz - frame.cam_pos.xz) / (2.0 * s.x) + 0.5;
    if any(uv < vec2(0.0)) || any(uv > vec2(1.0)) {
        return 1.0;
    }
    return mix(1.0, textureSampleLevel(cloud_shadow, samp_clamp, uv, 0.0).r, s.w * P.cloud_shadow_k);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>, @builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>, @builtin(local_invocation_index) li: u32) {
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
    let uv = pixel_uv(id.xy);
    var albedo = textureLoad(g_albedo, p, 0).rgb;
    let n = normalize(textureLoad(g_normal, p, 0).xyz * 2.0 - 1.0);
    let lt = textureLoad(g_light, p, 0);
    let hand = depth >= 0.9;
    let particle = lt.a < 0.375;
    if lt.a < 0.15 {
        textureStore(hdr_out, p, vec4(albedo * 6.0, 1.0)); // 闪电自己发光
        return;
    }
    if lt.a < 0.22 {
        // 雨丝、雪花、水花：透着天光，颜色淡
        albedo = mix(vec3(0.75), albedo, 0.2);
    }
    var rel = surface_pos(p, uv, depth);
    let dist = length(rel);
    // 淋湿的地面：颜色变深，斜着看反一点天光
    var wet = 0.0;
    if !hand && !particle {
        wet = frame.env[3].w * smoothstep(0.85, 1.0, lt.r) * smoothstep(-0.2, 0.8, n.y);
        albedo *= 1.0 - 0.4 * wet;
    }
    let l = main_light_dir();
    let day = frame.sun_dir.y > 0.0;

    // 直射光。地平线附近淡出，太阳和月亮交接时不会跳。
    var direct = select(shared_data[3].rgb * P.moon_strength, shared_data[2].rgb * P.sun_tint * P.sun_strength, day);
    direct *= smoothstep(0.0, 0.05, l.y);
    var ndl = dot(n, l);
    if particle {
        ndl = 0.5;
    }
    let open = smoothstep(0.0, 0.15, lt.r); // 一点天空光都没有的地方照不到太阳（阴影贴图之外防漏光）
    var vis = 0.0;
    if ndl > 0.0 && open > 0.0 && max(direct.r, max(direct.g, direct.b)) > 1e-6 {
        if hand {
            rel += l * 1.3; // 手：别被自己的身体挡住
        }
        vis = sun_visibility(rel, select(n, l, particle || hand), ndl, noise_at(vec2<f32>(id.xy) + 0.5));
        vis *= cloud_visibility(frame.cam_pos.xyz + rel, l);
    }
    var light = direct * max(ndl, 0.0) * open * mix(P.shadow_color, vec3(1.0), vis);

    // 环境光：天空（按朝向在天顶色和地平线色之间取）+ 地面反弹的太阳光。
    let up = shared_data[0].rgb;
    let side = shared_data[1].rgb;
    var amb = mix(side, up, n.y * 0.5 + 0.5) * (0.75 + 0.25 * n.y) * P.sky_tint * P.sky_strength;
    if particle {
        amb = mix(side, up, 0.5) * P.sky_tint * P.sky_strength;
    }
    amb += direct * max(l.y, 0.0) * P.bounce * (0.6 - 0.4 * n.y);
    amb *= pow(clamp(lt.r, 0.0, 1.0), P.sky_falloff);

    var ao = 1.0;
    if !hand && !particle {
        ao = ao_at(p, dist);
        if lt.a > 0.75 {
            ao *= mix(1.0, lt.b, P.vanilla_ao);
        }
    }
    light += (amb + vec3(0.7, 0.8, 1.0) * P.min_light) * ao;

    // 方块光：近处更亮更白。
    let b = clamp(lt.g, 0.0, 1.0);
    let bf = b * b / (1.0 + 4.0 * (1.0 - b));
    light += P.block_color * P.block_strength * bf * mix(ao, 1.0, b);

    var c = albedo * light;
    // 世界里的字（法线 a = 0.5）：照得和白墙一样亮就糊在背景里，读不出来。按同样的光加亮，暗处照样暗，在底板上总是白的
    if abs(textureLoad(g_normal, p, 0).a - 0.5) < 0.25 {
        c *= 4.0;
    }
    if wet > 0.0 {
        let f = pow(1.0 - clamp(dot(n, -normalize(rel)), 0.0, 1.0), 5.0);
        c += side * P.sky_strength * (0.02 + 0.5 * f) * wet * ao;
    }
    textureStore(hdr_out, p, vec4(c, 1.0));
}
