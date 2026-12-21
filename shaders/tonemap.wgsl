//! name: 曝光与色调映射
//! kind: tonemap
//!
//! 自动曝光（测整个画面的平均对数亮度，平滑适应）+ 色调映射 + 基础调色。输出 0..1 的线性颜色。
//!
//! section: 曝光
//! param auto_exp: bool = true "自动曝光"
//! param key: float = 0.18 [0.01, 1] "目标中间灰"
//! param ev: float = 0.0 [-8, 8] "曝光补偿（EV）"
//! param manual: float = 1.0 [0.001, 100] "手动曝光倍数"
//! param min_exp: float = 0.05 [0.0001, 10] "最小曝光"
//! param max_exp: float = 50.0 [0.1, 10000] "最大曝光"
//! param adapt_up: float = 2.0 [0.05, 20] "变亮适应速度"
//! param adapt_down: float = 1.0 [0.05, 20] "变暗适应速度"
//! section: 色调映射
//! param op: enum = 3 [不映射|Reinhard|ACES|AgX|Uncharted2] "曲线"
//! param white: float = 4.0 [1, 32] "白点（Reinhard / Uncharted2）"
//! section: 调色
//! param saturation: float = 1.0 [0, 2] "饱和度"
//! param contrast: float = 1.0 [0.5, 2] "对比度"
//! param gain: color = 1 1 1 "增益（亮部偏色）"
//! param lift: color = 0 0 0 "提升（暗部偏色）"
//! param gamma: float = 1.0 [0.3, 3] "伽马"
//! param vignette: float = 0.0 [0, 1] "暗角"

var<workgroup> sums: array<f32, 256>;

@compute @workgroup_size(16, 16)
fn measure(@builtin(local_invocation_index) li: u32, @builtin(local_invocation_id) lid: vec3<u32>) {
    // 16×16 线程，每个线程采 4×4 个点，覆盖整个画面（中间权重大一点）。
    var s = 0.0;
    var w = 0.0;
    for (var j = 0u; j < 4u; j++) {
        for (var i = 0u; i < 4u; i++) {
            let g = vec2<f32>(lid.xy * 4u + vec2(i, j)) + 0.5;
            let uv = g / 64.0;
            let p = vec2<i32>(uv * frame.resolution.xy);
            let l = luminance(textureLoad(hdr_in, p, 0).rgb);
            let cw = 1.0 - 0.5 * length(uv - 0.5);
            s += log2(max(l, 1e-5)) * cw;
            w += cw;
        }
    }
    sums[li] = s / w;
    workgroupBarrier();
    if li == 0u {
        var t = 0.0;
        for (var i = 0; i < 256; i++) {
            t += sums[i];
        }
        let avg = exp2(t / 256.0);
        let target_exp = clamp(P.key / max(avg, 1e-5), P.min_exp, P.max_exp);
        let prev = shared_data[8].x;
        var e = target_exp;
        if prev > 0.0 && frame.time.w > 3.0 {
            let speed = select(P.adapt_down, P.adapt_up, target_exp > prev);
            e = mix(prev, target_exp, 1.0 - exp(-frame.misc.x * speed));
        }
        shared_data[8] = vec4(e, avg, 0.0, 0.0);
    }
}

fn aces(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3(0.0), vec3(1.0));
}

fn uc2(x: vec3<f32>) -> vec3<f32> {
    let A = 0.15;
    let B = 0.50;
    let C = 0.10;
    let D = 0.20;
    let E = 0.02;
    let F = 0.30;
    return ((x * (A * x + C * B) + D * E) / (x * (A * x + B) + D * F)) - E / F;
}

// AgX（Troy Sobotka）近似
fn agx(c: vec3<f32>) -> vec3<f32> {
    let m = mat3x3<f32>(
        vec3(0.842479062253094, 0.0423282422610123, 0.0423756549057051),
        vec3(0.0784335999999992, 0.878468636469772, 0.0784336),
        vec3(0.0792237451477643, 0.0791661274605434, 0.879142973793104)
    );
    let mi = mat3x3<f32>(
        vec3(1.19687900512017, -0.0528968517574562, -0.0529716355144438),
        vec3(-0.0980208811401368, 1.15190312990417, -0.0980434501171241),
        vec3(-0.0990297440797205, -0.0989611768448433, 1.15107367264116)
    );
    let min_ev = -12.47393;
    let max_ev = 4.026069;
    var x = m * max(c, vec3(1e-10));
    x = clamp((log2(x) - min_ev) / (max_ev - min_ev), vec3(0.0), vec3(1.0));
    let x2 = x * x;
    let x4 = x2 * x2;
    x = 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2 + 0.1191 * x - 0.00232;
    x = mi * x;
    return clamp(pow(max(x, vec3(0.0)), vec3(2.2)), vec3(0.0), vec3(1.0));
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<u32>(frame.resolution.xy);
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    let p = vec2<i32>(id.xy);
    var exposure = P.manual;
    if P.auto_exp != 0u {
        exposure = max(shared_data[8].x, 1e-4);
    }
    var c = textureLoad(hdr_in, p, 0).rgb * exposure * exp2(P.ev);
    switch P.op {
        case 1: { c = c * (1.0 + c / (P.white * P.white)) / (1.0 + c); }
        case 2: { c = aces(c); }
        case 3: { c = agx(c); }
        case 4: { c = uc2(c * 2.0) / uc2(vec3(P.white)); }
        default: { c = clamp(c, vec3(0.0), vec3(1.0)); }
    }
    let l = luminance(c);
    c = mix(vec3(l), c, P.saturation);
    c = (c - 0.18) * P.contrast + 0.18;
    c = c * P.gain + P.lift * (1.0 - c);
    c = pow(max(c, vec3(0.0)), vec3(1.0 / P.gamma));
    let uv = pixel_uv(id.xy);
    let v = 1.0 - P.vignette * pow(length(uv - 0.5) * 1.414, 2.5);
    c *= v;
    textureStore(hdr_out, p, vec4(clamp(c, vec3(0.0), vec3(1.0)), 1.0));
}
