//!foliage
// GPU 剔除，两遍：
//   第一遍：上一帧可见 + 在视锥内 → 直接出绘制命令。
//   （画完第一遍后用它的深度建 Hi-Z）
//   第二遍：所有在视锥内的区段测 Hi-Z；可见的记为可见，第一遍没画过的补出绘制命令。
// 每个区段按 6 个朝向 + “一直画”“近处细节”“远处替身”三个桶分开出命令，背对相机的朝向不画，后两个二选一。
// 绘制命令每遍分 LISTS 份：前几份是不挖洞、不用裁圈的实心面，按远近分开，从近到远画，挡住的像素不用算；
// 最后一份是要逐像素挖洞的（斜面、镂空、细节）和跨在两级交界上的区段。
// 选了光影包时（标志 bit2）远景的区段全在第一遍的 FAR 那份里，它们赶在近处前面画，不做遮挡剔除。
// counters: [0..LISTS)=第一遍各份命令数 [LISTS..2×LISTS)=第二遍 [10]=第一遍面数 [11]=第二遍面数 [12]=视锥内区段 [13]=被遮挡区段

struct Frame {
    view_proj: mat4x4<f32>,
    cull_view_proj: mat4x4<f32>,
    planes: array<vec4<f32>, 6>,
    cam_block: vec4<i32>,
    cam_frac: vec4<f32>,
    cull_block: vec4<i32>,
    cull_frac: vec4<f32>,
    // x,y = Hi-Z 第 0 级尺寸，z = 级数
    hiz_size: vec4<f32>,
    // x = 槽位上限，y = 每份最多绘制数，z = 标志（bit0 遮挡剔除，bit1 有的地方该画的那级还没到，bit2 画面是上下颠倒的）
    params: vec4<u32>,
    // rgb = 天空颜色
    sky: vec4<f32>,
    // 每一级负责的外半径（格），radii[L/4][L%4]；params.w = 最高级
    radii: array<vec4<f32>, 2>,
    cracks: array<vec4<i32>, 8>,
    climate: vec4<i32>,
    // z = 这一帧物体变换从第几个起（位模式）
    wind: vec4<f32>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(2) var<storage, read> metas: array<u32>;
@group(0) @binding(3) var<storage, read_write> draws: array<u32>;
@group(0) @binding(4) var<storage, read_write> counters: array<atomic<u32>>;
@group(0) @binding(5) var<storage, read_write> visible: array<u32>;
@group(0) @binding(6) var hiz: texture_2d<f32>;

const LISTS: u32 = 5u;
const FAR: u32 = 3u;

// 物体（船）的变换，见 terrain.wgsl 的 Body。区段元数据第 14 字 = 物体编号 + 1。
struct Body {
    r0: vec4<f32>,
    r1: vec4<f32>,
    r2: vec4<f32>,
    dry_lo: vec4<i32>,
    dry_dim: vec4<u32>,
    dry_s: vec4<f32>,
}
@group(0) @binding(19) var<storage, read> bodies: array<Body>;

fn body_of(slot: u32) -> u32 {
    return metas[slot * 16u + 14u];
}

// 船的区段在世界里的包围盒（相对剔除用的相机）：区段中心转过去 ± |R|·8。
fn body_box(slot: u32) -> array<vec3<f32>, 2> {
    let b = bodies[bitcast<u32>(frame.wind.z) + body_of(slot) - 1u];
    let m = slot * 16u;
    let c = vec3<f32>(vec3<i32>(i32(metas[m]), i32(metas[m + 1u]), i32(metas[m + 2u]))) + 8.0;
    let mid = vec3(dot(b.r0.xyz, c) + b.r0.w, dot(b.r1.xyz, c) + b.r1.w, dot(b.r2.xyz, c) + b.r2.w)
        + vec3<f32>(frame.cam_block.xyz - frame.cull_block.xyz) + frame.cam_frac.xyz - frame.cull_frac.xyz;
    let e = vec3(dot(abs(b.r0.xyz), vec3(8.0)), dot(abs(b.r1.xyz), vec3(8.0)), dot(abs(b.r2.xyz), vec3(8.0)));
    return array(mid - e, mid + e);
}

// 船的区段：相机在船局部坐标里，相对区段最小角的位置（按朝向剔除用）。
fn body_facing_min(slot: u32) -> vec3<f32> {
    let b = bodies[bitcast<u32>(frame.wind.z) + body_of(slot) - 1u];
    let d = -vec3(b.r0.w, b.r1.w, b.r2.w);
    let cam = d.x * b.r0.xyz + d.y * b.r1.xyz + d.z * b.r2.xyz;
    let m = slot * 16u;
    return vec3<f32>(vec3<i32>(i32(metas[m]), i32(metas[m + 1u]), i32(metas[m + 2u]))) - cam;
}

// 区段的尺寸（格）：完整方块是 16³，远景按级放大。
fn extent(slot: u32) -> vec3<f32> {
    let sc = metas[slot * 16u + 13u];
    let h = f32(16u << (sc & 0xffu));
    return vec3(h, f32(16u << ((sc >> 8u) & 0xffu)), h);
}

fn rel_min(slot: u32) -> vec3<f32> {
    let m = slot * 16u;
    let origin = vec3<i32>(i32(metas[m]), i32(metas[m + 1u]), i32(metas[m + 2u]));
    return vec3<f32>(origin - frame.cull_block.xyz) - frame.cull_frac.xyz;
}

fn total_faces(slot: u32) -> u32 {
    let m = slot * 16u + 4u;
    return metas[m] + metas[m + 1u] + metas[m + 2u] + metas[m + 3u] + metas[m + 4u] + metas[m + 5u] + metas[m + 6u] + metas[m + 7u] + metas[m + 8u];
}

fn in_frustum(mn: vec3<f32>, mx: vec3<f32>) -> bool {
    for (var i = 0; i < 5; i++) {
        let p = frame.planes[i];
        let pv = select(mn, mx, p.xyz >= vec3(0.0));
        if dot(p.xyz, pv) + p.w < 0.0 {
            return false;
        }
    }
    return true;
}

fn occluded(mn: vec3<f32>, mx: vec3<f32>) -> bool {
    var uv0 = vec2(1e9);
    var uv1 = vec2(-1e9);
    var zmax = 0.0;
    for (var i = 0u; i < 8u; i++) {
        let c = vec3(select(mn.x, mx.x, (i & 1u) != 0u), select(mn.y, mx.y, (i & 2u) != 0u), select(mn.z, mx.z, (i & 4u) != 0u));
        let clip = frame.cull_view_proj * vec4(c, 1.0);
        if clip.w < 0.05 {
            return false; // 跨过近平面，当作可见
        }
        let ndc = clip.xyz / clip.w;
        // 标志 bit2：光影包的画面第 0 行在最下面
        let down = select(-0.5, 0.5, (frame.params.z & 4u) != 0u);
        let uv = vec2(ndc.x * 0.5 + 0.5, 0.5 + ndc.y * down);
        uv0 = min(uv0, uv);
        uv1 = max(uv1, uv);
        zmax = max(zmax, ndc.z);
    }
    uv0 = clamp(uv0, vec2(0.0), vec2(1.0));
    uv1 = clamp(uv1, vec2(0.0), vec2(1.0));
    let levels = u32(frame.hiz_size.z);
    let ext = (uv1 - uv0) * frame.hiz_size.xy;
    var level = min(u32(ceil(log2(max(max(ext.x, ext.y), 1.0)))), levels - 1u);
    var p0 = vec2<i32>(0);
    var p1 = vec2<i32>(0);
    loop {
        let ls = vec2<i32>(textureDimensions(hiz, level));
        p0 = clamp(vec2<i32>(uv0 * vec2<f32>(ls)), vec2(0), ls - 1);
        p1 = clamp(vec2<i32>(uv1 * vec2<f32>(ls)), vec2(0), ls - 1);
        if (p1.x - p0.x <= 1 && p1.y - p0.y <= 1) || level + 1u >= levels {
            break;
        }
        level += 1u;
    }
    // 2x2 个格子里最远的遮挡深度（反向 Z：越小越远）。
    var far = textureLoad(hiz, p0, i32(level)).x;
    far = min(far, textureLoad(hiz, vec2(p1.x, p0.y), i32(level)).x);
    far = min(far, textureLoad(hiz, vec2(p0.x, p1.y), i32(level)).x);
    far = min(far, textureLoad(hiz, p1, i32(level)).x);
    return zmax < far - 1e-7;
}

// 光影包单独画的远景区段。
fn apart(slot: u32) -> bool {
    return (frame.params.z & 4u) != 0u && (metas[slot * 16u + 13u] >> 16u) != 0u;
}

fn radius(level: u32) -> f32 {
    return frame.radii[level / 4u][level % 4u];
}

// 区段和它那一级负责的圈：0 = 完全在外面，1 = 跨着边，2 = 完全在里面（不用逐像素裁）。
fn ring(slot: u32) -> u32 {
    if body_of(slot) != 0u {
        return 2u; // 船不按远景级数裁圈
    }
    let m = slot * 16u;
    let level = metas[m + 13u] >> 16u;
    let origin = vec3<i32>(i32(metas[m]), i32(metas[m + 1u]), i32(metas[m + 2u]));
    let mn = (vec3<f32>(origin - frame.cam_block.xyz) - frame.cam_frac.xyz).xz;
    let mx = mn + extent(slot).xz;
    let near = length(max(max(mn, -mx), vec2(0.0)));
    let far = length(max(abs(mn), abs(mx)));
    let inner = select(0.0, radius(max(level, 1u) - 1u) - 4.0 * f32(1u << level), level > 0u);
    let outer = select(radius(level), 3.0e38, level >= frame.params.w);
    if far < inner || near >= outer {
        // 可能要给没到的那级顶空：逐像素决定
        return (frame.params.z >> 1u) & 1u;
    }
    return select(1u, 2u, near >= inner + 0.5 && far < outer - 0.5);
}

fn emit(slot: u32, phase: u32, mn: vec3<f32>, mx: vec3<f32>, whole: bool) {
    let m = slot * 16u;
    // 朝向剔除按区段自己的坐标轴：船的区段用相机在船局部坐标里的位置。
    var fmn = mn;
    var fmx = mx;
    if body_of(slot) != 0u {
        fmn = body_facing_min(slot);
        fmx = fmn + 16.0;
    }
    // 某个朝向的面全部背对相机时不画：+X 面只有相机在区段最小 x 右边时才可能看到，依此类推。
    // 网格里还没带细节的（刚走近）先用替身
    let near = detailed(mn, mx) && (metas[m + 11u] > 0u || metas[m + 12u] == 0u);
    var facing = array<bool, 9>((fmn.x < 0.0), (fmx.x > 0.0), (fmn.y < 0.0), (fmx.y > 0.0), (fmn.z < 0.0), (fmx.z > 0.0), true, near, !near);
    let gap = length(max(max(mn, -mx), vec3(0.0)));
    var solid = select(LISTS - 1u, select(select(select(3u, 2u, gap < 900.0), 1u, gap < 256.0), 0u, gap < 72.0), whole);
    let packed = (frame.params.z & 4u) != 0u;
    let far = apart(slot);
    if packed && solid == FAR {
        solid = FAR - 1u;
    }
    var off = metas[m + 3u];
    var faces = 0u;
    // 紧挨着的几桶并成一条命令；实心的（0..6）和后面的不混
    var start = off;
    var run = 0u;
    for (var d = 0u; d < 9u; d++) {
        let c = metas[m + 4u + d];
        if c > 0u && facing[d] {
            if run == 0u {
                start = off;
            }
            run += c;
        }
        off += c;
        if run > 0u && (d == 5u || d == 8u || !facing[d] && c > 0u) {
            let list = phase * LISTS + select(select(LISTS - 1u, solid, d < 6u), FAR, far);
            let k = atomicAdd(&counters[list], 1u);
            if k < frame.params.y {
                let b = (list * frame.params.y + k) * 5u;
                draws[b] = run * 6u;
                draws[b + 1u] = 1u;
                draws[b + 2u] = 0u;
                draws[b + 3u] = start * 4u;
                draws[b + 4u] = slot;
            }
            faces += run;
            run = 0u;
        }
    }
    if faces > 0u {
        atomicAdd(&counters[2u * LISTS + phase], faces);
    }
}

@compute @workgroup_size(64)
fn cs_phase1(@builtin(global_invocation_id) id: vec3<u32>) {
    let slot = id.x;
    if slot >= frame.params.x || (visible[slot] == 0u && !apart(slot)) || total_faces(slot) == 0u {
        return;
    }
    var mn = rel_min(slot);
    var mx = mn + extent(slot);
    if body_of(slot) != 0u {
        let bb = body_box(slot);
        mn = bb[0];
        mx = bb[1];
    }
    let part = ring(slot);
    if part == 0u || !in_frustum(mn, mx) {
        return;
    }
    emit(slot, 0u, mn, mx, part == 2u);
}

@compute @workgroup_size(64)
fn cs_phase2(@builtin(global_invocation_id) id: vec3<u32>) {
    let slot = id.x;
    if slot >= frame.params.x {
        return;
    }
    if total_faces(slot) == 0u {
        visible[slot] = 0u;
        return;
    }
    if apart(slot) {
        visible[slot] = 1u;
        return;
    }
    var mn = rel_min(slot);
    var mx = mn + extent(slot);
    if body_of(slot) != 0u {
        let bb = body_box(slot);
        mn = bb[0];
        mx = bb[1];
    }
    let part = ring(slot);
    if part == 0u || !in_frustum(mn, mx) {
        visible[slot] = 0u;
        return;
    }
    atomicAdd(&counters[2u * LISTS + 2u], 1u);
    if (frame.params.z & 1u) != 0u && occluded(mn, mx) {
        visible[slot] = 0u;
        atomicAdd(&counters[2u * LISTS + 3u], 1u);
        return;
    }
    let was = visible[slot];
    visible[slot] = 1u;
    if was == 0u {
        emit(slot, 1u, mn, mx, part == 2u);
    }
}
