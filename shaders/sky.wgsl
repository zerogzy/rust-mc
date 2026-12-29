//! name: 天空（物理大气）
//! kind: sky
//!
//! Hillaire 2020 的大气模型：透射率表 → 多重散射表 → 天空视图表，再画天空、太阳、月亮、星星。
//! 大气内部用公里计算；世界里 1 格 = “高度比例”米。
//!
//! section: 大气层
//! param planet_radius: float = 6360 [50, 20000] "行星半径（公里）"
//! param atmo_height: float = 100 [5, 1000] "大气层厚度 / 天空高度（公里）"
//! param height_scale: float = 1.0 [0.01, 20] "高度比例（1 格 = 多少米）"
//! param sea_level: float = 64 [-1000, 1000] "海平面（格）"
//! param ground_albedo: float = 0.3 [0, 1] "地面反照率"
//! section: 瑞利散射（天空的蓝）
//! param ray_color: color = 0.1753 0.4096 1.0 "散射颜色比例"
//! param ray_strength: float = 33.1 [0, 200] "强度（×0.001/公里）"
//! param ray_height: float = 8.0 [0.5, 100] "标高（公里）"
//! section: 米氏散射（雾霾、日晕）
//! param mie_strength: float = 3.996 [0, 100] "散射（×0.001/公里）"
//! param mie_absorb: float = 4.4 [0, 100] "吸收（×0.001/公里）"
//! param mie_height: float = 1.2 [0.1, 20] "标高（公里）"
//! param mie_g: float = 0.8 [0, 0.99] "前向散射（日晕大小）"
//! section: 臭氧
//! param ozone: float = 1.0 [0, 10] "臭氧强度"
//! param ozone_center: float = 25 [0, 200] "臭氧层高度（公里）"
//! param ozone_width: float = 15 [1, 100] "臭氧层半厚（公里）"
//! section: 太阳
//! param sun_illum: float = 10.0 [0, 100] "太阳照度"
//! param sun_color: color = 1 1 1 "太阳颜色"
//! param sun_size: float = 0.53 [0.05, 10] "太阳视直径（度）"
//! param sun_disk: float = 30.0 [0, 500] "太阳圆盘亮度"
//! section: 月亮和星星
//! param moon_size: float = 0.6 [0.05, 20] "月亮视直径（度）"
//! param moon_bright: float = 0.6 [0, 20] "月亮亮度"
//! param moon_color: color = 0.85 0.9 1.0 "月亮颜色"
//! param star_bright: float = 1.0 [0, 20] "星星亮度"
//! param star_density: float = 0.004 [0, 0.05] "星星密度"
//! param night_sky: float = 0.02 [0, 1] "夜空底色亮度"
//! param night_color: color = 0.25 0.35 0.6 "夜空底色"
//! section: 远处空气透视（雾霾感，0 = 关）
//! param haze: float = 0.0 [0, 1] "强度"
//! param haze_dist: float = 20000 [100, 200000] "距离（格）"

// 天气：雨 0..1。云盖满以后太阳看不见，天空变成均匀的灰。
fn overcast() -> f32 {
    return frame.env[0].w;
}

// 太阳、月亮的直射光还剩多少。
fn clear_sky() -> f32 {
    return 1.0 - 0.975 * overcast();
}

fn ray_sphere(ro: vec3<f32>, rd: vec3<f32>, r: f32) -> f32 {
    // 返回最近的正交点距离，没有返回 -1。
    let b = dot(ro, rd);
    let c = dot(ro, ro) - r * r;
    let d = b * b - c;
    if d < 0.0 {
        return -1.0;
    }
    let s = sqrt(d);
    let t0 = -b - s;
    let t1 = -b + s;
    if t0 > 0.0 {
        return t0;
    }
    if t1 > 0.0 {
        return t1;
    }
    return -1.0;
}

fn rb() -> f32 {
    return P.planet_radius;
}

fn rt() -> f32 {
    return P.planet_radius + P.atmo_height;
}

struct Medium {
    ray: vec3<f32>,
    mie: f32,
    ext: vec3<f32>,
}

fn medium(h: f32) -> Medium {
    let rd = exp(-max(h, 0.0) / P.ray_height);
    let md = exp(-max(h, 0.0) / P.mie_height);
    let od = max(0.0, 1.0 - abs(h - P.ozone_center) / P.ozone_width);
    var m: Medium;
    m.ray = P.ray_color * (P.ray_strength * 0.001) * rd;
    m.mie = P.mie_strength * 0.001 * md;
    let oz = vec3(0.650, 1.881, 0.085) * 0.001 * P.ozone * od;
    m.ext = m.ray + vec3((P.mie_strength + P.mie_absorb) * 0.001 * md) + oz;
    return m;
}

fn trans_uv(r: f32, mu: f32) -> vec2<f32> {
    let H = sqrt(max(rt() * rt() - rb() * rb(), 0.0));
    let rho = sqrt(max(r * r - rb() * rb(), 0.0));
    let disc = r * r * (mu * mu - 1.0) + rt() * rt();
    let d = max(0.0, -r * mu + sqrt(max(disc, 0.0)));
    let d_min = rt() - r;
    let d_max = rho + H;
    return vec2((d - d_min) / max(d_max - d_min, 1e-6), rho / max(H, 1e-6));
}

fn sample_trans(r: f32, mu: f32) -> vec3<f32> {
    return textureSampleLevel(transmittance_lut, samp_clamp, trans_uv(r, mu), 0.0).rgb;
}

fn sample_ms(r: f32, mu_s: f32) -> vec3<f32> {
    let uv = vec2(mu_s * 0.5 + 0.5, (r - rb()) / (rt() - rb()));
    return textureSampleLevel(multiscatter_lut, samp_clamp, clamp(uv, vec2(0.0), vec2(1.0)), 0.0).rgb;
}

fn phase_ray(c: f32) -> f32 {
    return 3.0 / (16.0 * PI) * (1.0 + c * c);
}

fn phase_mie(c: f32, g: f32) -> f32 {
    let g2 = g * g;
    return 3.0 / (8.0 * PI) * ((1.0 - g2) * (1.0 + c * c)) / ((2.0 + g2) * pow(max(1.0 + g2 - 2.0 * g * c, 1e-4), 1.5));
}

// 相机到行星中心的距离（公里）。
fn cam_r() -> f32 {
    let h = (frame.cam_pos.y - P.sea_level) * P.height_scale * 0.001;
    return max(rb() + max(h, 0.0) + 0.001, rb() + 0.001);
}

// 太阳光到达某点的透射率（被行星挡住就是 0）。
fn sun_trans(r: f32, mu_s: f32) -> vec3<f32> {
    let ro = vec3(0.0, r, 0.0);
    let sd = vec3(sqrt(max(1.0 - mu_s * mu_s, 0.0)), mu_s, 0.0);
    if ray_sphere(ro, sd, rb()) > 0.0 {
        return vec3(0.0);
    }
    return sample_trans(r, mu_s);
}

// ---------------- 透射率表 ----------------
@compute @workgroup_size(8, 8)
fn transmittance(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<f32>(textureDimensions(transmittance_lut_w));
    if f32(id.x) >= size.x || f32(id.y) >= size.y {
        return;
    }
    let uv = (vec2<f32>(id.xy) + 0.5) / size;
    let H = sqrt(rt() * rt() - rb() * rb());
    let rho = H * uv.y;
    let r = sqrt(rho * rho + rb() * rb());
    let d_min = rt() - r;
    let d_max = rho + H;
    let d = d_min + uv.x * (d_max - d_min);
    var mu = 1.0;
    if d > 0.0 {
        mu = clamp((H * H - rho * rho - d * d) / (2.0 * r * d), -1.0, 1.0);
    }
    let ro = vec3(0.0, r, 0.0);
    let rd = vec3(sqrt(max(1.0 - mu * mu, 0.0)), mu, 0.0);
    let t_top = max(ray_sphere(ro, rd, rt()), 0.0);
    let n = 40;
    let dt = t_top / f32(n);
    var od = vec3(0.0);
    for (var i = 0; i < n; i++) {
        let p = ro + rd * (f32(i) + 0.5) * dt;
        od += medium(length(p) - rb()).ext * dt;
    }
    textureStore(transmittance_lut_w, vec2<i32>(id.xy), vec4(exp(-od), 1.0));
}

// ---------------- 多重散射表 ----------------
@compute @workgroup_size(8, 8)
fn multiscatter(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<f32>(textureDimensions(multiscatter_lut_w));
    if f32(id.x) >= size.x || f32(id.y) >= size.y {
        return;
    }
    let uv = (vec2<f32>(id.xy) + 0.5) / size;
    let mu_s = uv.x * 2.0 - 1.0;
    let r = rb() + max(uv.y, 0.002) * (rt() - rb());
    let ro = vec3(0.0, r, 0.0);
    let sun = vec3(sqrt(max(1.0 - mu_s * mu_s, 0.0)), mu_s, 0.0);
    let n_dir = 64;
    var l2 = vec3(0.0);
    var fms = vec3(0.0);
    let iso = 1.0 / (4.0 * PI);
    for (var k = 0; k < n_dir; k++) {
        // 球面斐波那契方向
        let fk = f32(k) + 0.5;
        let cy = 1.0 - 2.0 * fk / f32(n_dir);
        let sy = sqrt(max(1.0 - cy * cy, 0.0));
        let a = fk * 2.39996323;
        let rd = vec3(sy * cos(a), cy, sy * sin(a));
        let t_ground = ray_sphere(ro, rd, rb());
        var t_max = max(ray_sphere(ro, rd, rt()), 0.0);
        if t_ground > 0.0 {
            t_max = min(t_max, t_ground);
        }
        let steps = 20;
        let dt = t_max / f32(steps);
        var T = vec3(1.0);
        var L = vec3(0.0);
        var F = vec3(0.0);
        for (var i = 0; i < steps; i++) {
            let p = ro + rd * (f32(i) + 0.5) * dt;
            let pr = length(p);
            let m = medium(pr - rb());
            let scat = m.ray + vec3(m.mie);
            let sT = exp(-m.ext * dt);
            let ts = sun_trans(pr, dot(p / pr, sun));
            let S = scat * iso * ts;
            let ext = max(m.ext, vec3(1e-7));
            L += T * (S - S * sT) / ext;
            F += T * (scat - scat * sT) / ext;
            T *= sT;
        }
        if t_ground > 0.0 {
            let gp = ro + rd * t_ground;
            let gn = normalize(gp);
            let ts = sun_trans(rb() + 0.001, dot(gn, sun));
            L += T * ts * max(dot(gn, sun), 0.0) * P.ground_albedo / PI;
        }
        l2 += L;
        fms += F;
    }
    l2 /= f32(n_dir);
    fms /= f32(n_dir);
    let psi = l2 / max(vec3(1.0) - fms, vec3(1e-3));
    textureStore(multiscatter_lut_w, vec2<i32>(id.xy), vec4(psi, 1.0));
}

// ---------------- 天空视图表 ----------------
fn horizon_angles(r: f32) -> vec2<f32> {
    let vh = sqrt(max(r * r - rb() * rb(), 0.0));
    let beta = acos(clamp(vh / r, -1.0, 1.0));
    return vec2(PI - beta, beta); // (天顶到地平线的角, beta)
}

fn skyview_dir(uv: vec2<f32>, r: f32) -> vec3<f32> {
    let hz = horizon_angles(r);
    var vza: f32;
    if uv.y < 0.5 {
        var c = 1.0 - 2.0 * uv.y;
        c = 1.0 - c * c;
        vza = hz.x * c;
    } else {
        var c = uv.y * 2.0 - 1.0;
        c = c * c;
        vza = hz.x + hz.y * c;
    }
    let az = uv.x * 2.0 * PI - PI;
    return vec3(sin(vza) * cos(az), cos(vza), sin(vza) * sin(az));
}

fn skyview_uv(local: vec3<f32>, r: f32) -> vec2<f32> {
    let hz = horizon_angles(r);
    let vza = acos(clamp(local.y, -1.0, 1.0));
    var v: f32;
    if vza < hz.x {
        v = (1.0 - sqrt(max(1.0 - vza / hz.x, 0.0))) * 0.5;
    } else {
        v = (sqrt(max((vza - hz.x) / max(hz.y, 1e-5), 0.0)) + 1.0) * 0.5;
    }
    let az = atan2(local.z, local.x);
    return vec2((az + PI) / (2.0 * PI), v);
}

// 世界方向 → 以太阳方位为 +X 的局部方向。
fn to_local(d: vec3<f32>) -> vec3<f32> {
    var sh = frame.sun_dir.xz;
    if dot(sh, sh) < 1e-8 {
        sh = vec2(1.0, 0.0);
    }
    sh = normalize(sh);
    let perp = vec2(-sh.y, sh.x);
    return vec3(dot(d.xz, sh), d.y, dot(d.xz, perp));
}

// 地平线以下用地平线的颜色（和 real_fog 一样）：表的下半是星球的地面，世界边缘外面会露出一条深灰的带子。
fn sky_radiance(d: vec3<f32>) -> vec3<f32> {
    var uv = skyview_uv(to_local(d), cam_r());
    uv.y = min(uv.y, 0.5 - 0.5 / f32(textureDimensions(skyview_lut).y));
    return textureSampleLevel(skyview_lut, samp_clamp, uv, 0.0).rgb;
}

@compute @workgroup_size(8, 8)
fn skyview(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<f32>(textureDimensions(skyview_lut_w));
    if f32(id.x) >= size.x || f32(id.y) >= size.y {
        return;
    }
    let uv = (vec2<f32>(id.xy) + 0.5) / size;
    let r = cam_r();
    let rd = skyview_dir(uv, r);
    let ro = vec3(0.0, r, 0.0);
    let sy = frame.sun_dir.y;
    let sun = vec3(sqrt(max(1.0 - sy * sy, 0.0)), sy, 0.0);
    let t_ground = ray_sphere(ro, rd, rb());
    var t_max = max(ray_sphere(ro, rd, rt()), 0.0);
    if t_ground > 0.0 {
        t_max = min(t_max, t_ground);
    }
    let steps = 32;
    let dt = t_max / f32(steps);
    let c = dot(rd, sun);
    let pr_ = phase_ray(c);
    let pm = phase_mie(c, P.mie_g * (1.0 - overcast()));
    var T = vec3(1.0);
    var L = vec3(0.0);
    for (var i = 0; i < steps; i++) {
        let p = ro + rd * (f32(i) + 0.5) * dt;
        let pr = length(p);
        let m = medium(pr - rb());
        let mu_s = dot(p / pr, sun);
        let ts = sun_trans(pr, mu_s);
        let ms = sample_ms(pr, mu_s);
        let S = (m.ray * pr_ + vec3(m.mie * pm)) * ts + (m.ray + vec3(m.mie)) * ms;
        let sT = exp(-m.ext * dt);
        L += T * (S - S * sT) / max(m.ext, vec3(1e-7));
        T *= sT;
    }
    let w = overcast();
    if w > 0.0 {
        let gray = vec3(0.80, 0.96, 1.22) * luminance(L) * mix(0.55, 0.25, frame.env[1].w);
        L = mix(L, gray, 0.92 * w) + vec3(0.8, 0.85, 1.0) * 0.05 * frame.env[4].w;
    }
    textureStore(skyview_lut_w, vec2<i32>(id.xy), vec4(L, 1.0));
}

// ---------------- 环境光（给光照和云用） ----------------
var<workgroup> acc_up: array<vec3<f32>, 64>;
var<workgroup> acc_side: array<vec3<f32>, 64>;

@compute @workgroup_size(64)
fn ambient(@builtin(local_invocation_index) li: u32) {
    // 上半球 64 个方向，余弦加权求天空照度。
    let fk = f32(li) + 0.5;
    let cy = 1.0 - fk / 64.0;
    let syy = sqrt(max(1.0 - cy * cy, 0.0));
    let a = fk * 2.39996323;
    let d = vec3(syy * cos(a), cy, syy * sin(a));
    let L = sky_radiance(d) * P.sun_illum;
    let w = 2.0 * PI / 64.0; // 每个方向占的立体角
    acc_up[li] = L * d.y * w;
    let side = (max(d.x, 0.0) + max(-d.x, 0.0) + max(d.z, 0.0) + max(-d.z, 0.0)) * 0.25;
    acc_side[li] = L * side * w;
    workgroupBarrier();
    if li == 0u {
        var up = vec3(0.0);
        var sd = vec3(0.0);
        for (var i = 0; i < 64; i++) {
            up += acc_up[i];
            sd += acc_side[i];
        }
        let night = P.night_color * P.night_sky;
        shared_data[0] = vec4(up / PI + night, 1.0);
        shared_data[1] = vec4(sd / PI + night * 0.5, 1.0);
        let r = cam_r();
        let sun_t = sun_trans(r, frame.sun_dir.y);
        shared_data[2] = vec4(P.sun_illum * P.sun_color * sun_t / PI * clear_sky(), 1.0);
        shared_data[3] = vec4(P.moon_color * P.moon_bright * max(frame.moon_dir.y, 0.0) * clear_sky(), 1.0);
        // 给别的模块用的大气参数：行星半径、大气顶半径（公里）、高度比例、海平面
        shared_data[4] = vec4(rb(), rt(), P.height_scale, P.sea_level);
        // 太阳照度：skyview_lut 乘它才是真正的天空亮度
        shared_data[5] = vec4(P.sun_illum, 0.0, 0.0, 0.0);
    }
}

// ---------------- 画天空 ----------------
fn stars(d: vec3<f32>) -> f32 {
    let cell_scale = 300.0;
    let q = d * cell_scale;
    let c = floor(q);
    let h = hash13(c);
    if h > 1.0 - P.star_density * 10.0 {
        let center = c + vec3(hash13(c + 1.7), hash13(c + 3.1), hash13(c + 5.3));
        let dist = length(q - center);
        let tw = 0.7 + 0.3 * sin(frame.time.x * (1.0 + h * 3.0) + h * 100.0);
        return smoothstep(0.35, 0.0, dist) * tw * (0.3 + h);
    }
    return 0.0;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<u32>(frame.resolution.xy);
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    let p = vec2<i32>(id.xy);
    let uv = pixel_uv(id.xy);
    let depth = textureLoad(g_depth, p, 0);
    let d = view_dir(uv);
    let sky = sky_radiance(d) * P.sun_illum;
    if depth > 0.0 {
        var c = textureLoad(hdr_in, p, 0).rgb;
        if P.haze > 0.0 {
            let dist = length(rel_pos(uv, depth));
            let f = (1.0 - exp(-dist / P.haze_dist)) * P.haze;
            c = mix(c, sky, f);
        }
        textureStore(hdr_out, p, vec4(c, 1.0));
        return;
    }
    var c = sky;
    let r = cam_r();
    let ro = vec3(0.0, r, 0.0);
    let hits_ground = ray_sphere(ro, vec3(0.0, d.y, sqrt(max(1.0 - d.y * d.y, 0.0))), rb()) > 0.0;
    let view_t = select(sample_trans(r, d.y), vec3(0.0), hits_ground);

    // 太阳圆盘（边缘变暗）
    let sun_r = radians(P.sun_size * 0.5);
    let cs = dot(d, frame.sun_dir.xyz);
    let ang = acos(clamp(cs, -1.0, 1.0));
    if ang < sun_r {
        let x = ang / sun_r;
        let limb = pow(max(1.0 - x * x, 0.0), 0.4);
        c += P.sun_illum * P.sun_color * P.sun_disk * limb * view_t * pow(1.0 - overcast(), 4.0);
    }
    // 月亮
    let moon_r = radians(P.moon_size * 0.5);
    let am = acos(clamp(dot(d, frame.moon_dir.xyz), -1.0, 1.0));
    if am < moon_r {
        c += P.moon_color * P.moon_bright * view_t * pow(1.0 - overcast(), 4.0);
    }
    // 星星 + 夜空底色（白天被天空亮度盖过）
    let night = smoothstep(0.15, -0.15, frame.sun_dir.y);
    let base_t = sample_trans(r, max(d.y, cos(horizon_angles(r).x)));
    c += (vec3(stars(d) * P.star_bright * (1.0 - overcast())) * view_t + P.night_color * P.night_sky * base_t) * night;
    textureStore(hdr_out, p, vec4(c, 1.0));
}
