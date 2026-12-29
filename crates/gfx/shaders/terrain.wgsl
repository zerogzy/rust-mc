//!foliage
//!cover
// 地形绘制：顶点在着色器里从面缓冲现算（每个面 8 字节）。
// vertex_index = 面序号 * 4 + 角；instance_index = 区段槽位。
// 整格方块的面自带位置和大小；其他形状（word0 的 bit 23）存的是四边形编号，形状在 quads 表里。格式见 world/src/mesh.rs。
// fs_main 写 G-buffer；fs_glass 给半透明方块用，写另一套 G-buffer（见 gfx/src/glass.rs）。
// 远景区段按级放大；每一级只画自己负责的那一圈（逐像素按水平距离裁剪）。
// 相邻两级在交界处重叠一小段（粗的那级往里多画 4 个格子），粗的那级深度往后推一点，
// 重叠处细的优先；细的没盖住的缝（粗的地面比细的高时视线会从缝里看到天空）由粗的那级填上。

struct Frame {
    view_proj: mat4x4<f32>,
    cull_view_proj: mat4x4<f32>,
    planes: array<vec4<f32>, 6>,
    // w = 世界最低的方块高度
    cam_block: vec4<i32>,
    cam_frac: vec4<f32>,
    cull_block: vec4<i32>,
    cull_frac: vec4<f32>,
    hiz_size: vec4<f32>,
    // x = 槽位上限，y = 每遍最多绘制数，z = 标志（bit1 有的地方该画的那级还没到），w = 最高级
    params: vec4<u32>,
    sky: vec4<f32>,
    // 每一级负责的外半径（格），radii[L/4][L%4]
    radii: array<vec4<f32>, 2>,
    // 正在挖的方块（世界坐标）和裂纹贴图层；排在前面，w < 0 = 后面没有了
    cracks: array<vec4<i32>, 8>,
    // 气候颜色图左上角的方块坐标 x z，z = 有没有图；w = 太阳光走阴影贴图（水要自己吸光）
    climate: vec4<i32>,
    // 秒、风力
    wind: vec4<f32>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<storage, read> faces: array<vec2<u32>>;
@group(0) @binding(2) var<storage, read> metas: array<u32>;

// 材质（整格方块的一个面）。flags：bit0 底图上色 bit1 叠加层上色 bit2 顶/底面随机转 90° bit3 随机镜像 / 顶底面转 180°
// bit4-5 固定转几个 90° bit6 镜像 bit7 不做 AO bit8 镂空 bit12-15 自发光 bit16-17 颜色跟着气候变（1 草 2 树叶 3 水） bit18 远处的水面 bit19 树叶（洞里填深色，不挖）
struct Material {
    base: u32,      // 底图层，0xffffffff = 没有贴图，用纯色
    overlay: u32,   // 叠加层，0xffffffff = 没有
    flags: u32,
    _pad: u32,
    tint: vec4<f32>,
}
// 四边形。flags：bit0-2 朝向 bit3 不做 AO bit4 按实体打光 bit5 镂空 bit6 半透明 bit8 贴着格子边 bit12-15 自发光
// bit16-18 明暗用的朝向（7 = 真实法线） bit20-21 颜色跟着气候变 bit22-23 随风动（见 foliage.inc）。layer 最高位 = 在 64×64 的大图数组里。tint：sRGB 0xBBGGRR。
struct Quad {
    pos: array<f32, 12>,
    uv: array<f32, 8>,
    layer: u32,
    flags: u32,
    tint: u32,
    _pad: u32,
}
// 水和岩浆的面（word0 的 bit 31），格式见 world/src/mesh.rs。
const FLUID: u32 = 0x80000000u;
const WIDE: u32 = 0x1000000u;
// 平原的水色 0x3F76E4（线性）。
const WATER_TINT: vec3<f32> = vec3(0.0497, 0.1812, 0.7758);
// 贴图层：裂纹 0..9 之后依次是 静水、流水的四块（32×32 切成 2×2）、隔玻璃的水、静岩浆、流岩浆的四块。
const WATER_STILL: u32 = 10u;
const WATER_OVERLAY: u32 = 15u;
const LAVA_STILL: u32 = 16u;
// 流体面是第几种模组流体（从 1 数；0 = 水或岩浆）：材质表第 N − 1 项是它的静止层（base）、隔玻璃层（overlay）、
// 流动第一层（flags，bit 30 = 只有一层、不分四块）和颜色，见 world/src/visual.rs 的 FluidLook。
fn mod_fluid(w0: u32) -> u32 {
    return ((w0 >> 16u) & 15u) | ((w0 >> 21u) & 0xf0u);
}
const MODEL: u32 = 0x800000u;
const BIG: u32 = 0x80000000u;
@group(0) @binding(7) var<storage, read> materials: array<Material>;
@group(0) @binding(8) var tex: texture_2d_array<f32>;
@group(0) @binding(9) var samp: sampler;
// 光照 3D 贴图（相机周围 16×16 列，环形存放）和槽位归属，见 gfx/src/lightvol.rs。
@group(0) @binding(10) var light_vol: texture_3d<u32>;
@group(0) @binding(11) var<storage, read> light_owner: array<vec4<i32>>;

@group(0) @binding(12) var<storage, read> quads: array<Quad>;
@group(0) @binding(13) var big: texture_2d_array<f32>;
// 不透明物体的深度（只有 fs_glass 用）。
@group(0) @binding(14) var solid_depth: texture_depth_2d;
// 气候颜色图：512×512 个点，每点 128 格，三个数（草、树叶、水），sRGB 0xBBGGRR。
@group(0) @binding(15) var<storage, read> climate: array<u32>;
// 草被踩成什么样：128×128 个点，每点半格，环形存放；低 8 位 x、次 8 位 z（有符号，往哪边倒），再 8 位多狠。
@group(0) @binding(16) var<storage, read> tread: array<u32>;

// 哪一级的哪块能画，见 cover.inc。
@group(0) @binding(17) var<storage, read> cover: array<u32>;
// 方块贴图第二、三、四张：一张贴图数组最多 2048 层，层号每过 2048 换下一张
@group(0) @binding(18) var tex2: texture_2d_array<f32>;
@group(0) @binding(23) var tex3: texture_2d_array<f32>;
@group(0) @binding(24) var tex4: texture_2d_array<f32>;

// ---- 物体（船），见 gfx/src/terrain.rs 的 BodyDraw ----
// 区段元数据第 14 字 = 物体编号 + 1（0 = 地形），第 15 字 = 船舱光照页 + 1。
// 每帧的变换：rel = (r0·p, r1·p, r2·p) + (r0.w, r1.w, r2.w)，p 是船的局部坐标，rel 相对相机。
struct Body {
    r0: vec4<f32>,
    r1: vec4<f32>,
    r2: vec4<f32>,
    // 干格子表：最小角（局部格），w = 在 dry 里的起点 + 1（0 = 没有）
    dry_lo: vec4<i32>,
    dry_dim: vec4<u32>,
    // x = base，y = scale（溢出高度 S = base + code × scale），z = 现在的水面（局部高度）
    dry_s: vec4<f32>,
}
@group(0) @binding(19) var<storage, read> bodies: array<Body>;
// 船舱光照页：每页 20³ 格（区段外扩 2 格），两格一个 u32，格式同 light_raw。
@group(0) @binding(20) var<storage, read> pages: array<u32>;
// 船灯和干格子的查找网格（每帧一份，起点 = frame.wind.w 的位模式）：
// [0..3] 网格最小角（16³ 格），[4 + 2i] 第 i 格的条目起点，[5 + 2i] 灯数 | 船数 << 16；之后是条目（先灯后船），再之后是灯（x y z 亮度）。
@group(0) @binding(21) var<storage, read> dyn_grid: array<u32>;
// 干格子表：每格一个字节，0 = 不会干，255 = 封死，其余 = 溢出高度的编码。
@group(0) @binding(22) var<storage, read> dry: array<u32>;

const DYN_CELLS: u32 = 16384u;
const DYN_ENTRIES: u32 = 65536u;

// 正在算的面属于哪个物体（编号 + 1）、哪一页光照、区段原点（光照查页用）。
var<private> g_body: u32 = 0u;
var<private> g_page: u32 = 0u;
var<private> g_origin: vec3<i32> = vec3<i32>(0);

fn body_at(k: u32) -> Body {
    return bodies[bitcast<u32>(frame.wind.z) + k];
}
fn body_apply(b: Body, p: vec3<f32>) -> vec3<f32> {
    return vec3(dot(b.r0.xyz, p) + b.r0.w, dot(b.r1.xyz, p) + b.r1.w, dot(b.r2.xyz, p) + b.r2.w);
}
fn body_rot(b: Body, n: vec3<f32>) -> vec3<f32> {
    return vec3(dot(b.r0.xyz, n), dot(b.r1.xyz, n), dot(b.r2.xyz, n));
}
// 相对相机的点 → 船的局部坐标。
fn body_local(b: Body, rel: vec3<f32>) -> vec3<f32> {
    let d = rel - vec3(b.r0.w, b.r1.w, b.r2.w);
    return d.x * b.r0.xyz + d.y * b.r1.xyz + d.z * b.r2.xyz;
}

// 查找网格里方块 p 所在的那一格：(条目起点, 灯数, 船数)；不在网格里返回灯数、船数都是 0。
fn dyn_cell(p: vec3<i32>) -> vec3<u32> {
    let base = bitcast<u32>(frame.wind.w);
    let org = vec3<i32>(i32(dyn_grid[base]), i32(dyn_grid[base + 1u]), i32(dyn_grid[base + 2u]));
    let l = (p >> vec3(4u)) - org;
    if any(l < vec3(0)) || any(l >= vec3(32, 16, 32)) {
        return vec3(0u);
    }
    let i = u32((l.y * 32 + l.z) * 32 + l.x);
    let n = dyn_grid[base + 5u + i * 2u];
    return vec3(dyn_grid[base + 4u + i * 2u], n & 0xffffu, n >> 16u);
}

// 船灯照到世界方块 p 的亮度（原版方块光：亮度 − 曼哈顿距离，不算遮挡），0..1。
fn point_light(p: vec3<i32>) -> f32 {
    let c = dyn_cell(p);
    if c.y == 0u {
        return 0.0;
    }
    let base = bitcast<u32>(frame.wind.w);
    let eb = base + 4u + DYN_CELLS * 2u;
    let lb = eb + DYN_ENTRIES;
    var best = 0;
    for (var i = 0u; i < min(c.y, 64u); i++) {
        let j = dyn_grid[eb + c.x + i];
        let q = vec3<i32>(i32(dyn_grid[lb + j * 4u]), i32(dyn_grid[lb + j * 4u + 1u]), i32(dyn_grid[lb + j * 4u + 2u]));
        let d = abs(p - q);
        best = max(best, i32(dyn_grid[lb + j * 4u + 3u]) - d.x - d.y - d.z);
    }
    return f32(clamp(best, 0, 15)) / 15.0;
}

// 相对相机的点 rel 是不是在某艘船的干格子里（船舱里不画世界的水）。
fn in_dry(rel: vec3<f32>) -> bool {
    let p = frame.cam_block.xyz + vec3<i32>(floor(frame.cam_frac.xyz + rel));
    let c = dyn_cell(p);
    if c.z == 0u {
        return false;
    }
    let eb = bitcast<u32>(frame.wind.w) + 4u + DYN_CELLS * 2u;
    for (var i = 0u; i < min(c.z, 16u); i++) {
        let b = body_at(dyn_grid[eb + c.x + c.y + i]);
        if b.dry_lo.w == 0 {
            continue;
        }
        let q = vec3<i32>(floor(body_local(b, rel))) - b.dry_lo.xyz;
        let dim = vec3<i32>(b.dry_dim.xyz);
        if any(q < vec3(0)) || any(q >= dim) {
            continue;
        }
        let k = u32((q.y * dim.z + q.z) * dim.x + q.x);
        let code = (dry[u32(b.dry_lo.w - 1) + (k >> 2u)] >> ((k & 3u) * 8u)) & 255u;
        if code == 255u || (code > 0u && b.dry_s.z < b.dry_s.x + f32(code) * b.dry_s.y) {
            return true;
        }
    }
    return false;
}

fn top_level() -> u32 {
    return frame.params.w;
}
fn gaps() -> bool {
    return (frame.params.z & 2u) != 0u;
}

fn trodden(p: vec2<f32>, rel: vec3<f32>) -> vec3<f32> {
    if abs(rel.x) > 31.0 || abs(rel.z) > 31.0 || abs(rel.y) > 12.0 {
        return vec3(0.0);
    }
    let c = vec2<i32>(floor(p * 2.0)) & vec2(127);
    let v = tread[c.y * 128 + c.x];
    let b = vec2(extractBits(i32(v), 0u, 8u), extractBits(i32(v), 8u, 8u));
    return vec3(vec2<f32>(b) / 127.0, f32((v >> 16u) & 255u) / 255.0);
}

// 某个方块格子的原始光照：bit 0..4 方块光，bit 4..8 天空光，bit 8 AO 暗格，bit 9 不透光。
fn light_raw(b: vec3<i32>) -> u32 {
    if g_body != 0u {
        // 船的面：查这艘船这个区段的光照页（没有页的远处船当露天）。
        if g_page == 0u {
            return 240u;
        }
        let l = b - (g_origin - vec3(2));
        if any(l < vec3(0)) || any(l >= vec3(20)) {
            return 240u;
        }
        let k = u32((l.y * 20 + l.z) * 20 + l.x);
        return (pages[(g_page - 1u) * 4000u + (k >> 1u)] >> ((k & 1u) * 16u)) & 0xffffu;
    }
    // 世界底下是虚空：没有方块，光和最低一层那一格一样（同 world::light::ColumnLight::get）
    let below = b.y < frame.cam_block.w;
    let y = max(b.y, frame.cam_block.w);
    let c = vec2(b.x >> 4u, b.z >> 4u);
    let s = vec2(c.x & 15, c.y & 15);
    let o = light_owner[s.y * 16 + s.x];
    if any(o.xy != c) || y < o.z || y >= o.z + 256 {
        return 240u; // 不在窗口里：当露天
    }
    let v = textureLoad(light_vol, vec3(b.x & 255, y & 255, b.z & 255), 0).r;
    return select(v, v & 255u, below);
}


// 这一格有没有光照数据。
fn lit(b: vec3<i32>) -> bool {
    if g_body != 0u {
        return true;
    }
    let c = vec2(b.x >> 4u, b.z >> 4u);
    let o = light_owner[(c.y & 15) * 16 + (c.x & 15)];
    return all(o.xy == c) && b.y >= o.z && b.y < o.z + 256;
}

// ---- 原版平滑光照 ----
// 打包成原版 lightCoords 的形式：方块光 << 4 | 天空光 << 20（0..240 的“平滑值”）。
fn coords(raw: u32) -> u32 {
    return ((raw & 15u) << 4u) | (((raw >> 4u) & 15u) << 20u);
}
fn dense(raw: u32) -> bool {
    return (raw & 512u) != 0u;
}
fn shade_of(raw: u32) -> f32 {
    return select(1.0, 0.2, (raw & 256u) != 0u);
}
// LightCoordsUtil.smoothBlend
fn smooth_blend(n1i: u32, n2i: u32, n3i: u32, c: u32) -> u32 {
    var n1 = n1i;
    var n2 = n2i;
    var n3 = n3i;
    let sky_c = (c >> 20u) & 0xffffu;
    let blk_c = (c >> 4u) & 0xfffu;
    if sky_c > 2u || blk_c > 2u {
        if n1 == 0u { n1 = c; } else if ((n1 >> 20u) & 0xffffu) == 0u { n1 |= c & 0xff0000u; }
        if n2 == 0u { n2 = c; } else if ((n2 >> 20u) & 0xffffu) == 0u { n2 |= c & 0xff0000u; }
        if n3 == 0u { n3 = c; } else if ((n3 >> 20u) & 0xffffu) == 0u { n3 |= c & 0xff0000u; }
    }
    return ((n1 + n2 + n3 + c) >> 2u) & 0xff00ffu;
}

// AdjacencyInfo 的 4 个侧向（0/1 相对，2/3 相对）。dir：0 东 1 西 2 上 3 下 4 南 5 北。
fn side_dirs(dir: u32) -> array<vec3<i32>, 4> {
    let D = vec3(0, -1, 0);
    let U = vec3(0, 1, 0);
    let N = vec3(0, 0, -1);
    let S = vec3(0, 0, 1);
    let W = vec3(-1, 0, 0);
    let E = vec3(1, 0, 0);
    switch dir {
        case 0u: { return array(D, U, N, S); }
        case 1u: { return array(U, D, N, S); }
        case 2u: { return array(E, W, N, S); }
        case 3u: { return array(W, E, N, S); }
        case 4u: { return array(W, E, D, U); }
        default: { return array(U, D, E, W); }
    }
}

fn dir_vec(dir: u32) -> vec3<i32> {
    switch dir {
        case 0u: { return vec3(1, 0, 0); }
        case 1u: { return vec3(-1, 0, 0); }
        case 2u: { return vec3(0, 1, 0); }
        case 3u: { return vec3(0, -1, 0); }
        case 4u: { return vec3(0, 0, 1); }
        default: { return vec3(0, 0, -1); }
    }
}

// 不做 AO 的面（原版 prepareQuadFlat）：整个面用一格的光。
fn flat_light(block: vec3<i32>, dir: u32, cubic: bool) -> vec3<f32> {
    let r = light_raw(select(block, block + dir_vec(dir), cubic));
    return vec3(f32((r >> 4u) & 15u) / 15.0, f32(r & 15u) / 15.0, 1.0);
}

// 同 light_raw；inside = 已经知道这一格所在的列、高度都在窗口里，不用再查。
fn light_near(b: vec3<i32>, inside: bool) -> u32 {
    if inside {
        return textureLoad(light_vol, b & vec3(255), 0).r;
    }
    return light_raw(b);
}

// 面上一个角的 (天空光, 方块光, AO)：两侧、对角、自己四格平均。两侧都不透光时原版退化成 0 号侧邻（四个角都是，照抄）。
fn corner_light(at: vec3<i32>, inside: bool, both: bool, ra: u32, rb: u32, r0: u32, center: u32, shc: f32) -> vec3<f32> {
    var rc = r0;
    if !both {
        rc = light_near(at, inside);
    }
    let m = smooth_blend(coords(rb), coords(ra), coords(rc), center);
    return vec3(f32((m >> 16u) & 0xffu) / 240.0, f32(m & 0xffu) / 240.0, (shade_of(ra) + shade_of(rb) + shade_of(rc) + shc) * 0.25);
}

// 返回 (天空光 0..1, 方块光 0..1, AO)；fp = 点在方块格内的位置 [0,1]³；cubic = 面贴着格子边（光照取隔壁那一层）。
fn smooth_light(block: vec3<i32>, dir: u32, cubic: bool, fp: vec3<f32>) -> vec3<f32> {
    let d = dir_vec(dir);
    let cs = side_dirs(dir);
    let base = select(block, block + d, cubic);
    // 要看的都在 base 周围一格以内；这一圈全在同一列里的话只查一次（绝大多数）
    let in_col = base.xz & vec2(15);
    let c = base.xz >> vec2(4u);
    let o = light_owner[(c.y & 15) * 16 + (c.x & 15)];
    let inside = g_body == 0u && all(in_col > vec2(0)) && all(in_col < vec2(15)) && all(o.xy == c) && base.y > max(o.z, frame.cam_block.w) && base.y < o.z + 255;
    let c0 = cs[0];
    let c1 = cs[1];
    let c2 = cs[2];
    let c3 = cs[3];
    let r0 = light_near(base + c0, inside);
    let r1 = light_near(base + c1, inside);
    let r2 = light_near(base + c2, inside);
    let r3 = light_near(base + c3, inside);
    let b0 = dense(light_near(base + c0 + d, inside));
    let b1 = dense(light_near(base + c1 + d, inside));
    let b2 = dense(light_near(base + c2 + d, inside));
    let b3 = dense(light_near(base + c3 + d, inside));
    let rc = light_near(base, inside);
    let shc = shade_of(rc);
    // 缩在格子里面的面：外面那格不是实心的，就用外面那格的光。
    var rm = rc;
    if !cubic {
        let ro = light_near(block + d, inside);
        if (ro & 768u) != 768u {
            rm = ro;
        }
    }
    let center = coords(rm);
    let l02 = corner_light(base + c0 + c2, inside, b0 && b2, r0, r2, r0, center, shc);
    let l03 = corner_light(base + c0 + c3, inside, b0 && b3, r0, r3, r0, center, shc);
    let l12 = corner_light(base + c1 + c2, inside, b1 && b2, r1, r2, r0, center, shc);
    let l13 = corner_light(base + c1 + c3, inside, b1 && b3, r1, r3, r0, center, shc);
    // 点朝 0 号侧向、2 号侧向的比例。
    let f0 = vec3<f32>(c0);
    let f2 = vec3<f32>(c2);
    let wa = dot(f0, fp) + max(0.0, -(f0.x + f0.y + f0.z));
    let wb = dot(f2, fp) + max(0.0, -(f2.x + f2.y + f2.z));
    return mix(mix(l13, l03, wa), mix(l12, l02, wa), wb);
}

struct VOut {
    @builtin(position) pos: vec4<f32>,
    // 面的两个字，级
    @location(0) @interpolate(flat) info: vec4<u32>,
    // 区段内坐标（格）
    @location(1) local: vec3<f32>,
    // 相对相机的位置
    @location(2) rel: vec3<f32>,
    @location(3) @interpolate(flat) origin: vec4<i32>,
    // 四边形自己的贴图坐标（整格方块在片元里按位置算）
    @location(4) uv: vec2<f32>,
    @location(5) @interpolate(flat) nrm: vec3<f32>,
    // 上色用的颜色（线性）
    @location(6) tint: vec3<f32>,
    // 世界里的法线（船的面转过；nrm 是区段里的法线）
    @location(7) @interpolate(flat) wnrm: vec3<f32>,
}

fn unpack_rgb(c: u32) -> vec3<f32> {
    return vec3(f32(c & 255u), f32((c >> 8u) & 255u), f32((c >> 16u) & 255u)) / 255.0;
}

// 方块坐标 b 处某一种（1 草 2 树叶 3 水）的颜色；没有图就用 plain（线性）。
fn climate_tint(kind: u32, b: vec2<i32>, plain: vec3<f32>) -> vec3<f32> {
    if kind == 0u || frame.climate.z == 0 {
        return plain;
    }
    let p = clamp((vec2<f32>(b - frame.climate.xy)) / f32(frame.climate.z) - 0.5, vec2(0.0), vec2(510.99));
    let i = vec2<u32>(p);
    let f = p - floor(p);
    let k = (i.y * 512u + i.x) * 3u + kind - 1u;
    let a = mix(unpack_rgb(climate[k]), unpack_rgb(climate[k + 3u]), f.x);
    let c = mix(unpack_rgb(climate[k + 1536u]), unpack_rgb(climate[k + 1539u]), f.x);
    return to_linear(mix(a, c, f.y));
}

// 草、花的随机偏移（world/src/mesh.rs 里打包的 4 位随机数）。
fn model_offset(w0: u32) -> vec3<f32> {
    if (w0 & 0x10000000u) == 0u {
        return vec3(0.0);
    }
    let maxv = select(0.2, 0.1, (w0 & 0x40000000u) != 0u);
    return vec3(
        (f32((w0 >> 12u) & 15u) / 15.0 - 0.5) * 0.5,
        (f32((w0 >> 24u) & 15u) / 15.0 - 1.0) * maxv,
        (f32((w0 >> 16u) & 15u) / 15.0 - 0.5) * 0.5,
    );
}

struct FluidCorner {
    at: vec3<f32>,
    uv: vec2<f32>,
}

// 流体面的第 c 个角（FluidRenderer.tesselate）。uv 以 16 像素为单位。
fn fluid_corner(w0: u32, w1: u32, ci: u32) -> FluidCorner {
    let c = select(ci, 3u - ci, (w0 & 0x2000u) != 0u);
    let h = vec4(f32(w1 & 63u), f32((w1 >> 6u) & 63u), f32((w1 >> 12u) & 63u), f32((w1 >> 18u) & 63u)) / 63.0 - 0.001;
    let dir = (w0 >> 20u) & 7u;
    let low = select(0.0, 0.001, (w0 & 0x8000u) != 0u);
    var o: FluidCorner;
    if (w0 & WIDE) != 0u {
        // 合成一张的静止水面
        o.at = vec3(select(0.0, f32((w1 & 15u) + 1u), c >= 2u), 8.0 / 9.0 - 0.001, select(0.0, f32(((w1 >> 4u) & 15u) + 1u), c == 1u || c == 2u));
        o.uv = o.at.xz;
        return o;
    }
    if dir == 2u {
        let x = select(0.0, 1.0, c >= 2u);
        let z = select(0.0, 1.0, c == 1u || c == 2u);
        o.at = vec3(x, h[c], z);
        let flow = w1 >> 24u;
        if flow == 0u {
            o.uv = vec2(x, z);
        } else {
            let a = f32(flow - 1u) / 254.0 * 6.2831853 - 1.5707963;
            let s = sin(a) * 0.25;
            let k = cos(a) * 0.25;
            var q = vec2(-k - s, -k + s);
            if c == 1u { q = vec2(-k + s, k + s); }
            if c == 2u { q = vec2(k + s, k - s); }
            if c == 3u { q = vec2(k - s, -k - s); }
            o.uv = (q + 0.5) * 2.0;
        }
        return o;
    }
    if dir == 3u {
        let x = select(0.0, 1.0, c == 1u || c == 2u);
        let z = select(0.0, 1.0, c >= 2u);
        o.at = vec3(x, low, z);
        o.uv = vec2(x, z);
        return o;
    }
    // 侧面：从外面看 u 向右
    let second = c == 1u || c == 2u;
    var hh: f32;
    switch dir {
        case 5u: { hh = select(h.x, h.w, second); o.at = vec3(select(0.0, 1.0, second), 0.0, 0.001); }
        case 4u: { hh = select(h.z, h.y, second); o.at = vec3(select(1.0, 0.0, second), 0.0, 0.999); }
        case 1u: { hh = select(h.y, h.x, second); o.at = vec3(0.001, 0.0, select(1.0, 0.0, second)); }
        default: { hh = select(h.w, h.z, second); o.at = vec3(0.999, 0.0, select(0.0, 1.0, second)); }
    }
    let top = c < 2u;
    o.at.y = select(low, hh, top);
    o.uv = vec2(select(0.0, 1.0, second), select(1.0, 1.0 - hh, top));
    if (w0 & 0x4000u) != 0u {
        o.uv *= 0.5;
    }
    return o;
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) slot: u32) -> VOut {
    let f = faces[vi >> 2u];
    let corner = vi & 3u;
    let w0 = f.x;
    let lp = vec3<i32>(i32(w0 & 15u), i32((w0 >> 4u) & 15u), i32((w0 >> 8u) & 15u));
    let m = slot * 16u;
    let origin = vec3<i32>(i32(metas[m]), i32(metas[m + 1u]), i32(metas[m + 2u]));
    // 船的区段：先在船的局部坐标里算（相机当原点），最后乘这艘船的变换。
    let body = metas[m + 14u];
    var cb = frame.cam_block.xyz;
    var cf = frame.cam_frac.xyz;
    if body != 0u {
        cb = vec3(0);
        cf = vec3(0.0);
    }
    var o: VOut;
    var rel: vec3<f32>;
    var level = 0u;
    if (w0 & FLUID) != 0u {
        let k = fluid_corner(w0, f.y, corner);
        rel = vec3<f32>(origin - cb + lp) - cf + k.at;
        o.local = vec3<f32>(lp) + k.at;
        o.uv = k.uv;
        o.nrm = vec3<f32>(dir_vec((w0 >> 20u) & 7u));
        let own = mod_fluid(w0);
        if own != 0u {
            o.tint = materials[own - 1u].tint.rgb;
        } else {
            o.tint = climate_tint(3u, origin.xz + vec2<i32>(o.local.xz), WATER_TINT);
        }
    } else if (w0 & MODEL) != 0u {
        let q = f.y;
        let k = corner * 3u;
        var at = vec3(quads[q].pos[k], quads[q].pos[k + 1u], quads[q].pos[k + 2u]);
        let off = model_offset(w0);
        let cell = vec3<f32>(origin - cb + lp) - cf;
        let kind = (quads[q].flags >> 22u) & 3u;
        if kind != 0u {
            let p = vec2<f32>(origin.xz + lp.xz);
            var press = vec3(0.0);
            if kind != 3u {
                press = trodden(p + 0.5 + off.xz, cell + 0.5);
            }
            at = sway(kind, at, p, cell + 0.5, frame.wind, press);
        }
        at += off;
        rel = cell + at;
        o.local = vec3<f32>(lp) + at;
        o.uv = vec2(quads[q].uv[corner * 2u], quads[q].uv[corner * 2u + 1u]);
        o.tint = climate_tint((quads[q].flags >> 20u) & 3u, origin.xz + lp.xz, to_linear(unpack_rgb(quads[q].tint)));
        let sd = (quads[q].flags >> 16u) & 7u;
        if sd < 6u {
            o.nrm = vec3<f32>(dir_vec(sd));
        } else {
            let p0 = vec3(quads[q].pos[0], quads[q].pos[1], quads[q].pos[2]);
            let p1 = vec3(quads[q].pos[3], quads[q].pos[4], quads[q].pos[5]);
            let p2 = vec3(quads[q].pos[6], quads[q].pos[7], quads[q].pos[8]);
            o.nrm = normalize(cross(p1 - p0, p2 - p0));
        }
    } else {
        let w = i32(((w0 >> 12u) & 15u) + 1u);
        let h = i32(((w0 >> 16u) & 15u) + 1u);
        let dir = (w0 >> 20u) & 7u;
        var n = vec3<i32>(0);
        var u = vec3<i32>(0);
        var v = vec3<i32>(0);
        switch dir {
            case 0u: { n = vec3(1, 0, 0); u = vec3(0, 1, 0); v = vec3(0, 0, 1); }
            case 1u: { u = vec3(0, 0, 1); v = vec3(0, 1, 0); }
            case 2u: { n = vec3(0, 1, 0); u = vec3(0, 0, 1); v = vec3(1, 0, 0); }
            case 3u: { u = vec3(1, 0, 0); v = vec3(0, 0, 1); }
            case 4u: { n = vec3(0, 0, 1); u = vec3(1, 0, 0); v = vec3(0, 1, 0); }
            default: { u = vec3(0, 1, 0); v = vec3(1, 0, 0); }
        }
        let cu = select(0, w, corner == 1u || corner == 2u);
        let cv = select(0, h, corner >= 2u);
        let cell = lp + n + u * cu + v * cv;
        let sc = metas[m + 13u];
        let hs = sc & 0xffu;
        let vs = (sc >> 8u) & 0xffu;
        level = sc >> 16u;
        let p = vec3<i32>(cell.x << hs, cell.y << vs, cell.z << hs);
        rel = vec3<f32>(origin - cb + p) - cf;
        // 合并后的大面边上会漏出比一个像素还细的缝（闪白点）：每条边往外伸一丁点，越远伸得越多
        let grow = length(rel) * 0.00005;
        rel += (vec3<f32>(u) * f32(sign(cu * 2 - w)) + vec3<f32>(v) * f32(sign(cv * 2 - h))) * grow;
        o.local = vec3<f32>(p);
        o.nrm = vec3<f32>(dir_vec(dir));
        o.uv = vec2(0.0);
        o.tint = climate_tint((materials[f.y].flags >> 16u) & 3u, origin.xz + p.xz, materials[f.y].tint.rgb);
    }
    o.wnrm = o.nrm;
    if body != 0u {
        let bd = body_at(body - 1u);
        rel = body_apply(bd, rel);
        o.wnrm = body_rot(bd, o.nrm);
        level = 0u;
    }
    o.pos = frame.view_proj * vec4(rel, 1.0);
    // 第 L 级的深度往后推 L%（反向 Z：深度 = near/距离，除以 1+p 等于把距离放大 1+p 倍）。
    o.pos.z /= 1.0 + 0.01 * f32(level);
    o.info = vec4(w0, f.y, level, body);
    o.rel = rel;
    o.origin = vec4(origin, i32(metas[m + 15u]));
    return o;
}

fn radius(level: u32) -> f32 {
    return frame.radii[level / 4u][level % 4u];
}

fn hash3(p: vec3<i32>) -> u32 {
    var h = (u32(p.x) * 3129871u) ^ (u32(p.z) * 116129781u) ^ u32(p.y);
    h ^= h >> 15u;
    h *= 0x2c1b3c6du;
    h ^= h >> 12u;
    h *= 0x297a2d39u;
    h ^= h >> 15u;
    return h;
}

// 把 [0,1) 内的坐标转 r×90°。
fn rot(q: vec2<f32>, r: u32) -> vec2<f32> {
    switch r {
        case 1u: { return vec2(1.0 - q.y, q.x); }
        case 2u: { return vec2(1.0 - q.x, 1.0 - q.y); }
        case 3u: { return vec2(q.y, 1.0 - q.x); }
        default: { return q; }
    }
}

fn rot_d(g: vec2<f32>, r: u32) -> vec2<f32> {
    switch r {
        case 1u: { return vec2(-g.y, g.x); }
        case 2u: { return -g; }
        case 3u: { return vec2(g.y, -g.x); }
        default: { return g; }
    }
}


// 原版 texture_sampling.glsl 的 sampleNearest：UV 吸附到纹素中心，
// 只在纹素边界按屏幕上一个纹素的大小留一条很窄的过渡带；mip 仍按原始导数选。size = 贴图边长。
fn snap_uv(uv: vec2<f32>, size: f32, du: vec2<f32>, dv: vec2<f32>) -> vec2<f32> {
    let pixel = 1.0 / size;
    let tss = sqrt(du * du + dv * dv);
    let tc = uv / pixel;
    let center = round(tc) - 0.5;
    var off = tc - center;
    off = clamp((off - 0.5) * pixel / max(tss, vec2(1e-12)) + 0.5, vec2(0.0), vec2(1.0));
    return (center + off) * pixel;
}

fn sample_nearest(uv: vec2<f32>, layer: u32, du: vec2<f32>, dv: vec2<f32>) -> vec4<f32> {
    if layer >= 2048u {
        if layer >= 6144u {
            return textureSampleGrad(tex4, samp, snap_uv(uv, 16.0, du, dv), layer - 6144u, du, dv);
        }
        if layer >= 4096u {
            return textureSampleGrad(tex3, samp, snap_uv(uv, 16.0, du, dv), layer - 4096u, du, dv);
        }
        return textureSampleGrad(tex2, samp, snap_uv(uv, 16.0, du, dv), layer - 2048u, du, dv);
    }
    return textureSampleGrad(tex, samp, snap_uv(uv, 16.0, du, dv), layer, du, dv);
}

fn sample_any(uv: vec2<f32>, layer: u32, du: vec2<f32>, dv: vec2<f32>) -> vec4<f32> {
    if (layer & BIG) != 0u {
        return textureSampleLevel(big, samp, snap_uv(uv, 64.0, du, dv), layer & 0x7fffffffu, 0.0);
    }
    return sample_nearest(uv, layer, du, dv);
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, 12.92 * x, x <= vec3(0.0031308));
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3(0.0), vec3(1.0));
    return select(pow((x + 0.055) / 1.055, vec3(2.4)), x / 12.92, x <= vec3(0.04045));
}

struct GOut {
    @location(0) albedo: vec4<f32>,
    @location(1) normal: vec4<f32>,
    @location(2) light: vec4<f32>,
}

// 某个朝向的面的标准贴图坐标（格为单位，每格重复一次）；侧面从外面看 u 向右、v 向下。
fn face_uv(dir: u32, l: vec3<f32>) -> vec2<f32> {
    switch dir {
        case 0u: { return vec2(-l.z, -l.y); }
        case 1u: { return vec2(l.z, -l.y); }
        case 2u: { return vec2(l.x, l.z); }
        case 3u: { return vec2(l.x, -l.z); }
        case 4u: { return vec2(l.x, -l.y); }
        default: { return vec2(-l.x, -l.y); }
    }
}

struct Surface {
    color: vec4<f32>,
    light: vec3<f32>,
    // 1 方块，0.5 按实体打光
    kind: f32,
    cut: bool,
}

// 看不见底的水：水面的颜色（c、a = 贴图上色后的颜色和透明度）盖在照不太到光的水底上。
fn deep_water(c: vec3<f32>, a: f32, tint: vec3<f32>) -> vec3<f32> {
    let under = tint * 0.12 + vec3(0.012, 0.015, 0.012);
    return to_linear(to_srgb(c) * a + to_srgb(under) * (1.0 - a));
}

fn fluid_surface(v: VOut) -> Surface {
    let w0 = v.info.x;
    let dir = (w0 >> 20u) & 7u;
    let du = dpdx(v.uv);
    let dv = dpdy(v.uv);
    let lava = (w0 & 0x1000u) != 0u;
    var layer = select(WATER_STILL, LAVA_STILL, lava);
    let own = mod_fluid(w0);
    if own != 0u {
        layer = materials[own - 1u].base;
    }
    if (w0 & 0x4000u) != 0u {
        layer = WATER_OVERLAY;
        if own != 0u {
            layer = materials[own - 1u].overlay;
        }
    } else if dir != 3u && (dir != 2u || (v.info.y >> 24u) != 0u) && (w0 & WIDE) == 0u {
        let q = vec2<u32>(vec2<i32>(floor(v.uv)) & vec2(1));
        let part = q.x + q.y * 2u;
        if own != 0u {
            let first = materials[own - 1u].flags;
            layer = (first & 0x3fffffffu) + select(part, 0u, (first & 0x40000000u) != 0u);
        } else {
            layer += 1u + part;
        }
    }
    var s: Surface;
    s.kind = 1.0;
    s.cut = false;
    s.color = sample_nearest(fract(v.uv), layer, du, dv);
    if !lava {
        s.color = vec4(s.color.rgb * v.tint, s.color.a);
    }
    // 自己和上面一格里亮的那个（往下的面看下面一格）
    var b = v.origin.xyz + vec3<i32>(i32(w0 & 15u), i32((w0 >> 4u) & 15u), i32((w0 >> 8u) & 15u));
    if (w0 & WIDE) != 0u {
        b.x = v.origin.x + i32(floor(v.local.x));
        b.z = v.origin.z + i32(floor(v.local.z));
    }
    if dir == 3u {
        b.y -= 1;
    }
    let l0 = light_raw(b);
    let l1 = light_raw(b + vec3(0, 1, 0));
    s.light = vec3(f32(max((l0 >> 4u) & 15u, (l1 >> 4u) & 15u)) / 15.0, f32(max(l0 & 15u, l1 & 15u)) / 15.0, 1.0);
    return s;
}

fn surface0(v: VOut) -> Surface {
    let w0 = v.info.x;
    if (w0 & FLUID) != 0u {
        return fluid_surface(v);
    }
    let model = (w0 & MODEL) != 0u;
    let level = v.info.z;
    let l = v.local;
    var flags = 0u;
    var dir = (w0 >> 20u) & 7u;
    var layer = 0u;
    if model {
        flags = quads[v.info.y].flags;
        dir = flags & 7u;
        layer = quads[v.info.y].layer;
    } else {
        flags = materials[v.info.y].flags;
    }
    let std_uv = face_uv(dir, l);
    let gx = dpdx(std_uv);
    let gy = dpdy(std_uv);
    let mx = dpdx(v.uv);
    let my = dpdy(v.uv);

    var s: Surface;
    s.kind = 1.0;
    s.cut = false;
    var block = v.origin.xyz + vec3<i32>(i32(w0 & 15u), i32((w0 >> 4u) & 15u), i32((w0 >> 8u) & 15u));
    if model {
        if ((flags >> 22u) & 3u) == 3u {
            s.color = sample_nearest(fract(v.uv), layer, mx, my);
            s.cut = s.color.a < 0.5 || ragged(v.uv);
        } else {
            s.color = sample_any(v.uv, layer, mx, my);
            s.cut = (flags & 32u) != 0u && s.color.a < 0.5;
        }
        if quads[v.info.y].tint != 0xffffffu {
            s.color = vec4(s.color.rgb * v.tint, s.color.a);
        }
        if (flags & 16u) != 0u {
            s.kind = 0.5;
        }
    } else {
        // 这个面属于哪个方块（往面里面退半格）。
        block = v.origin.xyz + vec3<i32>(floor(l - v.nrm * 0.5));
        let h = hash3(block) >> 16u;
        // 原版 blockstate 的随机变体：草/泥土/沙子顶面转 90°；石头/基岩镜像 + 顶底面转 180°。
        var r = (flags >> 4u) & 3u;
        var mirror = (flags & 64u) != 0u;
        let top_bottom = dir == 2u || dir == 3u;
        if (flags & 4u) != 0u && top_bottom {
            r = h & 3u;
        }
        if (flags & 8u) != 0u {
            mirror = (h & 1u) != 0u;
            if top_bottom && (h & 2u) != 0u {
                r = 2u;
            }
        }
        var q = rot(fract(std_uv), r);
        var qx = rot_d(gx, r);
        var qy = rot_d(gy, r);
        if mirror {
            q.x = 1.0 - q.x;
            qx.x = -qx.x;
            qy.x = -qy.x;
        }
        let mat = materials[v.info.y];
        if mat.base == 0xffffffffu {
            s.color = vec4(mat.tint.rgb, 1.0);
        } else {
            s.color = sample_nearest(q, mat.base, qx, qy);
            // 镂空的整格方块（树叶）：远景里当实心画，不然全是洞。
            s.cut = (flags & 256u) != 0u && s.color.a < 0.5 && level == 0u;
            var c = s.color.rgb;
            if (flags & 1u) != 0u {
                c *= v.tint;
            }
            if mat.overlay != 0xffffffffu {
                let over = sample_nearest(q, mat.overlay, qx, qy);
                var o = over.rgb;
                if (flags & 2u) != 0u {
                    o *= v.tint;
                }
                c = mix(c, o, over.a);
            }
            if (flags & 0x40000u) != 0u {
                c = deep_water(c, s.color.a, v.tint);
            }
            s.color = vec4(c, s.color.a);
        }
        // 统一成四边形那套位：bit3 不做 AO，bit8 贴着格子边。
        flags = ((flags >> 4u) & 8u) | 256u | (flags & 0xf000u);
    }

    // 挖掘裂纹（原版 crumbling：destroy_stage_N 按方块面贴，混合 DST_COLOR × SRC_COLOR，即 2 × 贴图 × 底色，
    // 在 sRGB 数值上；贴图 alpha < 0.1 的地方不画）。
    if frame.cracks[0].w >= 0 && level == 0u && g_body == 0u {
        for (var i = 0u; i < 8u && frame.cracks[i].w >= 0; i++) {
            if !all(block == frame.cracks[i].xyz) {
                continue;
            }
            let k = sample_nearest(fract(std_uv), u32(frame.cracks[i].w), gx, gy);
            if k.a >= 0.1 {
                s.color = vec4(to_linear(to_srgb(s.color.rgb) * 2.0 * to_srgb(k.rgb)), s.color.a);
            }
            break;
        }
    }

    if s.cut {
        return s;
    }
    // 原版平滑光照 + AO（BlockModelLighter.prepareQuadAmbientOcclusion）：
    // 每个方块格面 4 个角的值照原版算，格面内双线性插值（远景级没有光照数据，当露天无遮挡）。
    s.light = vec3(1.0, 0.0, 1.0);
    if level == 0u {
        let cubic = (flags & 256u) != 0u;
        // params.z 第 3 位：设置里关了平滑光照
        if ((flags | frame.params.z) & 8u) != 0u {
            s.light = flat_light(block, dir, cubic);
        } else {
            s.light = smooth_light(block, dir, cubic, clamp(l - vec3<f32>(block - v.origin.xyz), vec3(0.0), vec3(1.0)));
        }
        // 光照只有相机周围 128 格有，再远的水底按水深算暗
        let sunk = (w0 >> 24u) & 15u;
        if !model && sunk > 0u && !lit(block + dir_vec(dir)) {
            s.light = vec3(f32(15u - sunk) / 15.0, 0.0, 1.0);
        }
        let emit = f32((flags >> 12u) & 15u) / 15.0;
        s.light = vec3(max(s.light.xy, vec2(emit)), s.light.z);
    }
    return s;
}

// 先按面本身算（surface0），再：船的面和船所在位置的世界光照合起来（天空光取小、方块光取大），
// 所有近处的面再加上船灯。
fn surface(v: VOut) -> Surface {
    g_body = v.info.w;
    g_page = u32(v.origin.w);
    g_origin = v.origin.xyz;
    var s = surface0(v);
    if s.cut || v.info.z != 0u {
        return s;
    }
    let wb = frame.cam_block.xyz + vec3<i32>(floor(frame.cam_frac.xyz + v.rel + v.wnrm * 0.5));
    if g_body != 0u {
        g_body = 0u;
        let r = light_raw(wb);
        s.light.x = min(s.light.x, f32((r >> 4u) & 15u) / 15.0);
        s.light.y = max(s.light.y, f32(r & 15u) / 15.0);
    }
    s.light.y = max(s.light.y, point_light(wb));
    return s;
}

@fragment
fn fs_main(v: VOut) -> GOut {
    let level = v.info.z;
    // 只画本级负责的那一圈。
    let d = length(v.rel.xz);
    let at = frame.cam_block.xz + vec2<i32>(floor(frame.cam_frac.xz + v.rel.xz - v.wnrm.xz * 0.02));
    let s = surface(v);
    // 船不按远景级数裁圈（几千格外也画完整模型）。
    if s.cut || (v.info.w == 0u && !mine(level, d, at)) {
        discard;
    }
    return solid_out(v, s);
}

fn solid_out(v: VOut, s: Surface) -> GOut {
    var o: GOut;
    o.albedo = vec4(s.color.rgb, 1.0);
    o.normal = vec4(v.wnrm * 0.5 + 0.5, 1.0);
    // a = 材质类别 + 远景级：1 − 0.03 × 级（都在 0.75 以上 = 方块），光影用它还原被往后推过的深度。
    o.light = vec4(s.light, s.kind - 0.03 * f32(v.info.z));
    return o;
}

// 没有洞、也不跨两级交界的：绝不 discard，显卡才能在算颜色之前就把挡住的像素扔掉。
@fragment
fn fs_solid(v: VOut) -> GOut {
    return solid_out(v, surface(v));
}

// 半透明：颜色在 sRGB 数值上预乘透明度叠加（原版的混合方式），法线、光照、深度留最近的那一层。
@fragment
fn fs_glass(v: VOut) -> GOut {
    // 船舱里的干格子不画世界的水（往水里退一点，水面正好落在格子边上时不跳）。
    if (v.info.x & FLUID) != 0u && v.info.w == 0u && in_dry(v.rel - v.wnrm * 0.05) {
        discard;
    }
    var s = surface(v);
    let behind = textureLoad(solid_depth, vec2<i32>(v.pos.xy), 0);
    // 门槛是原版的 ALPHA_CUTOUT 0.1
    if s.color.a < 0.1 || behind > v.pos.z {
        discard;
    }
    // 远景的水看不见底：快到交界处时慢慢换过去。按视线落到水底的地方算，
    // 斜着看深水时水底早就出了近景那一圈、没画，不换就会透出天空。
    if frame.params.w > 0u && (v.info.x & (FLUID | 0x701000u)) == (FLUID | 0x200000u) {
        let edge = frame.radii[0].x;
        let bed = length(v.rel.xz) * v.pos.z / max(behind, 1e-7);
        s.color = mix(s.color, vec4(deep_water(s.color.rgb, s.color.a, v.tint), 1.0), smoothstep(edge * 0.7, edge * 0.95, bed));
    }
    // 阴影贴图不知道光穿过了水，水底会被太阳照得很亮：按视线在水里走了多远把底盖暗。原版光影不用，光照里已经算过。
    // 只有水这样：模组流体的颜色已经盖在底上了
    if frame.climate.w != 0 && (v.info.x & (FLUID | 0x3000u)) == FLUID && mod_fluid(v.info.x) == 0u {
        let through = length(v.rel) * (v.pos.z / max(behind, 1e-7) - 1.0);
        s.color = mix(s.color, vec4(deep_water(s.color.rgb, s.color.a, v.tint), 1.0), 1.0 - exp(-0.09 * through));
    }
    var o: GOut;
    o.albedo = vec4(to_srgb(s.color.rgb) * s.color.a, s.color.a);
    o.normal = vec4(v.wnrm * 0.5 + 0.5, 1.0);
    o.light = vec4(s.light, s.kind);
    return o;
}
