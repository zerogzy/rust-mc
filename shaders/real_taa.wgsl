//! name: 时间抗锯齿
//! kind: generic
//!
//! 自己写的。画面每帧抖动不到一个像素，和前面几帧累积：边缘变平滑，阴影、遮蔽、雾的噪点被抹掉。
//! 放在光照、天空、云、雾之后，景深和调色之前。引擎看到 taa_blend 这个参数就会抖动画面。
//!
//! param taa_blend: float = 0.92 [0, 0.98] "保留多少历史（越大越稳、越容易拖影）"
//! param clip_width: float = 1.25 [0.5, 4] "历史允许偏离的范围"
//! param sharp: float = 0.5 [0, 1] "历史采样锐度"

fn to_ycc(c: vec3<f32>) -> vec3<f32> {
    return vec3(0.25 * c.r + 0.5 * c.g + 0.25 * c.b, 0.5 * (c.r - c.b), -0.25 * c.r + 0.5 * c.g - 0.25 * c.b);
}

fn from_ycc(c: vec3<f32>) -> vec3<f32> {
    let t = c.x - c.z;
    return vec3(t + c.y, c.x + c.z, t - c.y);
}

// 压缩亮度再混合，太阳之类的极亮点不会闪。
fn squash(c: vec3<f32>) -> vec3<f32> {
    return c / (1.0 + luminance(c));
}

fn unsquash(c: vec3<f32>) -> vec3<f32> {
    return c / max(1.0 - luminance(c), 1e-3);
}

// Catmull-Rom 5 次采样（省掉四角）。
fn history(uv: vec2<f32>) -> vec3<f32> {
    let res = frame.resolution.xy;
    let px = frame.resolution.zw;
    let pos = uv * res;
    let c = floor(pos - 0.5) + 0.5;
    let f = pos - c;
    let s = P.sharp;
    let w0 = f * (-s + f * (2.0 * s - s * f));
    let w1 = 1.0 + f * f * ((s - 3.0) + (2.0 - s) * f);
    let w2 = f * (s + f * ((3.0 - 2.0 * s) + (s - 2.0) * f));
    let w3 = f * f * (-s + s * f);
    let w12 = w1 + w2;
    let t0 = (c - 1.0) * px;
    let t3 = (c + 2.0) * px;
    let t12 = (c + w2 / w12) * px;
    let a = textureSampleLevel(taa_prev, samp_clamp, vec2(t12.x, t0.y), 0.0).rgb * (w12.x * w0.y)
        + textureSampleLevel(taa_prev, samp_clamp, vec2(t0.x, t12.y), 0.0).rgb * (w0.x * w12.y)
        + textureSampleLevel(taa_prev, samp_clamp, t12, 0.0).rgb * (w12.x * w12.y)
        + textureSampleLevel(taa_prev, samp_clamp, vec2(t3.x, t12.y), 0.0).rgb * (w3.x * w12.y)
        + textureSampleLevel(taa_prev, samp_clamp, vec2(t12.x, t3.y), 0.0).rgb * (w12.x * w3.y);
    let w = w12.x * w0.y + w0.x * w12.y + w12.x * w12.y + w3.x * w12.y + w12.x * w3.y;
    return max(a / w, vec3(0.0));
}

// 8×8 一组像素连同外面一圈只读一次：xyz 颜色，w 深度；世界里的字（g_normal.a = 0.5）深度加 2。
// 字跟着人走，没有运动数据，按静止的东西去找历史会把笔画盖掉：字和紧挨着它的一圈不用历史。
var<workgroup> around: array<vec4<f32>, 100>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>, @builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>, @builtin(local_invocation_index) li: u32) {
    let org = vec2<i32>(wid.xy) * 8 - 1;
    for (var k = i32(li); k < 100; k += 64) {
        let q = clamp(org + vec2(k % 10, k / 10), vec2(0), vec2<i32>(frame.resolution.xy) - 1);
        around[k] = vec4(to_ycc(squash(max(textureLoad(hdr_in, q, 0).rgb, vec3(0.0)))), textureLoad(g_depth, q, 0) + select(0.0, 2.0, abs(textureLoad(g_normal, q, 0).a - 0.5) < 0.25));
    }
    workgroupBarrier();
    let size = vec2<i32>(frame.resolution.xy);
    let p = vec2<i32>(id.xy);
    if p.x >= size.x || p.y >= size.y {
        return;
    }
    let cur = min(max(textureLoad(hdr_in, p, 0).rgb, vec3(0.0)), vec3(6e4));
    if frame.shadow_info.z < 0.5 {
        textureStore(taa_next_w, p, vec4(cur, 1.0));
        textureStore(hdr_out, p, vec4(cur, 1.0));
        return;
    }
    // 邻域统计 + 3×3 里离相机最近的像素（物体边缘用前景的运动）。
    var m1 = vec3(0.0);
    var m2 = vec3(0.0);
    var best = p;
    var best_d = -1.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let s = around[(i32(lid.y) + 1 + y) * 10 + i32(lid.x) + 1 + x];
            m1 += s.xyz;
            m2 += s.xyz * s.xyz;
            if s.w > best_d {
                best_d = s.w;
                best = p + vec2(x, y);
            }
        }
    }
    best = clamp(best, vec2(0), size - 1);
    m1 /= 9.0;
    let sd = sqrt(max(m2 / 9.0 - m1 * m1, vec3(0.0)));

    // 上一帧这个点在屏幕哪里。
    let uv = pixel_uv(id.xy);
    var prev_uv = uv;
    if best_d < 0.9 {
        let buv = (vec2<f32>(best) + 0.5) * frame.resolution.zw;
        var rel = view_dir(buv) * 1e5;
        if best_d > 0.0 {
            rel = surface_pos(best, buv, best_d);
        }
        let c = frame.prev_view_proj * vec4(rel, 1.0);
        if c.w <= 0.0 {
            prev_uv = vec2(-1.0);
        } else {
            let q = vec2(c.x / c.w * 0.5 + 0.5, 0.5 - c.y / c.w * 0.5);
            prev_uv = uv + q - (buv - frame.jitter.xy);
        }
    }
    var out = cur;
    if best_d < 2.0 && all(prev_uv >= vec2(0.0)) && all(prev_uv <= vec2(1.0)) {
        var h = to_ycc(squash(history(prev_uv)));
        // 历史颜色朝邻域均值方向夹进方差盒。
        let e = sd * P.clip_width + 1e-5;
        let v = h - m1;
        let k = max(abs(v.x) / e.x, max(abs(v.y) / e.y, abs(v.z) / e.z));
        if k > 1.0 {
            h = m1 + v / k;
        }
        out = unsquash(max(mix(squash(cur), from_ycc(h), P.taa_blend), vec3(0.0)));
    }
    textureStore(taa_next_w, p, vec4(out, 1.0));
    textureStore(hdr_out, p, vec4(out, 1.0));
}
