// 花草、树叶片的摆动；terrain.wgsl 和 shadow.wgsl 共用（build.rs 把它接在前面）。

// 近处细节（花草、树叶片、圆枝）画到多远，格。cull.wgsl 也用它。
const DETAIL: f32 = 112.0;

// 离相机最近的一点还在细节范围里吗（mn、mx 相对相机）。
fn detailed(mn: vec3<f32>, mx: vec3<f32>) -> bool {
    let d = max(max(mn, -mx), vec3(0.0));
    return dot(d, d) < DETAIL * DETAIL;
}

// 风：一阵一阵的大风 + 小抖动。p = 世界坐标，wind = (秒, 强度)。返回 1 格高处偏多少。
fn wave(p: vec2<f32>, wind: vec4<f32>) -> vec2<f32> {
    let t = wind.x;
    let g = 0.5 + 0.5 * sin(dot(p, vec2(0.11, 0.07)) - t * 1.1 + sin(p.y * 0.05 + t * 0.3) * 1.5);
    let f = sin(dot(p, vec2(0.9, 0.7)) + t * 3.1) * 0.5 + sin(dot(p, vec2(-0.6, 1.1)) + t * 4.3) * 0.3;
    return vec2(0.8, 0.6) * (g * g * 0.16 + 0.02 + f * 0.035 * (0.5 + g)) * wind.y;
}

// kind：1 矮的、下半截 2 上半截 3 树叶片。at = 格内坐标，p = 世界坐标，rel = 相对相机，tread = 踩倒（往哪边 xy，多狠 z）。
fn sway(kind: u32, at: vec3<f32>, p: vec2<f32>, rel: vec3<f32>, wind: vec4<f32>, tread: vec3<f32>) -> vec3<f32> {
    let fade = 1.0 - smoothstep(DETAIL * 0.7, DETAIL * 0.93, length(rel));
    let w = wave(p, wind);
    if kind == 3u {
        return mix(vec3(0.5), at, fade) + vec3(w.x, -0.4 * (w.x + w.y), w.y) * 0.45;
    }
    let base = select(0.0, 1.0, kind == 2u);
    let h = max(at.y + base, 0.0) * fade;
    let up = h * (1.0 - 0.72 * tread.z);
    let side = (w * (1.0 - tread.z) + tread.xy * tread.z * 0.6) * h;
    return vec3(at.x + side.x, up - base, at.z + side.y);
}

// 树叶片的毛边：uv 以中心为 0，格为单位，边缘按像素参差不齐。
fn ragged(uv: vec2<f32>) -> bool {
    let q = floor(uv * 16.0) + 0.5;
    let h = fract(sin(dot(q, vec2(12.9898, 78.233))) * 43758.547);
    return length(q) > 13.6 - h * 4.2;
}
