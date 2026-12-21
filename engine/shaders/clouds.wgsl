//! name: 体积云
//! kind: clouds
//!
//! 3D 噪声（Perlin-Worley 形状 + Worley 细节）决定云的形状，半分辨率光线步进，
//! 每帧起点随机抖动，再和前几帧混合（时间重投影）去噪，最后放大合成到画面上。
//! 两层云各自独立；单位都是“格”。
//!
//! section: 第一层（积云）
//! param l1_on: bool = true "启用"
//! param l1_bottom: float = 1200 [0, 20000] "云底高度"
//! param l1_thick: float = 1200 [10, 10000] "云层厚度"
//! param l1_cover: float = 0.45 [0, 1] "覆盖率"
//! param l1_density: float = 0.02 [0, 0.2] "密度"
//! param l1_type: float = 0.8 [0, 1] "形态（0 层云 → 1 积云）"
//! param l1_scale: float = 3000 [100, 50000] "形状大小"
//! param l1_weather: float = 0.00005 [0.000001, 0.001] "天气图频率（越小云团越大）"
//! param l1_weather_var: float = 0.8 [0, 2] "天气变化幅度"
//! param l1_detail_scale: float = 400 [20, 5000] "细节大小"
//! param l1_detail: float = 0.35 [0, 1] "细节侵蚀"
//! param l1_wind_dir: float = 30 [0, 360] "风向（度）"
//! param l1_wind: float = 10 [0, 200] "风速（格/秒）"
//! param l1_evolve: float = 0.002 [0, 0.05] "形状变化速度"
//! section: 第二层（高空薄云）
//! param l2_on: bool = false "启用"
//! param l2_bottom: float = 6000 [0, 30000] "云底高度"
//! param l2_thick: float = 300 [10, 5000] "云层厚度"
//! param l2_cover: float = 0.35 [0, 1] "覆盖率"
//! param l2_density: float = 0.004 [0, 0.1] "密度"
//! param l2_type: float = 0.1 [0, 1] "形态（0 层云 → 1 积云）"
//! param l2_scale: float = 8000 [100, 100000] "形状大小"
//! param l2_weather: float = 0.00003 [0.000001, 0.001] "天气图频率"
//! param l2_weather_var: float = 1.0 [0, 2] "天气变化幅度"
//! param l2_detail_scale: float = 1500 [20, 20000] "细节大小"
//! param l2_detail: float = 0.5 [0, 1] "细节侵蚀"
//! param l2_wind_dir: float = 60 [0, 360] "风向（度）"
//! param l2_wind: float = 25 [0, 400] "风速（格/秒）"
//! param l2_evolve: float = 0.001 [0, 0.05] "形状变化速度"
//! section: 光照
//! param color: color = 1 1 1 "云的颜色"
//! param absorb: float = 1.0 [0, 4] "吸收（越大越暗）"
//! param ambient: float = 1.0 [0, 4] "环境光"
//! param ambient_bottom: float = 0.4 [0, 1] "云底环境光比例"
//! param g_forward: float = 0.6 [0, 0.99] "前向散射"
//! param g_back: float = -0.25 [-0.99, 0] "后向散射"
//! param silver: float = 0.3 [0, 2] "银边强度"
//! param powder: float = 0.5 [0, 1] "粉末效应（云边缘变暗）"
//! param moon_light: float = 1.0 [0, 10] "月光照云"
//! section: 质量与性能
//! param steps: int = 48 [8, 256] "步进次数"
//! param light_steps: int = 6 [1, 16] "朝光源步进次数"
//! param max_dist: float = 60000 [1000, 300000] "最远距离"
//! param curvature: float = 6360000 [10000, 100000000] "地球曲率半径（格）"
//! param temporal: float = 0.95 [0, 0.99] "时间混合（越大越稳越拖影）"
//! param clip: float = 3.0 [0, 8] "历史截断宽度（几倍标准差，0 = 不截断）"
//! section: 云影
//! param shadow_on: bool = true "投射云影"
//! param shadow_extent: float = 6000 [500, 50000] "云影范围（半宽）"
//! param shadow_strength: float = 0.8 [0, 1] "云影浓度"

struct Layer {
    on: bool,
    bottom: f32,
    thick: f32,
    cover: f32,
    density: f32,
    typ: f32,
    scale: f32,
    weather: f32,
    weather_var: f32,
    detail_scale: f32,
    detail: f32,
    wind: vec2<f32>,
    evolve: f32,
}

fn get_layer(i: i32) -> Layer {
    var l: Layer;
    if i == 0 {
        l.on = P.l1_on != 0u;
        l.bottom = P.l1_bottom;
        l.thick = P.l1_thick;
        l.cover = P.l1_cover;
        l.density = P.l1_density;
        l.typ = P.l1_type;
        l.scale = P.l1_scale;
        l.weather = P.l1_weather;
        l.weather_var = P.l1_weather_var;
        l.detail_scale = P.l1_detail_scale;
        l.detail = P.l1_detail;
        l.wind = vec2(cos(radians(P.l1_wind_dir)), sin(radians(P.l1_wind_dir))) * P.l1_wind;
        l.evolve = P.l1_evolve;
    } else {
        l.on = P.l2_on != 0u;
        l.bottom = P.l2_bottom;
        l.thick = P.l2_thick;
        l.cover = P.l2_cover;
        l.density = P.l2_density;
        l.typ = P.l2_type;
        l.scale = P.l2_scale;
        l.weather = P.l2_weather;
        l.weather_var = P.l2_weather_var;
        l.detail_scale = P.l2_detail_scale;
        l.detail = P.l2_detail;
        l.wind = vec2(cos(radians(P.l2_wind_dir)), sin(radians(P.l2_wind_dir))) * P.l2_wind;
        l.evolve = P.l2_evolve;
    }
    return l;
}

// ---------------- 可平铺噪声（生成 3D 纹理用） ----------------
fn ihash3(p: vec3<i32>) -> vec3<f32> {
    var q = vec3<u32>(p) * vec3(1597334673u, 3812015801u, 2798796415u);
    q = (q.x ^ q.y ^ q.z) * vec3(1597334673u, 3812015801u, 2798796415u);
    return vec3<f32>(q) / 4294967295.0;
}

fn wrapi(c: vec3<i32>, period: i32) -> vec3<i32> {
    return ((c % period) + period) % period;
}

// 可平铺 Worley：返回 1 - 最近距离。
fn worley(p: vec3<f32>, period: i32) -> f32 {
    let c = vec3<i32>(floor(p));
    let f = fract(p);
    var md = 1.0;
    for (var z = -1; z <= 1; z++) {
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let o = vec3(x, y, z);
                let h = ihash3(wrapi(c + o, period));
                let d = vec3<f32>(o) + h - f;
                md = min(md, dot(d, d));
            }
        }
    }
    return 1.0 - sqrt(md);
}

fn grad(p: vec3<i32>, period: i32) -> vec3<f32> {
    return normalize(ihash3(wrapi(p, period)) * 2.0 - 1.0);
}

// 可平铺 Perlin（结果约 [-1,1]）。
fn perlin(p: vec3<f32>, period: i32) -> f32 {
    let c = vec3<i32>(floor(p));
    let f = fract(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    var r = 0.0;
    var n: array<f32, 8>;
    for (var i = 0; i < 8; i++) {
        let o = vec3((i & 1), (i >> 1) & 1, (i >> 2) & 1);
        n[i] = dot(grad(c + o, period), f - vec3<f32>(o));
    }
    let x00 = mix(n[0], n[1], u.x);
    let x10 = mix(n[2], n[3], u.x);
    let x01 = mix(n[4], n[5], u.x);
    let x11 = mix(n[6], n[7], u.x);
    return mix(mix(x00, x10, u.y), mix(x01, x11, u.y), u.z);
}

fn worley_fbm(p: vec3<f32>, freq: i32) -> f32 {
    return worley(p * f32(freq), freq) * 0.625 + worley(p * f32(freq * 2), freq * 2) * 0.25 + worley(p * f32(freq * 4), freq * 4) * 0.125;
}

@compute @workgroup_size(4, 4, 4)
fn noise_shape(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = textureDimensions(cloud_shape_w).x;
    if any(id >= vec3(n)) {
        return;
    }
    let p = (vec3<f32>(id) + 0.5) / f32(n);
    var pf = 0.0;
    var amp = 1.0;
    var fr = 4;
    for (var o = 0; o < 4; o++) {
        pf += perlin(p * f32(fr), fr) * amp;
        amp *= 0.5;
        fr *= 2;
    }
    pf = pf * 0.5 + 0.5;
    let w = worley_fbm(p, 4);
    let pw = clamp(remap(pf, 0.0, 1.0, w, 1.0), 0.0, 1.0); // Perlin-Worley
    textureStore(cloud_shape_w, vec3<i32>(id), vec4(pw, worley_fbm(p, 4), worley_fbm(p, 8), worley_fbm(p, 16)));
}

@compute @workgroup_size(4, 4, 4)
fn noise_detail(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = textureDimensions(cloud_detail_w).x;
    if any(id >= vec3(n)) {
        return;
    }
    let p = (vec3<f32>(id) + 0.5) / f32(n);
    textureStore(cloud_detail_w, vec3<i32>(id), vec4(worley_fbm(p, 2), worley_fbm(p, 4), worley_fbm(p, 8), 1.0));
}

// ---------------- 云的密度 ----------------
fn planet_center() -> vec3<f32> {
    return vec3(frame.cam_pos.x, -P.curvature, frame.cam_pos.z);
}

fn altitude(p: vec3<f32>) -> f32 {
    return length(p - planet_center()) - P.curvature;
}

fn density(p: vec3<f32>, l: Layer, cheap: bool) -> f32 {
    let h01 = (altitude(p) - l.bottom) / l.thick;
    if h01 <= 0.0 || h01 >= 1.0 {
        return 0.0;
    }
    let t = frame.time.x;
    let q = p + vec3(l.wind.x, 0.0, l.wind.y) * t;
    let w = textureSampleLevel(cloud_shape, samp_repeat, vec3(q.xz * l.weather, 0.37), 0.0).g;
    let cov = clamp(l.cover + (w - 0.5) * l.weather_var, 0.0, 1.0);
    if cov <= 0.0 {
        return 0.0;
    }
    let profile = smoothstep(0.0, 0.08 + 0.12 * l.typ, h01) * (1.0 - smoothstep(mix(0.25, 0.7, l.typ), 1.0, h01));
    let s = textureSampleLevel(cloud_shape, samp_repeat, q / l.scale + vec3(0.0, t * l.evolve, 0.0), 0.0);
    let fbm = s.g * 0.625 + s.b * 0.25 + s.a * 0.125;
    var base = remap(s.r, fbm - 1.0, 1.0, 0.0, 1.0);
    base = clamp(remap(base * profile, 1.0 - cov, 1.0, 0.0, 1.0), 0.0, 1.0);
    if base <= 0.0 || cheap {
        return base * l.density;
    }
    let d = textureSampleLevel(cloud_detail, samp_repeat, q / l.detail_scale + vec3(t * l.evolve * 3.0), 0.0);
    let dfbm = d.r * 0.625 + d.g * 0.25 + d.b * 0.125;
    let dm = mix(dfbm, 1.0 - dfbm, clamp(h01 * 5.0, 0.0, 1.0));
    base = clamp(remap(base, dm * l.detail, 1.0, 0.0, 1.0), 0.0, 1.0);
    return base * l.density;
}

// 球壳求交：返回 (进入, 离开)，没有交点时 x > y。
fn sphere_roots(ro: vec3<f32>, rd: vec3<f32>, r: f32) -> vec2<f32> {
    let b = dot(ro, rd);
    let c = dot(ro, ro) - r * r;
    let d = b * b - c;
    if d < 0.0 {
        return vec2(1e30, -1e30);
    }
    let s = sqrt(d);
    return vec2(-b - s, -b + s);
}

fn layer_span(ro_world: vec3<f32>, rd: vec3<f32>, l: Layer) -> vec2<f32> {
    let ro = ro_world - planet_center();
    let inner = sphere_roots(ro, rd, P.curvature + l.bottom);
    let outer = sphere_roots(ro, rd, P.curvature + l.bottom + l.thick);
    let h = length(ro) - P.curvature;
    if h < l.bottom {
        return vec2(max(inner.y, 0.0), outer.y);
    }
    if h < l.bottom + l.thick {
        var exit = outer.y;
        if inner.x > 0.0 && inner.x < inner.y {
            exit = min(exit, inner.x);
        }
        return vec2(0.0, exit);
    }
    if outer.x > outer.y || outer.y < 0.0 {
        return vec2(1.0, -1.0);
    }
    var exit = outer.y;
    if inner.x > 0.0 && inner.x < inner.y {
        exit = inner.x;
    }
    return vec2(max(outer.x, 0.0), exit);
}

fn hg(c: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / (4.0 * PI * pow(max(1.0 + g2 - 2.0 * g * c, 1e-4), 1.5));
}

struct Light {
    dir: vec3<f32>,
    e: vec3<f32>,
}

fn main_light() -> Light {
    var l: Light;
    if frame.sun_dir.y > -0.05 {
        l.dir = frame.sun_dir.xyz;
        l.e = shared_data[2].rgb * PI;
    } else {
        l.dir = frame.moon_dir.xyz;
        l.e = shared_data[3].rgb * P.moon_light;
    }
    return l;
}

// 沿视线穿过一层云。返回 (散射光, 透射率)，first = 第一次碰到云的距离。
fn march_layer(ro: vec3<f32>, rd: vec3<f32>, l: Layer, t_limit: f32, jitter: f32, first: ptr<function, f32>) -> vec4<f32> {
    let span = layer_span(ro, rd, l);
    let t0 = span.x;
    let t1 = min(min(span.y, t_limit), P.max_dist);
    if !l.on || t1 <= t0 {
        return vec4(0.0, 0.0, 0.0, 1.0);
    }
    let n = max(P.steps, 1);
    let dt = (t1 - t0) / f32(n);
    let light = main_light();
    let cs = dot(rd, light.dir);
    let phase = mix(hg(cs, P.g_forward), hg(cs, P.g_back), 0.3) + hg(cs, 0.97) * P.silver * 0.1;
    let amb = shared_data[0].rgb * P.ambient;
    var T = 1.0;
    var L = vec3(0.0);
    for (var i = 0; i < n; i++) {
        let t = t0 + (f32(i) + jitter) * dt;
        let p = ro + rd * t;
        let d = density(p, l, false);
        if d > 0.0 {
            if *first > 1e29 {
                *first = t;
            }
            // 朝光源走几步，求光到这里还剩多少。
            var od = 0.0;
            var ls = l.thick * 0.04;
            var lp = p;
            for (var k = 0; k < P.light_steps; k++) {
                lp += light.dir * ls;
                od += density(lp, l, true) * ls;
                ls *= 1.6;
            }
            let sun_t = exp(-od * P.absorb);
            let powder = mix(1.0, 1.0 - exp(-od * 2.0), P.powder);
            let h01 = clamp((altitude(p) - l.bottom) / l.thick, 0.0, 1.0);
            let S = light.e * sun_t * phase * powder + amb * mix(P.ambient_bottom, 1.0, h01);
            let dT = exp(-d * dt);
            L += T * S * P.color * (1.0 - dT);
            T *= dT;
            if T < 0.01 {
                break;
            }
        }
    }
    return vec4(L, T);
}

@compute @workgroup_size(8, 8)
fn march(@builtin(global_invocation_id) id: vec3<u32>) {
    let hs = textureDimensions(cloud_cur_w);
    if id.x >= hs.x || id.y >= hs.y {
        return;
    }
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(hs);
    let fp = min(vec2<i32>(uv * frame.resolution.xy), vec2<i32>(frame.resolution.xy) - 1);
    let depth = textureLoad(g_depth, fp, 0);
    var scene = 1e30;
    if depth > 0.0 {
        scene = length(rel_pos(uv, depth));
    }
    let rd = view_dir(uv);
    let ro = frame.cam_pos.xyz;
    let jitter = ign(vec2<f32>(id.xy), frame.time.w);
    var first = 1e30;
    let a = get_layer(0);
    let b = get_layer(1);
    // 先算离相机近的那层。
    let a_first = abs(frame.cam_pos.y - a.bottom) <= abs(frame.cam_pos.y - b.bottom);
    var r1: vec4<f32>;
    var r2: vec4<f32>;
    if a_first {
        r1 = march_layer(ro, rd, a, scene, jitter, &first);
        r2 = march_layer(ro, rd, b, scene, jitter, &first);
    } else {
        r1 = march_layer(ro, rd, b, scene, jitter, &first);
        r2 = march_layer(ro, rd, a, scene, jitter, &first);
    }
    let L = r1.rgb + r1.a * r2.rgb;
    let T = r1.a * r2.a;
    textureStore(cloud_cur_w, vec2<i32>(id.xy), vec4(L, T));
    textureStore(cloud_cur_dist_w, vec2<i32>(id.xy), vec4(first, 0.0, 0.0, 0.0));
}

@compute @workgroup_size(8, 8)
fn resolve(@builtin(global_invocation_id) id: vec3<u32>) {
    let hs = textureDimensions(cloud_hist_w);
    if id.x >= hs.x || id.y >= hs.y {
        return;
    }
    let p = vec2<i32>(id.xy);
    let cur = textureLoad(cloud_cur, p, 0);
    let dist = textureLoad(cloud_cur_dist, p, 0).r;
    // 3×3 邻域的均值和标准差，用来截掉明显不对的历史（方差截断，比最小/最大截断宽松，不会把噪点锁住）。
    var m1 = vec4(0.0);
    var m2 = vec4(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let q = clamp(p + vec2(x, y), vec2(0), vec2<i32>(hs) - 1);
            let c = textureLoad(cloud_cur, q, 0);
            m1 += c;
            m2 += c * c;
        }
    }
    m1 /= 9.0;
    let sigma = sqrt(max(m2 / 9.0 - m1 * m1, vec4(0.0)));
    let mn = m1 - sigma * P.clip;
    let mx = m1 + sigma * P.clip;
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(hs);
    let rd = view_dir(uv);
    let d = select(dist, 50000.0, dist > 1e29);
    let clip = frame.prev_view_proj * vec4(rd * d, 1.0);
    var out = cur;
    if clip.w > 0.0 && frame.time.w > 2.0 {
        let ndc = clip.xy / clip.w;
        let puv = vec2(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
        if all(puv >= vec2(0.0)) && all(puv <= vec2(1.0)) {
            var h = textureSampleLevel(cloud_hist_prev, samp_clamp, puv, 0.0);
            if P.clip > 0.0 {
                h = clamp(h, mn, mx);
            }
            out = mix(cur, h, P.temporal);
        }
    }
    textureStore(cloud_hist_w, p, out);
    textureStore(cloud_hist_dist_w, p, vec4(dist, 0.0, 0.0, 0.0));
}

// ---------------- 云影图（俯视，覆盖相机周围） ----------------
@compute @workgroup_size(8, 8)
fn shadow(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = textureDimensions(cloud_shadow_w);
    if id.x >= n.x || id.y >= n.y {
        return;
    }
    let l = get_layer(0);
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(n);
    let xz = frame.cam_pos.xz + (uv - 0.5) * 2.0 * P.shadow_extent;
    var od = 0.0;
    if l.on && P.shadow_on != 0u {
        let steps = 8;
        let dt = l.thick / f32(steps);
        for (var i = 0; i < steps; i++) {
            let y = l.bottom + (f32(i) + 0.5) * dt;
            od += density(vec3(xz.x, y, xz.y), l, true) * dt;
        }
    }
    textureStore(cloud_shadow_w, vec2<i32>(id.xy), vec4(exp(-od * P.absorb), 0.0, 0.0, 1.0));
    if id.x == 0u && id.y == 0u {
        shared_data[16] = vec4(P.shadow_extent, l.bottom + l.thick * 0.5, select(0.0, 1.0, l.on && P.shadow_on != 0u), P.shadow_strength);
    }
}

// ---------------- 合成到画面 ----------------
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<u32>(frame.resolution.xy);
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    let p = vec2<i32>(id.xy);
    let uv = pixel_uv(id.xy);
    var c = textureLoad(hdr_in, p, 0).rgb;
    let cl = textureSampleLevel(cloud_hist, samp_clamp, uv, 0.0);
    let cd = textureSampleLevel(cloud_hist_dist, samp_clamp, uv, 0.0).r;
    let depth = textureLoad(g_depth, p, 0);
    var visible = true;
    if depth > 0.0 {
        let scene = length(rel_pos(uv, depth));
        visible = cd < scene;
    }
    if visible {
        c = c * cl.a + cl.rgb;
    }
    textureStore(hdr_out, p, vec4(c, 1.0));
}
