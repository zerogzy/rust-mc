//! name: Derivative 锐化与输出
//! kind: generic
//!
//! 照抄 Derivative d24.4.14（HaringPro，保留所有权利，仅供自用，不得发布）program/Post/Final.glsl：
//! CAS 对比度自适应锐化 + 16×16 Bayer 抖动。最后把显示编码值转回线性（我们的交换链是 sRGB 格式，写入时会再编码一次）。
//!
//! param cas: bool = true "锐化（CAS）"
//! param cas_strength: float = 0.3 [0, 1] "锐化强度"
//! param dither: bool = true "抖动（去色带）"

fn sample_c(p: vec2<i32>) -> vec3<f32> {
    let s = vec2<i32>(frame.resolution.xy) - 1;
    return textureLoad(hdr_in, clamp(p, vec2(0), s), 0).rgb;
}

fn cas_filter(t: vec2<i32>) -> vec3<f32> {
    if P.cas == 0u {
        return sample_c(t);
    }
    let a = sample_c(t + vec2(-1, -1));
    let b = sample_c(t + vec2(0, -1));
    let c = sample_c(t + vec2(1, -1));
    let d = sample_c(t + vec2(-1, 0));
    let e = sample_c(t);
    let f = sample_c(t + vec2(1, 0));
    let g = sample_c(t + vec2(-1, 1));
    let h = sample_c(t + vec2(0, 1));
    let i = sample_c(t + vec2(1, 1));
    let mn = min(a, min(b, min(c, min(d, min(e, min(f, min(g, min(h, i))))))));
    let mx = max(a, max(b, max(c, max(d, max(e, max(f, max(g, max(h, i))))))));
    let amount = sqrt(min(1.0 - mx, mn) / mx);
    let w = amount * mix(-0.125, -0.2, P.cas_strength);
    return ((b + d + f + h) * w + e) / (4.0 * w + 1.0);
}

fn bayer2(a_in: vec2<f32>) -> f32 {
    let a = floor(a_in);
    return fract(dot(a, vec2(0.5, a.y * 0.75)));
}

fn bayer4(a: vec2<f32>) -> f32 {
    return bayer2(0.5 * a) * 0.25 + bayer2(a);
}

fn bayer8(a: vec2<f32>) -> f32 {
    return bayer4(0.5 * a) * 0.25 + bayer2(a);
}

fn bayer16(a: vec2<f32>) -> f32 {
    return bayer8(0.5 * a) * 0.25 + bayer2(a);
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3(2.4)), c / 12.92, c <= vec3(0.04045));
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<u32>(frame.resolution.xy);
    if id.x >= size.x || id.y >= size.y { return; }
    let t = vec2<i32>(id.xy);
    var c = cas_filter(t);
    if P.dither != 0u {
        c += (bayer16(vec2<f32>(id.xy) + 0.5) - 0.5) / 255.0;
    }
    c = clamp(c, vec3(0.0), vec3(1.0));
    textureStore(hdr_out, t, vec4(srgb_to_linear(c), 1.0));
}
