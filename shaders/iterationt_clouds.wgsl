//! name: iterationT 体积云（Nubis）
//! kind: generic
//!
//! 照抄 iterationT 3.2.0（没有许可证 = 保留所有权利，仅供自用，不得发布）Lib/IndividualFounctions/NUBIS.glsl
//! 和 deferred3.fsh 里的调用、云影（CloudShadowTex）。噪声纹理用它自带的三个文件。
//! 差别：
//!   - 原版用自己的预计算大气算云的空气透视（GetSkyRadianceToPoint），这里改用天空模块的查找表近似；
//!   - 原版靠 TAA 平滑每帧变化的蓝噪声，这里没有 TAA，抖动改成固定的 Bayer（不闪）；
//! 需要放在“天空”模块后面（要用它的大气参数和太阳光）。不要和自带的“体积云”同时开。
//!
//! load tex3d_0 = iterationT/CloudNoise_128_128_128.bin 128 128 128 rgba8
//! load tex3d_1 = iterationT/CloudNoise2_32_32_32.bin 32 32 32 rgb8
//! load tex2d_0 = iterationT/noise.png
//!
//! section: 云层
//! param altitude: float = 2000 [0, 20000] "云底高度（格）"
//! param thickness: float = 1000 [100, 10000] "云层厚度（格）"
//! param coverage: float = 0.28 [0.1, 1.5] "覆盖率"
//! param density: float = 1.0 [0, 5] "密度"
//! param scale: float = 0.5 [0.1, 5] "大小比例"
//! param speed: float = 1.0 [0, 100] "风速"
//! section: 光照
//! param moonlight: float = 0.04 [0, 2] "月光照亮云的强度"
//! param sunlighting: float = 1.0 [0, 5] "阳光照明"
//! param skylighting: float = 1.0 [0, 5] "天光照明"
//! param bottom_brightness: float = 0.15 [0.01, 1] "云底亮度"
//! param outscatter: float = 1.3 [0.5, 2] "外散射系数"
//! section: 形状
//! param detail_strength: float = 1.0 [0.1, 4] "细节噪声强度"
//! param base_scale: float = 0.0007 [0.0001, 0.002] "基础噪声尺度"
//! param detail_scale: float = 0.007 [0.001, 0.02] "细节噪声尺度"
//! param coverage_offset: float = 0.68 [0, 0.99] "覆盖噪声偏移"
//! section: 质量
//! param quality: float = 1.0 [0.4, 10] "质量（步进倍数）"
//! param fade: bool = true "远处淡出"
//! param planet_radius: float = 6360000 [10000, 100000000] "行星半径（格）"
//! section: 云影
//! param shadow: bool = true "投射云影"
//! param shadow_range: float = 4096 [2048, 16384] "云影范围"
//! param shadow_strength: float = 1.0 [0, 1] "云影浓度"

// ---------- Utilities.glsl ----------
fn remap_sat(x: f32, e0: f32, e1: f32) -> f32 {
    return clamp((x - e0) / (e1 - e0), 0.0, 1.0);
}

fn curve_(x: f32) -> f32 {
    return x * x * (3.0 - 2.0 * x);
}

fn fsqrt(x: f32) -> f32 {
    return bitcast<f32>(0x1fbd1df5 + (bitcast<i32>(x) >> 1u));
}

fn ray_sphere_i(ori: vec3<f32>, dir: vec3<f32>, radius: f32) -> vec2<f32> {
    let b = dot(ori, dir);
    let c = -radius * radius + dot(ori, ori);
    var d = b * b - c;
    var r = vec2(1e10, -1e10);
    if d >= 0.0 {
        d = sqrt(d);
        r = vec2(-b - d, -b + d);
    }
    return r;
}

fn bayer2(a_in: vec2<f32>) -> f32 {
    let a = floor(a_in);
    return fract(dot(a, vec2(0.5, a.y * 0.75)));
}
fn bayer4(a: vec2<f32>) -> f32 { return bayer2(0.5 * a) * 0.25 + bayer2(a); }
fn bayer8(a: vec2<f32>) -> f32 { return bayer4(0.5 * a) * 0.25 + bayer2(a); }
fn bayer16(a: vec2<f32>) -> f32 { return bayer8(0.5 * a) * 0.25 + bayer2(a); }
fn bayer32(a: vec2<f32>) -> f32 { return bayer16(0.5 * a) * 0.25 + bayer2(a); }
fn bayer64(a: vec2<f32>) -> f32 { return bayer32(0.5 * a) * 0.25 + bayer2(a); }

// ---------- 光源（对应 CompositeVS.glsl：colorShadowlight / colorSkylight / worldShadowVector） ----------
fn shadow_vector() -> vec3<f32> {
    return select(frame.moon_dir.xyz, frame.sun_dir.xyz, frame.sun_dir.y > 0.0);
}

fn color_shadowlight() -> vec3<f32> {
    // 天空模块写的是 照度/π，这里换回照度（和 iterationT 一样：太阳照度与天空辐亮度同一比例）
    return shared_data[2].rgb * PI + shared_data[3].rgb * P.moonlight;
}

fn color_skylight() -> vec3<f32> {
    return shared_data[0].rgb * PI;
}

// ---------- NUBIS.glsl ----------
fn henyey_greenstein(c: f32, g: f32) -> f32 {
    let num = 1.0 - g * g;
    let denom = 1.0 + g * g - 2.0 * g * c;
    let r = inverseSqrt(denom);
    return num * r * r * r * (0.25 / PI);
}

fn curve_top(x_in: f32) -> f32 {
    let x = x_in - 1.0;
    return 1.0 - x * x;
}

// 下雨 0..1（原版的 wetness）。
fn wetness() -> f32 {
    return frame.env[0].w;
}

fn sample_density(cloud_pos_in: vec4<f32>, wind: vec3<f32>, sample_detail: bool) -> vec2<f32> {
    var cloud_pos = cloud_pos_in;
    // 先算不用查噪声的部分和大尺度的覆盖率：再大的噪声也过不了覆盖率的地方就是空的，后面都不用查（结果和全算一样）。
    if cloud_pos.w <= 0.0 || cloud_pos.w >= 1.0 {
        return vec2(0.0);
    }
    var shape = curve_top(clamp(1.0 - cloud_pos.w, 0.0, 1.0)) * 0.5;
    shape += curve_(clamp(1.15 - cloud_pos.w * 1.43, 0.0, 1.0)) * 0.5;
    shape *= fsqrt(clamp(cloud_pos.w * 2.5, 0.0, 1.0)) * 0.2 + 0.8;
    shape *= mix(1.0, curve_top(clamp(cloud_pos.w * 3.0, 0.0, 1.0)), wetness());
    let cov_noise = textureSampleLevel(tex3d_0, samp_repeat, cloud_pos.xyz * vec3(8.5e-5, -1e-5, 8.5e-5) + wind + P.coverage_offset, 0.0).x;
    var coverage = mix(P.coverage, max(P.coverage, 0.96), wetness());
    coverage = remap_sat(1.0 - cov_noise, coverage * 0.2, coverage);
    if shape <= coverage {
        return vec2(0.0);
    }

    let base_noise = textureSampleLevel(tex3d_0, samp_repeat, cloud_pos.xyz * P.base_scale + wind * 10.0, 0.0);
    var base = base_noise.y * 0.4 + base_noise.z * 0.4 + base_noise.w * 0.2;
    base = remap_sat(base_noise.x, base - 1.0, 1.0);

    base *= shape;
    base = remap_sat(base, coverage, 1.0);

    base *= curve_(clamp(cloud_pos.w * 1.8 - 0.8, 0.0, 1.0)) * 2.0 + 1.0;
    base *= curve_top(clamp(cloud_pos.w * 1.8, 0.0, 1.0));
    base = clamp(base, 0.0, 1.0);

    var detailed = 0.0;
    if base > 1e-6 && sample_detail {
        let curl = textureSampleLevel(tex2d_0, samp_repeat, cloud_pos.xy * 0.0001, 0.0).w;
        cloud_pos = vec4(cloud_pos.xy + curl * (100.0 - cloud_pos.w * 100.0), cloud_pos.zw);
        let dn = textureSampleLevel(tex3d_1, samp_repeat, cloud_pos.xyz * P.detail_scale + wind * 140.0, 0.0).xyz;
        detailed = 1.0 - dn.x * 0.625 - dn.y * 0.25 - dn.z * 0.125;
        detailed *= (0.21 - 0.11 * wetness()) * P.detail_strength;
        detailed = remap_sat(base, detailed, 1.0);
    } else {
        detailed = base;
    }
    return vec2(base, detailed);
}

fn set_cloud_pos(marching_pos: vec3<f32>, alt: vec2<f32>, planet_radius: f32, cloud_scale: f32) -> vec4<f32> {
    var cp = vec4(marching_pos, 0.0);
    cp.y = length(cp.xyz + vec3(0.0, planet_radius, 0.0)) - planet_radius;
    cp.w = remap_sat(cp.y, alt.x, alt.y);
    let xyz = cp.xyz * cloud_scale + vec3(30.0 * cp.w, 0.0, -12.0 * cp.w);
    return vec4(xyz, cp.w);
}

fn cloud_lighting(marching_pos_in: vec3<f32>, alt: vec2<f32>, planet_radius: f32, cloud_scale: f32, strength: vec2<f32>, density: vec2<f32>, cloud_pos: vec4<f32>, wind: vec3<f32>, noise: f32, vdotl: f32) -> vec3<f32> {
    var marching_pos = marching_pos_in;
    var step_len = 28.0;
    var light_density = 0.0;
    let sv = shadow_vector();
    for (var i = 0; i < 5; i++) {
        let check = set_cloud_pos(marching_pos + sv * step_len * noise, alt, planet_radius, cloud_scale);
        light_density += sample_density(check, wind, i < 3).y * step_len;
        marching_pos += sv * step_len;
        step_len *= 1.5;
    }
    let hg = henyey_greenstein(vdotl, 0.7);
    var direct = exp2(-light_density * (cloud_pos.w * 0.15 + 0.05)) * (hg + 0.02);
    direct += (1.0 / (light_density * 0.2 + 1.0)) * (henyey_greenstein(vdotl, 0.2) + 0.1);
    direct *= hg * 2.0 + 1.0;
    direct *= mix(P.bottom_brightness, 0.005 + pow(density.y, P.outscatter), curve_(clamp(cloud_pos.w * 3.333 - 0.333, 0.0, 1.0)));
    direct *= pow(max(cloud_pos.w, 0.05), 0.75);
    var color = color_shadowlight() * (direct * strength.x * 36.0 * (1.0 - 0.8 * wetness()));
    var ambient = 1.0 - density.x;
    ambient *= fsqrt(cloud_pos.w);
    color += color_skylight() * (ambient * strength.y * 0.35);
    return color;
}

// ---------- 用天空模块的查找表近似 GetSkyRadianceToPoint ----------
fn atmo_rb() -> f32 { return shared_data[4].x; }
fn atmo_rt() -> f32 { return shared_data[4].y; }

fn cam_r() -> f32 {
    let h = (frame.cam_pos.y - shared_data[4].w) * shared_data[4].z * 0.001;
    return atmo_rb() + max(h, 0.0) + 0.001;
}

fn trans_uv(r: f32, mu: f32) -> vec2<f32> {
    let rb = atmo_rb();
    let rt = atmo_rt();
    let H = sqrt(max(rt * rt - rb * rb, 0.0));
    let rho = sqrt(max(r * r - rb * rb, 0.0));
    let disc = r * r * (mu * mu - 1.0) + rt * rt;
    let d = max(0.0, -r * mu + sqrt(max(disc, 0.0)));
    let d_min = rt - r;
    let d_max = rho + H;
    return vec2((d - d_min) / max(d_max - d_min, 1e-6), rho / max(H, 1e-6));
}

fn trans_at(r: f32, mu: f32) -> vec3<f32> {
    return textureSampleLevel(transmittance_lut, samp_clamp, trans_uv(r, mu), 0.0).rgb;
}

fn sky_radiance(d: vec3<f32>) -> vec3<f32> {
    let rb = atmo_rb();
    let r = cam_r();
    let vh = sqrt(max(r * r - rb * rb, 0.0));
    let beta = acos(clamp(vh / r, -1.0, 1.0));
    let zh = PI - beta;
    var sh = frame.sun_dir.xz;
    if dot(sh, sh) < 1e-8 {
        sh = vec2(1.0, 0.0);
    }
    sh = normalize(sh);
    let local = vec3(dot(d.xz, sh), d.y, dot(d.xz, vec2(-sh.y, sh.x)));
    let vza = acos(clamp(local.y, -1.0, 1.0));
    var v: f32;
    if vza < zh {
        v = (1.0 - sqrt(max(1.0 - vza / zh, 0.0))) * 0.5;
    } else {
        v = (sqrt(max((vza - zh) / max(beta, 1e-5), 0.0)) + 1.0) * 0.5;
    }
    let uv = vec2((atan2(local.z, local.x) + PI) / (2.0 * PI), v);
    // 天空模块的查找表是“太阳照度 = 1”时的值，乘上太阳照度（shared[2] = 照度/π × 透射率，这里取天顶方向近似）
    return textureSampleLevel(skyview_lut, samp_clamp, uv, 0.0).rgb;
}

struct Aerial {
    inscatter: vec3<f32>,
    transmittance: vec3<f32>,
}

fn sky_to_point(dir: vec3<f32>, dist_blocks: f32, sky_scale: f32) -> Aerial {
    let r = cam_r();
    let mu = dir.y;
    let d = dist_blocks * shared_data[4].z * 0.001;
    let rd = sqrt(d * d + 2.0 * r * mu * d + r * r);
    let mud = clamp((r * mu + d) / rd, -1.0, 1.0);
    var a: Aerial;
    a.transmittance = clamp(trans_at(r, mu) / max(trans_at(rd, mud), vec3(1e-6)), vec3(0.0), vec3(1.0));
    a.inscatter = sky_radiance(dir) * sky_scale * (vec3(1.0) - a.transmittance);
    return a;
}

// ---------- 主体（NubisCumulus + deferred3.fsh 的天空部分） ----------
// 返回 rgb = 加上去的光，a = 背景还剩多少。
// dither = 抖动图案的坐标：棋盘一样取的时候用转 45° 的坐标（正好一格挨一格），不然每帧只会用到图案的一半，或者被横向压扁、转头时出竖纹。
fn clouds_at(texel: vec2<i32>, dither: vec2<u32>, color: vec3<f32>) -> vec4<f32> {
    let none = vec4(0.0, 0.0, 0.0, 1.0);
    let id = vec2<u32>(texel);
    let uv = pixel_uv(id);
    let dir = view_dir(uv);
    let cam = frame.cam_pos.xyz;
    let alt = vec2(P.altitude, P.altitude + P.thickness);
    let wind_t = 0.0005 * (frame.time.x * P.speed);
    let wind = vec3(1.0, -0.05, -0.4) * wind_t;

    // ray_r_mu_intersects_ground（用天空模块的行星半径）
    let r = cam_r();
    let rb = atmo_rb();
    let hits_ground = dir.y < 0.0 && r * r * (dir.y * dir.y - 1.0) + rb * rb >= 0.0;
    if !((cam.y > alt.x || !hits_ground) && (cam.y < alt.y || dir.y < 0.0)) {
        return none;
    }

    // 开着时间抗锯齿时每帧换一组抖动，靠累积抹平；没开就用固定的（不闪）。
    var jit = bayer64(vec2<f32>(dither) + 0.5);
    if frame.shadow_info.w > 0.5 {
        jit = fract(jit + (frame.time.w % 64.0) * 0.61803399);
    }
    let noise = vec2(jit, 0.5);
    let planet_radius = P.planet_radius;
    let ray_start = vec3(0.0, planet_radius + cam.y, 0.0);
    let i_bottom = ray_sphere_i(ray_start, dir, planet_radius + alt.x);
    let i_top = ray_sphere_i(ray_start, dir, planet_radius + alt.y);
    let i_march = select(vec2(i_bottom.y, i_top.y), vec2(i_top.x, i_bottom.x), cam.y > alt.y);
    var m_start = i_march.x * dir;
    var m_end = i_march.y * dir;
    let in_cloud = (1.0 - clamp((cam.y - alt.y) * 0.005, 0.0, 1.0)) * (1.0 - clamp((alt.x - cam.y) * 0.005, 0.0, 1.0));
    var i_inner = select(i_top.y, i_bottom.x, i_bottom.y >= 0.0 && cam.y > alt.x);
    i_inner = min(i_inner, 5000.0);
    m_start = m_start * (1.0 - in_cloud) + cam;
    m_end = mix(m_end, i_inner * dir, in_cloud) + cam;

    var steps = 20.0 - clamp(fsqrt(abs(dir.y)) * 1.4 - 0.4, 0.0, 1.0) * 8.0;
    steps = floor(steps * P.quality);
    let step_size = 1.0 / steps;
    let inc = (m_end - m_start) * step_size;
    var pos = m_start + inc * noise.x;

    let strength = vec2(P.sunlighting, P.skylighting);
    let cloud_scale = P.scale;
    let density_mul = P.density * (alt.y - alt.x) * step_size;
    let vdotl = dot(dir, shadow_vector());

    var accum = vec3(0.0);
    var T = 1.0;
    var hit = vec3(0.0);
    var sum_t = 0.0;
    for (var i = 0; i < i32(steps); i++) {
        let cp = set_cloud_pos(pos, alt, planet_radius, cloud_scale);
        let dens = sample_density(cp, wind, true);
        if dens.y >= 1e-6 {
            let c = cloud_lighting(pos, alt, planet_radius, cloud_scale, strength, dens, cp, wind, noise.y, vdotl);
            let absorption = exp2(-dens.y * density_mul);
            accum += c * (T - absorption * T);
            hit += pos * T;
            sum_t += T;
            T *= absorption;
            if T < 0.0001 {
                break;
            }
        }
        pos += inc;
    }

    if T < 0.9999 {
        hit /= max(sum_t, 1e-6);
        let rel = hit - cam;
        // 天空模块里查找表是按太阳照度 1 存的，主体亮度要乘回去：用天顶方向的天空辐亮度比例换算
        let sky_scale = max(luminance(color), 1e-6) / max(luminance(sky_radiance(dir)), 1e-6);
        let ap = sky_to_point(dir, length(rel), sky_scale);
        var t_faded = T;
        if P.fade != 0u {
            let fade = clamp(exp2(-length(rel) * 8e-5), 0.0, 1.0);
            t_faded = mix(1.0, T, fade);
            accum *= fade;
        }
        return vec4(ap.inscatter * (1.0 - t_faded) + accum * ap.transmittance, t_faded);
    }
    return none;
}

// 开着时间抗锯齿时像棋盘一样每帧只算一半像素，下一帧换另一半；这一帧没算的取上下左右四个算过的平均，由时间抗锯齿合起来。
fn checker() -> bool {
    return frame.shadow_info.w > 0.5;
}

fn phase(y: i32) -> i32 {
    return (y + i32(frame.time.w)) & 1;
}

// 第 y 行第 x 个算的是像素 (2x + phase(y), y)，结果写在 scratch_a 的左半边。a < 0 = 不是天空。
@compute @workgroup_size(8, 8)
fn checker_clouds(@builtin(global_invocation_id) id: vec3<u32>) {
    let y = i32(id.y);
    let texel = vec2(i32(id.x) * 2 + phase(y), y);
    let size = vec2<i32>(frame.resolution.xy);
    if !checker() || texel.x >= size.x || texel.y >= size.y {
        return;
    }
    var c = vec4(0.0, 0.0, 0.0, -1.0);
    if textureLoad(g_depth, texel, 0) <= 0.0 && shared_data[4].x > 0.0 {
        c = clouds_at(texel, vec2<u32>(vec2((texel.x + texel.y) >> 1u, (texel.x - texel.y) >> 1u) & vec2(63)), textureLoad(hdr_in, texel, 0).rgb);
    }
    textureStore(scratch_a_w, vec2<i32>(id.xy), c);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<i32>(frame.resolution.xy);
    let p = vec2<i32>(id.xy);
    if p.x >= size.x || p.y >= size.y {
        return;
    }
    let color = textureLoad(hdr_in, p, 0).rgb;
    if textureLoad(g_depth, p, 0) > 0.0 || shared_data[4].x <= 0.0 {
        textureStore(hdr_out, p, vec4(color, 1.0));
        return;
    }
    var c = vec4(0.0, 0.0, 0.0, -1.0);
    if checker() {
        if (p.x & 1) == phase(p.y) {
            c = textureLoad(scratch_a, vec2(p.x >> 1u, p.y), 0);
        } else {
            var sum = vec4(0.0);
            var n = 0.0;
            var near = array<vec2<i32>, 4>(vec2(-1, 0), vec2(1, 0), vec2(0, -1), vec2(0, 1));
            for (var i = 0; i < 4; i++) {
                let q = p + near[i];
                if any(q < vec2(0)) || any(q >= size) {
                    continue;
                }
                let v = textureLoad(scratch_a, vec2(q.x >> 1u, q.y), 0);
                if v.a >= 0.0 {
                    sum += v;
                    n += 1.0;
                }
            }
            if n > 0.0 {
                c = sum / n;
            }
        }
    }
    if c.a < 0.0 {
        c = clouds_at(p, id.xy, color); // 没开时间抗锯齿，或者四周都是方块的小缝
    }
    textureStore(hdr_out, p, vec4(color * c.a + c.rgb, 1.0));
}

// ---------- 云影（CloudShadowTex） ----------
@compute @workgroup_size(8, 8)
fn shadow(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = textureDimensions(cloud_shadow_w);
    if id.x >= n.x || id.y >= n.y {
        return;
    }
    let alt = vec2(P.altitude, P.altitude + P.thickness);
    let wind_t = 0.0005 * (frame.time.x * P.speed);
    let wind = vec3(1.0, -0.05, -0.4) * wind_t;
    let sv = shadow_vector();
    var value = 1.0;
    if P.shadow != 0u && sv.y > 0.01 {
        let coord = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(n) * P.shadow_range - P.shadow_range * 0.5;
        var check = vec4(coord.x + frame.cam_pos.x, 0.0, coord.y + frame.cam_pos.z, 0.0);
        let thick = alt.y - alt.x;
        check += vec4(sv * ((alt.x + thick * 0.25) / sv.y), 0.25);
        var d = sample_density(check, wind, false).y;
        check += vec4(sv * ((thick * 0.25) / sv.y), 0.25);
        d = max(d, sample_density(check, wind, false).y);
        value = exp2(-d * 20.0);
    }
    textureStore(cloud_shadow_w, vec2<i32>(id.xy), vec4(value, 0.0, 0.0, 1.0));
    if id.x == 0u && id.y == 0u {
        // 云影图每个格子对应 y = 0 平面上的位置（和原版一样），光照模块沿太阳方向投到 y = 0 再查。
        shared_data[16] = vec4(P.shadow_range * 0.5, 0.0, select(0.0, 1.0, P.shadow != 0u), P.shadow_strength);
    }
}
