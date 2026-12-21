//! name: 原版云
//! kind: clouds
//!
//! 照原版 26.3 CloudRenderer + clouds.vsh/fsh 写：clouds.png 每个像素一格（12×12 格宽、4 格厚），alpha < 10 是空。
//! 云向东每刻 0.03 格飘，Z 方向固定偏移 3.96。精致云是挤出的盒子：顶面 1.0、底面 0.7、南北 0.8、东西 0.9，
//! × 云色（主世界 #CCFFFFFF，夜里变暗）；快速云只有一个双面的平面（亮度 1.0）。
//! 原版开了深度写入，所以每个像素只看得到最近的那一个云面；alpha × (1 − 距离/云雾终点)，不混雾色。
//! 逐像素沿视线在云格里走（DDA）找最近的可见面，在 sRGB 数值上混合。
//!
//! load tex2d_2 = vanilla/clouds.png
//!
//! section: 云
//! param mode: enum = 2 [关|快速|精致] "云"
//! param height: float = 192.33 [-64, 4000] "云底高度（格，原版 192.33）"
//! param range: float = 128 [2, 2048] "云距离（区块，原版最大 128）"
//! param speed: float = 1.0 [0, 50] "飘动速度倍数"

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3(2.4)), c / 12.92, c <= vec3(0.04045));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, 12.92 * x, x <= vec3(0.0031308));
}

struct CloudGrid {
    cell0: vec2<i32>, // 相机所在的云格（贴图坐标）
    inc: vec2<f32>,   // 相机在格内的位置（0..12）
    radius: i32,
}

fn grid() -> CloudGrid {
    var g: CloudGrid;
    let tw = f32(textureDimensions(tex2d_2).x);
    let th = f32(textureDimensions(tex2d_2).y);
    let off = (frame.time.z * P.speed) % (tw * 400.0);
    var cx = frame.cam_pos.x + off * 0.030000001;
    var cz = frame.cam_pos.z + 3.96;
    cx -= floor(cx / (tw * 12.0)) * tw * 12.0;
    cz -= floor(cz / (th * 12.0)) * th * 12.0;
    let cell = vec2(floor(cx / 12.0), floor(cz / 12.0));
    g.cell0 = vec2<i32>(cell);
    g.inc = vec2(cx, cz) - cell * 12.0;
    g.radius = i32(ceil(P.range * 16.0 / 12.0));
    return g;
}

// 相对格 r 有没有云（含原版的范围限制：x²+z² ≤ r²，|z| ≤ r）。
fn filled(g: CloudGrid, r: vec2<i32>) -> bool {
    if r.x * r.x + r.y * r.y > g.radius * g.radius || abs(r.y) > g.radius {
        return false;
    }
    let dims = vec2<i32>(textureDimensions(tex2d_2));
    let ix = ((g.cell0.x + r.x) % dims.x + dims.x) % dims.x;
    let iz = ((g.cell0.y + r.y) % dims.y + dims.y) % dims.y;
    return textureLoad(tex2d_2, vec2(ix, iz), 0).a * 255.0 >= 9.5;
}

// 返回 (亮度, 距离)；没打到距离 < 0。
fn trace(d: vec3<f32>, tmax: f32) -> vec2<f32> {
    let g = grid();
    let yb = P.height - frame.cam_pos.y;
    // 云格坐标系：原点 = 相机，格边界在 12 的整数倍（先把相机在格内的位置加上）。
    let o = vec2(g.inc.x, g.inc.y);
    let dxz = d.xz;
    if P.mode == 1 {
        // 快速云：y = 云底的平面，两面可见。
        if abs(d.y) < 1e-6 {
            return vec2(0.0, -1.0);
        }
        let t = yb / d.y;
        if t <= 0.0 || t >= tmax {
            return vec2(0.0, -1.0);
        }
        let q = o + dxz * t;
        let r = vec2<i32>(floor(q / 12.0));
        if filled(g, r) {
            return vec2(1.0, t);
        }
        return vec2(0.0, -1.0);
    }
    // 精致云：厚 4 格的板。
    var t0 = 0.0;
    var t1 = tmax;
    if abs(d.y) < 1e-6 {
        if yb > 0.0 || yb + 4.0 < 0.0 {
            return vec2(0.0, -1.0);
        }
    } else {
        let ta = yb / d.y;
        let tb = (yb + 4.0) / d.y;
        t0 = max(min(ta, tb), 0.0);
        t1 = min(max(ta, tb), tmax);
    }
    if t0 >= t1 {
        return vec2(0.0, -1.0);
    }
    let inside_slab = yb <= 0.0 && yb + 4.0 >= 0.0;
    let p0 = o + dxz * t0;
    var cell = vec2<i32>(floor(p0 / 12.0));
    var cur = filled(g, cell);
    if cur {
        if !inside_slab {
            // 从顶面 / 底面进来。
            return vec2(select(0.7, 1.0, d.y < 0.0), t0);
        }
        // 相机就在一个云格里：看到的是这一格的内侧面（离开这一格的那个面）。
        let lo = vec2<f32>(cell) * 12.0;
        var te = t1;
        var shade = select(0.7, 1.0, d.y > 0.0); // 先当成从顶/底面出去
        var face_y = true;
        if abs(d.x) > 1e-7 {
            let tx = (select(lo.x, lo.x + 12.0, d.x > 0.0) - o.x) / d.x;
            if tx < te {
                te = tx;
                shade = 0.9;
                face_y = false;
            }
        }
        if abs(d.z) > 1e-7 {
            let tz = (select(lo.y, lo.y + 12.0, d.z > 0.0) - o.y) / d.z;
            if tz < te {
                te = tz;
                shade = 0.8;
                face_y = false;
            }
        }
        if te >= tmax || (face_y && te >= t1 && t1 >= tmax) {
            return vec2(0.0, -1.0);
        }
        return vec2(shade, te);
    }
    // 在板里沿 xz 走格子。
    let step = vec2<i32>(sign(dxz));
    let inv = vec2(select(1e30, 1.0 / abs(dxz.x), abs(dxz.x) > 1e-9), select(1e30, 1.0 / abs(dxz.y), abs(dxz.y) > 1e-9));
    let nb = vec2<f32>(cell + max(step, vec2(0))) * 12.0;
    var tnext = vec2(t0 + (nb.x - p0.x) * select(-1.0, 1.0, dxz.x > 0.0) * inv.x, t0 + (nb.y - p0.y) * select(-1.0, 1.0, dxz.y > 0.0) * inv.y);
    if step.x == 0 {
        tnext.x = 1e30;
    }
    if step.y == 0 {
        tnext.y = 1e30;
    }
    let dt = inv * 12.0;
    for (var i = 0; i < 768; i++) {
        let t = min(tnext.x, tnext.y);
        if t >= t1 {
            break;
        }
        var shade = 0.0;
        var allowed = false;
        if tnext.x <= tnext.y {
            cell.x += step.x;
            tnext.x += dt.x;
            // +x 方向进去是从西面进；原版：西面要 x > 0，东面要 x < 0。
            allowed = select((cell.x < 0), (cell.x > 0), (step.x > 0));
            shade = 0.9;
        } else {
            cell.y += step.y;
            tnext.y += dt.y;
            // +z 方向进去是从北面进；原版：北面要 z > 0，南面要 z < 0。
            allowed = select((cell.y < 0), (cell.y > 0), (step.y > 0));
            shade = 0.8;
        }
        if abs(cell.x) > g.radius + 1 || abs(cell.y) > g.radius + 1 {
            break;
        }
        let f = filled(g, cell);
        if f && !cur && allowed {
            return vec2(shade, t);
        }
        cur = f;
    }
    return vec2(0.0, -1.0);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<u32>(frame.resolution.xy);
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    let p = vec2<i32>(id.xy);
    let src = textureLoad(hdr_in, p, 0);
    let col = frame.env[2];
    if P.mode == 0 || col.a <= 0.0 {
        textureStore(hdr_out, p, src);
        return;
    }
    let uv = pixel_uv(id.xy);
    let depth = textureLoad(g_depth, p, 0);
    var tmax = 1e30;
    if depth > 0.0 {
        tmax = length(rel_pos(uv, depth));
    }
    let d = view_dir(uv);
    let h = trace(d, tmax);
    if h.y < 0.0 {
        textureStore(hdr_out, p, src);
        return;
    }
    let cloud_end = min(P.range * 16.0, frame.env[9].w);
    let fade = 1.0 - clamp(h.y / cloud_end, 0.0, 1.0);
    let a = col.a * fade;
    let c = linear_to_srgb(src.rgb);
    let out = mix(c, col.rgb * h.x, a);
    textureStore(hdr_out, p, vec4(srgb_to_linear(clamp(out, vec3(0.0), vec3(1.0))), src.a));
}
