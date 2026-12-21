//! name: Derivative 景深
//! kind: generic
//!
//! 照抄 Derivative d24.4.14（HaringPro，保留所有权利，仅供自用，不得发布）program/Post/DoF.glsl
//! 和 Temporal.vert 里的自动对焦。差别：原版靠 TAA 平滑每帧变化的蓝噪声，这里没有 TAA，噪声改成不随时间变（不闪）。
//!
//! section: 对焦
//! param focus_mode: enum = 0 [自动对焦（屏幕中心）|手动] "对焦方式"
//! param manual_focus: float = 5.0 [0.1, 100] "手动对焦距离（格）"
//! param focusing_speed: float = 6.0 [1, 30] "对焦速度"
//! section: 镜头
//! param samples: int = 48 [8, 256] "采样数"
//! param intensity: float = 0.05 [0, 3] "强度"
//! param aperture_f: float = 2.8 [0.8, 44] "光圈（F 值）"
//! param anamorphic: float = 1.0 [0.3, 1.5] "变形宽银幕比例"
//! param chroma: bool = true "放大色差"

const TAU: f32 = 6.28318530718;
const PHI1: f32 = 1.61803398875;

fn dist_at(p: vec2<i32>) -> f32 {
    let d = textureLoad(g_depth, p, 0);
    return select(linear_depth(d), 1e5, d <= 0.0);
}

// Temporal.vert：centerDepthSmooth
@compute @workgroup_size(1)
fn focus() {
    // 调色模块上一帧说黑边在哪（0 = 没有）。读完清掉：它被关掉以后就不再算数。
    shared_data[30] = shared_data[29];
    shared_data[29] = vec4(0.0);
    let mid = vec2<i32>(frame.resolution.xy * 0.5);
    let prev = shared_data[25].x;
    // 准星被手里的东西挡住（比如吃东西）：焦点停在原处，不去对手
    if textureLoad(g_depth, mid, 0) >= 0.9 && prev > 0.0 {
        return;
    }
    let center = dist_at(mid);
    var s = center;
    if prev > 0.0 && frame.time.w > 2.0 {
        s = mix(prev, center, clamp(exp(-0.1 / (frame.misc.x * P.focusing_speed)) / (center + 0.2), 0.0, 1.0));
    }
    shared_data[25] = vec4(s, 0.0, 0.0, 0.0);
}

fn coc(p: f32, z: f32, a: f32, f: f32) -> f32 {
    return (1.0 - p / z) * a * f / (p - f);
}

fn fetch(p: vec2<i32>) -> vec3<f32> {
    let s = vec2<i32>(frame.resolution.xy) - 1;
    return textureLoad(hdr_in, clamp(p, vec2(0), s), 0).rgb;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<u32>(frame.resolution.xy);
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    let texel = vec2<i32>(id.xy);
    let uv = pixel_uv(id.xy);
    var focus_dist = shared_data[25].x;
    if P.focus_mode == 1 {
        focus_dist = P.manual_focus;
    }
    // 瞄准镜拉近时不跟着变成长焦，不然镜子里全糊
    let focal = 0.5 * 0.035 * min(frame.misc.y, 2.0);
    let aperture = focal / P.aperture_f;
    let dist = dist_at(texel);
    let aspect = frame.misc.z;
    var c = coc(focus_dist, dist, aperture, focal) * vec2(P.anamorphic, aspect);
    c *= frame.resolution.xy * P.intensity * 1e2 * TAU;
    // 第一人称手不参与景深；模糊圈不到半个像素的地方直接照抄，省掉几十次采样。
    if textureLoad(g_depth, texel, 0) >= 0.9 || max(abs(c.x), abs(c.y)) < 0.5 {
        textureStore(hdr_out, texel, vec4(fetch(texel), 1.0));
        return;
    }
    // 会被黑边盖住的地方
    let bar = shared_data[30].x;
    if bar > 0.0 && abs(uv.y - 0.5) * 2.0 > bar {
        textureStore(hdr_out, texel, vec4(fetch(texel), 1.0));
        return;
    }

    let golden = TAU / (PHI1 + 1.0);
    let rotm = mat2x2<f32>(cos(golden), -sin(golden), sin(golden), cos(golden));
    let noise = ign(vec2<f32>(id.xy), 0.0);
    var rot = vec2(cos(noise * TAU), sin(noise * TAU)) * c;
    let ca = vec2<i32>(distance(uv, vec2(0.5)) * 2.0 * c);
    let radius = max(abs(c.x), abs(c.y));
    if radius < 1.0 {
        // 偏移取整以后全是 0：几十次采样都落在同一个像素上，取一次就够
        var one = fetch(texel);
        if P.chroma != 0u && any(ca != vec2(0)) {
            one = vec3(fetch(texel + ca).r, one.g, fetch(texel - ca).b);
        }
        textureStore(hdr_out, texel, vec4(one, 1.0));
        return;
    }
    // 圈很小时里面就那么几个像素，采样数按面积减
    let n = clamp(i32(12.0 * radius * radius), min(12, max(P.samples, 1)), max(P.samples, 1));
    let r_steps = 1.0 / f32(n);
    let split = P.chroma != 0u && any(ca != vec2(0));
    var sum = vec3(0.0);
    for (var i = 0; i < n; i++) {
        let off = rot * sqrt((noise + f32(i)) * r_steps);
        let sc = texel + vec2<i32>(off);
        if split {
            sum.r += fetch(sc + ca).r;
            sum.g += fetch(sc).g;
            sum.b += fetch(sc - ca).b;
        } else {
            sum += fetch(sc);
        }
        rot = rot * rotm;
    }
    textureStore(hdr_out, texel, vec4(sum * r_steps, 1.0));
}
