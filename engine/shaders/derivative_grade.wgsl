//! name: Derivative 曝光·泛光·调色
//! kind: generic
//!
//! 照抄 Derivative d24.4.14（HaringPro，保留所有权利，仅供自用，不得发布）：
//!   Temporal.vert 的自动曝光、DownSample.glsl / BlurH / BlurV 的泛光拼图、Grade.glsl（泛光合成、Purkinje、
//!   曝光、暗角、AgX Minimal + 调色 + 白平衡、21:9 电影黑边）。
//! 输出是显示用的编码值（和原版一样，AgX Minimal 不做 2.2 解码），后面要接“Derivative 锐化与输出”。
//! 原版的 AcademyFit / AcademyFull / AgX Full 这次没搬（用户设置用的是 AgX Minimal）。
//!
//! section: 曝光
//! param auto_exposure: bool = true "自动曝光"
//! param exposure_speed: float = 1.0 [0.1, 10] "曝光变化速度"
//! param exposure_bias: float = 0.0 [-2, 2] "自动曝光偏移"
//! param manual_exposure: float = 12.0 [0.1, 50] "手动曝光值"
//! section: 泛光
//! param bloom: bool = true "泛光"
//! param bloom_amount: float = 1.0 [0.1, 20] "泛光强度"
//! param blur_samples: int = 1 [1, 6] "降采样模糊半径"
//! section: 调色
//! param purkinje: bool = true "Purkinje 暗视觉偏移（暗处偏蓝）"
//! param color_grading: bool = true "调色"
//! param brightness: float = 1.0 [0, 3] "亮度"
//! param gamma: float = 1.0 [0.1, 3] "伽马"
//! param contrast: float = 1.0 [0, 3] "对比度"
//! param saturation: float = 0.9 [0.1, 3] "饱和度"
//! param white_balance: float = 7200 [2500, 12000] "白平衡（K）"
//! section: 画面
//! param vignette: bool = true "暗角"
//! param vignette_strength: float = 3.0 [0.1, 5] "暗角强度"
//! param cinematic: bool = true "电影黑边（21:9）"

// ---------- Common.inc ----------
fn d_luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3(0.2722, 0.6741, 0.0537));
}

fn d_remap(e0: f32, e1: f32, x: f32) -> f32 {
    return clamp((x - e0) / (e1 - e0), 0.0, 1.0);
}

fn d_curve(x: f32) -> f32 {
    return x * x * (3.0 - 2.0 * x);
}

fn color_saturation(c: vec3<f32>, s: f32) -> vec3<f32> {
    return mix(vec3(d_luminance(c)), c, s);
}

fn blackbody(t: f32) -> vec3<f32> {
    let vx = vec4(-0.2661239e9, -0.2343580e6, 0.8776956e3, 0.179910);
    let vy = vec4(-1.1063814, -1.34811020, 2.18555832, -0.20219683);
    let it = 1.0 / t;
    let it2 = it * it;
    let x = dot(vx, vec4(it * it2, it2, it, 1.0));
    let x2 = x * x;
    let y = dot(vy, vec4(x * x2, x2, x, 1.0));
    let xyz_to_srgb = mat3x3<f32>(
        3.2404542, -1.5371385, -0.4985314,
        -0.9692660, 1.8760108, 0.0415560,
        0.0556434, -0.2040259, 1.0572252
    );
    let srgb = vec3(x / y, 1.0, (1.0 - (x + y)) / y) * xyz_to_srgb;
    return max(srgb, vec3(0.0));
}

// ---------- 场景 mip 链（原版用的是 colortex5 的硬件 mipmap） ----------
fn mip_down(id: vec3<u32>, src_level: i32) -> vec4<f32> {
    let s = vec2<i32>(textureDimensions(scene_mips, src_level)) - 1;
    let p = vec2<i32>(id.xy) * 2;
    let a = textureLoad(scene_mips, min(p, s), src_level);
    let b = textureLoad(scene_mips, min(p + vec2(1, 0), s), src_level);
    let c = textureLoad(scene_mips, min(p + vec2(0, 1), s), src_level);
    let d = textureLoad(scene_mips, min(p + vec2(1, 1), s), src_level);
    return (a + b + c + d) * 0.25;
}

@compute @workgroup_size(8, 8)
fn mip1(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = textureDimensions(scene_mip_w1);
    if id.x >= n.x || id.y >= n.y { return; }
    // 第 0 级就是画面本身，不用另外拷一份
    let s = vec2<i32>(textureDimensions(hdr_in)) - 1;
    let p = vec2<i32>(id.xy) * 2;
    let c = textureLoad(hdr_in, min(p, s), 0) + textureLoad(hdr_in, min(p + vec2(1, 0), s), 0)
        + textureLoad(hdr_in, min(p + vec2(0, 1), s), 0) + textureLoad(hdr_in, min(p + vec2(1, 1), s), 0);
    textureStore(scene_mip_w1, p / 2, c * 0.25);
}
@compute @workgroup_size(8, 8)
fn mip2(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = textureDimensions(scene_mip_w2);
    if id.x >= n.x || id.y >= n.y { return; }
    textureStore(scene_mip_w2, vec2<i32>(id.xy), mip_down(id, 1));
}
@compute @workgroup_size(8, 8)
fn mip3(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = textureDimensions(scene_mip_w3);
    if id.x >= n.x || id.y >= n.y { return; }
    textureStore(scene_mip_w3, vec2<i32>(id.xy), mip_down(id, 2));
}
@compute @workgroup_size(8, 8)
fn mip4(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = textureDimensions(scene_mip_w4);
    if id.x >= n.x || id.y >= n.y { return; }
    textureStore(scene_mip_w4, vec2<i32>(id.xy), mip_down(id, 3));
}
@compute @workgroup_size(8, 8)
fn mip5(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = textureDimensions(scene_mip_w5);
    if id.x >= n.x || id.y >= n.y { return; }
    textureStore(scene_mip_w5, vec2<i32>(id.xy), mip_down(id, 4));
}
@compute @workgroup_size(8, 8)
fn mip6(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = textureDimensions(scene_mip_w6);
    if id.x >= n.x || id.y >= n.y { return; }
    textureStore(scene_mip_w6, vec2<i32>(id.xy), mip_down(id, 5));
}
@compute @workgroup_size(8, 8)
fn mip7(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = textureDimensions(scene_mip_w7);
    if id.x >= n.x || id.y >= n.y { return; }
    textureStore(scene_mip_w7, vec2<i32>(id.xy), mip_down(id, 6));
}

// 画面中线到黑边的距离（0..1，≥ 1 = 没有黑边）。
fn bar_edge() -> f32 {
    return frame.misc.z * (9.0 / 21.0);
}

// ---------- 自动曝光（Temporal.vert: CalculateAverageExposure） ----------
var<workgroup> ex_sum: array<f32, 64>;
var<workgroup> ex_w: array<f32, 64>;

@compute @workgroup_size(64)
fn measure(@builtin(local_invocation_index) li: u32) {
    let tiles = vec2<i32>(textureDimensions(scene_mips, 6));
    var s = 0.0;
    var w = 0.0;
    let total = tiles.x * tiles.y;
    for (var k = i32(li); k < total; k += 64) {
        let x = k % tiles.x;
        let y = k / tiles.x;
        let lum = d_luminance(textureLoad(scene_mips, vec2(x, y), 6).rgb);
        var weight = 1.0 - d_remap(0.25, 0.75, length(vec2<f32>(vec2(x, y)) / vec2<f32>(tiles) * 2.0 - 1.0));
        weight = d_curve(weight) * 0.9 + 0.1;
        s += max(log(lum), -18.0) * weight;
        w += weight;
    }
    ex_sum[li] = s;
    ex_w[li] = w;
    workgroupBarrier();
    if li != 0u {
        return;
    }
    var ts = 0.0;
    var tw = 0.0;
    for (var i = 0; i < 64; i++) {
        ts += ex_sum[i];
        tw += ex_w[i];
    }
    var exposure = exp(ts / max(tw, 1.0) * 0.75);
    if P.auto_exposure != 0u {
        let K = 19.0;
        let calibration = exp2(P.exposure_bias) * K * 1e-2;
        let a = K * 1e-2 * 18.0;
        let b = a - K * 1e-2 * 0.04;
        let target_exposure = calibration / (a - b * exp(-exposure / b));
        let prev = clamp(shared_data[24].x, 0.0, 65535.0);
        let speed = select(1.0, 1.5, target_exposure < prev);
        exposure = mix(target_exposure, prev, exp(-speed * frame.misc.x * P.exposure_speed));
    } else {
        exposure = 1.0 / P.manual_exposure * 0.8;
    }
    shared_data[24] = vec4(exposure, 0.0, 0.0, 0.0);
    // 白平衡矩阵整屏都一样，在这里算一次
    let wb = white_balance_matrix();
    shared_data[26] = vec4(wb[0], 0.0);
    shared_data[27] = vec4(wb[1], 0.0);
    shared_data[28] = vec4(wb[2], 0.0);
    // 告诉景深：黑边从哪里开始（见 derivative_dof.wgsl 的 focus）
    shared_data[29] = vec4(select(0.0, bar_edge(), P.cinematic != 0u), 0.0, 0.0, 0.0);
}

// ---------- 泛光拼图（DownSample.glsl） ----------
fn tile_offset(lod: i32, px: vec2<f32>) -> vec2<f32> {
    let lod_mult = floor(f32(lod) * 0.5 + vec2(0.0, 0.5));
    let offset = vec2(1.0 / 3.0, 2.0 / 3.0) * (1.0 - exp2(-2.0 * lod_mult));
    return lod_mult * 16.0 * px + offset;
}

fn dual_blur_down(frag: vec2<f32>, lod: i32) -> vec3<f32> {
    let px = frame.resolution.zw;
    let scale = exp2(f32(lod));
    let texel_offset = px * scale;
    var coord = frag * px - tile_offset(lod - 1, px);
    coord *= scale;
    if any(abs(coord - 0.5) >= texel_offset + 0.5) {
        return vec3(0.0);
    }
    var tile = vec3(0.0);
    var sw = 0.0;
    let r = P.blur_samples;
    for (var y = -r; y <= r; y++) {
        for (var x = -r; x <= r; x++) {
            var weight = clamp(1.0 - length(vec2(f32(x), f32(y))) * 0.25, 0.0, 1.0);
            weight *= weight;
            tile += textureSampleLevel(scene_mips, samp_clamp, coord + vec2(f32(x), f32(y)) * texel_offset, f32(lod)).rgb * weight;
            sw += weight;
        }
    }
    return tile / sw;
}

@compute @workgroup_size(8, 8)
fn bloom_down(@builtin(global_invocation_id) id: vec3<u32>) {
    if P.bloom == 0u { return; }
    let size = vec2<u32>(frame.resolution.xy);
    if id.x >= size.x || id.y >= size.y { return; }
    let frag = vec2<f32>(id.xy) + 0.5;
    var t = vec3(0.0);
    for (var l = 1; l <= 7; l++) {
        t += dual_blur_down(frag, l);
    }
    textureStore(scratch_a_w, vec2<i32>(id.xy), vec4(clamp(t, vec3(0.0), vec3(65535.0)), 1.0));
}

// ---------- BlurH / BlurV ----------
fn blur_weight(i: i32) -> f32 {
    switch abs(i) {
        case 0: { return 0.27343750; }
        case 1: { return 0.21875000; }
        case 2: { return 0.10937500; }
        case 3: { return 0.03125000; }
        default: { return 0.00390625; }
    }
}

fn tile_index(id: vec3<u32>) -> i32 {
    return i32(-log2(1.0 - (f32(id.x) + 0.5) * frame.resolution.z));
}

@compute @workgroup_size(8, 8)
fn blur_h(@builtin(global_invocation_id) id: vec3<u32>) {
    if P.bloom == 0u { return; }
    let size = vec2<u32>(frame.resolution.xy);
    if id.x >= size.x || id.y >= size.y { return; }
    let t = vec2<i32>(id.xy);
    if tile_index(id) > 7 {
        textureStore(scratch_b_w, t, vec4(0.0));
        return;
    }
    let s = vec2<i32>(size) - 1;
    var c = vec3(0.0);
    for (var i = -4; i <= 4; i++) {
        c += textureLoad(scratch_a, clamp(t + vec2(i, 0), vec2(0), s), 0).rgb * blur_weight(i);
    }
    textureStore(scratch_b_w, t, vec4(c, 1.0));
}

@compute @workgroup_size(8, 8)
fn blur_v(@builtin(global_invocation_id) id: vec3<u32>) {
    if P.bloom == 0u { return; }
    let size = vec2<u32>(frame.resolution.xy);
    if id.x >= size.x || id.y >= size.y { return; }
    let t = vec2<i32>(id.xy);
    if tile_index(id) > 7 {
        textureStore(scratch_a_w, t, vec4(0.0));
        return;
    }
    let s = vec2<i32>(size) - 1;
    var c = vec3(0.0);
    for (var i = -4; i <= 4; i++) {
        c += textureLoad(scratch_b, clamp(t + vec2(0, i), vec2(0), s), 0).rgb * blur_weight(i);
    }
    textureStore(scratch_a_w, t, vec4(c, 1.0));
}

// ---------- Grade.glsl ----------
fn cubic(x: f32) -> vec4<f32> {
    let x2 = x * x;
    let x3 = x2 * x;
    var w: vec4<f32>;
    w.x = -x3 + 3.0 * x2 - 3.0 * x + 1.0;
    w.y = 3.0 * x3 - 6.0 * x2 + 4.0;
    w.z = -3.0 * x3 + 3.0 * x2 + 3.0 * x + 1.0;
    w.w = x3;
    return w / 6.0;
}

fn texture_bicubic(tex: texture_2d<f32>, coord_in: vec2<f32>) -> vec4<f32> {
    let res = vec2<f32>(textureDimensions(tex));
    var coord = coord_in * res - 0.5;
    let f = fract(coord);
    coord -= f;
    let xc = cubic(f.x);
    let yc = cubic(f.y);
    let c = coord.xxyy + vec2(-0.5, 1.5).xyxy;
    let s = vec4(xc.xz + xc.yw, yc.xz + yc.yw);
    var offset = c + vec4(xc.y, xc.w, yc.y, yc.w) / s;
    offset *= 1.0 / res.xxyy;
    let s0 = textureSampleLevel(tex, samp_clamp, offset.xz, 0.0);
    let s1 = textureSampleLevel(tex, samp_clamp, offset.yz, 0.0);
    let s2 = textureSampleLevel(tex, samp_clamp, offset.xw, 0.0);
    let s3 = textureSampleLevel(tex, samp_clamp, offset.yw, 0.0);
    let sx = s.x / (s.x + s.y);
    let sy = s.z / (s.z + s.w);
    return mix(mix(s3, s2, sx), mix(s1, s0, sx), sy);
}

fn dual_blur_up(uv: vec2<f32>, lod: i32) -> vec3<f32> {
    let scale = exp2(-f32(lod));
    let coord = uv * scale + tile_offset(lod - 1, frame.resolution.zw);
    return texture_bicubic(scratch_a, coord).rgb;
}

// 七层泛光先在半分辨率（= 第 1 层的大小，像素正好对上）加成一张，main 里只放大一次，不用每个像素放大七次。
@compute @workgroup_size(8, 8)
fn bloom_up(@builtin(global_invocation_id) id: vec3<u32>) {
    if P.bloom == 0u { return; }
    let uv = (vec2<f32>(id.xy) + 0.5) * 2.0 * frame.resolution.zw;
    var bloom = textureLoad(scratch_a, vec2<i32>(id.xy), 0).rgb;
    bloom += dual_blur_up(uv, 2) * 0.83333333;
    bloom += dual_blur_up(uv, 3) * 0.69444444;
    bloom += dual_blur_up(uv, 4) * 0.57870370;
    bloom += dual_blur_up(uv, 5) * 0.48225309;
    bloom += dual_blur_up(uv, 6) * 0.40187757;
    bloom += dual_blur_up(uv, 7) * 0.33489798;
    textureStore(scratch_b_w, vec2<i32>(id.xy), vec4(bloom * 0.23118661, 1.0));
}

fn bloom_add(color: vec3<f32>, uv: vec2<f32>) -> vec3<f32> {
    let bloom = texture_bicubic(scratch_b, uv * 0.5).rgb;
    var amount = P.bloom_amount * 0.15;
    let exposure = shared_data[24].x;
    amount /= max(exposure, 1.0) * 0.7 + 0.3;
    return color + bloom * amount;
}

const RGB_TO_XYZ = mat3x3<f32>(
    0.4124564, 0.3575761, 0.1804375,
    0.2126729, 0.7151522, 0.0721750,
    0.0193339, 0.1191920, 0.9503041
);

const XYZ_TO_RGB = mat3x3<f32>(
    3.2409699419, -1.5373831776, -0.4986107603,
    -0.9692436363, 1.8759675015, 0.0415550574,
    0.0556300797, -0.2039769589, 1.0569715142
);

fn purkinje_shift(color: vec3<f32>) -> vec3<f32> {
    let rod = vec3(7.15e-5, 4.81e-1, 3.28e-1);
    let xyz = color * RGB_TO_XYZ;
    let scot = max(xyz * (1.33 * (1.0 + (xyz.y + xyz.z) / max(xyz.x, 1e-9)) - 1.68), vec3(0.0));
    let p = dot(rod, scot * XYZ_TO_RGB);
    return mix(color, p * vec3(0.5, 0.7, 1.0), exp(-p * 90.0));
}

fn inverse3(m: mat3x3<f32>) -> mat3x3<f32> {
    let a = m[0];
    let b = m[1];
    let c = m[2];
    let r0 = cross(b, c);
    let r1 = cross(c, a);
    let r2 = cross(a, b);
    let det = dot(a, r0);
    return transpose(mat3x3<f32>(r0, r1, r2)) * (1.0 / det);
}

fn chromatic_adaptation(src_xyz: vec3<f32>, dst_xyz: vec3<f32>) -> mat3x3<f32> {
    let bradford = mat3x3<f32>(
        0.89510, -0.75020, 0.03890,
        0.26640, 1.71350, -0.06850,
        -0.16140, 0.03670, 1.02960
    );
    let src_lms = src_xyz * bradford;
    let dst_lms = dst_xyz * bradford;
    let q = dst_lms / src_lms;
    let von_kries = mat3x3<f32>(q.x, 0.0, 0.0, 0.0, q.y, 0.0, 0.0, 0.0, q.z);
    return (bradford * von_kries) * inverse3(bradford);
}

fn white_balance_matrix() -> mat3x3<f32> {
    let src_xyz = blackbody(P.white_balance) * RGB_TO_XYZ;
    let dst_xyz = blackbody(6500.0) * RGB_TO_XYZ;
    return RGB_TO_XYZ * chromatic_adaptation(src_xyz, dst_xyz) * XYZ_TO_RGB;
}

fn contrast(c: vec3<f32>) -> vec3<f32> {
    let log_mid = log2(0.16);
    let x = log2(c + 1e-6) - log_mid;
    return max(exp2(x * P.contrast + log_mid) - 1e-6, vec3(0.0));
}

fn agx_contrast_7th(x: vec3<f32>) -> vec3<f32> {
    let x2 = x * x;
    let x4 = x2 * x2;
    return -17.86 * x4 * x2 * x + 78.01 * x4 * x2 - 126.7 * x4 * x + 92.06 * x4 - 28.72 * x2 * x + 4.361 * x2 - 0.1718 * x + 0.002857;
}

fn agx_minimal(v_in: vec3<f32>) -> vec3<f32> {
    let agx_mat = mat3x3<f32>(
        0.842479062253094, 0.0423282422610123, 0.0423756549057051,
        0.0784335999999992, 0.878468636469772, 0.0784336,
        0.0792237451477643, 0.0791661274605434, 0.879142973793104
    );
    let min_ev = -8.0;
    let max_ev = 6.0;
    var v = agx_mat * v_in * 8.0;
    v = clamp(log2(v), vec3(min_ev), vec3(max_ev));
    v = (v - min_ev) / (max_ev - min_ev);
    v = agx_contrast_7th(v);
    if P.color_grading != 0u {
        v = contrast(v * P.brightness);
        v = pow(max(v, vec3(0.0)), vec3(1.0 / P.gamma));
        v = color_saturation(v, P.saturation);
        if abs(P.white_balance - 6500.0) > 0.5 {
            v = v * mat3x3<f32>(shared_data[26].xyz, shared_data[27].xyz, shared_data[28].xyz);
        }
    }
    let agx_mat_inv = mat3x3<f32>(
        1.19687900512017, -0.0528968517574562, -0.0529716355144438,
        -0.0980208811401368, 1.15190312990417, -0.0980434501171241,
        -0.0990297440797205, -0.0989611768448433, 1.15107367264116
    );
    return agx_mat_inv * v;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<u32>(frame.resolution.xy);
    if id.x >= size.x || id.y >= size.y { return; }
    let texel = vec2<i32>(id.xy);
    let uv = pixel_uv(id.xy);
    if P.cinematic != 0u && abs(uv.y - 0.5) * 2.0 > bar_edge() {
        textureStore(hdr_out, texel, vec4(0.0, 0.0, 0.0, 1.0));
        return;
    }
    var color = textureLoad(hdr_in, texel, 0).rgb;
    if P.bloom != 0u {
        color = bloom_add(color, uv);
    }
    if P.purkinje != 0u {
        color = purkinje_shift(color);
    }
    color *= shared_data[24].x;
    if P.vignette != 0u {
        let d = uv - 0.5;
        color *= exp(-2.0 * dot(d, d) * P.vignette_strength);
    }
    color = agx_minimal(color);
    textureStore(hdr_out, texel, vec4(clamp(color, vec3(0.0), vec3(1.0)), 1.0));
}
