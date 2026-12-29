
// ===================== 以下是系统自动附加的声明（每个模块都能用） =====================

struct Frame {
    view_proj: mat4x4<f32>,      // 世界（相对相机）→ 裁剪
    inv_view_proj: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>, // 上一帧的，已换算成相对这一帧相机位置
    cam_pos: vec4<f32>,          // xyz 相机世界坐标
    sun_dir: vec4<f32>,          // xyz 太阳方向（指向太阳）, w 1 = 眼睛低于地平线，要画原版的暗盘
    moon_dir: vec4<f32>,
    resolution: vec4<f32>,       // 宽, 高, 1/宽, 1/高
    time: vec4<f32>,             // x 实际秒数, y 一天中的时间 0..1（0 = 日出）, z 世界时间（刻）, w 帧序号
    misc: vec4<f32>,             // x 这一帧经过的秒数, y 投影矩阵 [1][1]（= 1/tan(竖直视野/2)）, z 宽高比, w 近平面距离
    // 原版环境属性（data/minecraft/timeline/day.json 按当前时间求值，颜色是 0..1 的 sRGB 数值）：
    // [0] 天空色  [1] 空气里的雾色（照原版 FogRenderer 全部算完的）  [2] 云色(rgba)  [3] 天空光颜色  [4] 环境光颜色  [5] 方块光色调
    // [6] 日出日落色(rgba)  [7] x 天空光系数 y 星星亮度 z 云高度 w 方块光系数（含闪烁）
    // [8] x 太阳角 y 月亮角 z 星空角（度） w 月相 0..7  [9] x 雾起点 y 雾终点 z 天空雾终点 w 云雾终点（格）
    // [10] x 渲染距离（格） y 亮度选项 z 远景最远距离（格） w 眼睛处的天空光  [11] 系统用
    // 天气（颜色里已经算进去了，写实的模块自己再用）：[0].w 雨 0..1  [1].w 雷 0..1  [3].w 地面湿 0..1  [4].w 正在闪电
    env: array<vec4<f32>, 12>,
    shadow_mats: array<mat4x4<f32>, 4>, // 相对相机的位置 → 第 i 级阴影裁剪空间（z 0 = 离光近）
    shadow_radius: vec4<f32>,    // 每一级的半径（格）
    shadow_info: vec4<f32>,      // x 有没有阴影贴图 y 分辨率 z 时间抗锯齿历史可用 w 时间抗锯齿开着
    jitter: vec4<f32>,           // xy 这一帧画面抖动（uv） z 选中框棱数 w 选中框半线宽（像素）
    line_box: vec4<f32>,         // 选中框在屏幕上的范围（像素，左上右下）
    lines: array<vec4<f32>, 192>, // 选中框的棱，每条两个端点：x, y（像素）, z 深度
    clouds: vec4<f32>,           // 原版的云：xy 相机在贴图上的哪一格（x、z），zw 在格内的位置 0..12
    cloud_opt: vec4<f32>,        // x 样式 0 关 1 流畅 2 高品质 y 距离（区块），视频设置和原版云的参数合起来的
    fog_in: vec4<f32>,           // xyz 眼睛所在的地方（空气、水、岩浆、细雪）的雾色，照原版 FogRenderer 全部算完的
    water_fog: vec4<f32>,        // xy 头在水里时的雾从几格开始、几格全是雾（看群系和眼睛适应了多少）
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<uniform> P: Params;
@group(0) @binding(2) var g_albedo: texture_2d<f32>;   // 反照率（线性）
@group(0) @binding(3) var g_normal: texture_2d<f32>;   // 法线 * 0.5 + 0.5，a = 1 表示有几何，0.5 是世界里的字（时间抗锯齿不留历史）
@group(0) @binding(4) var g_depth: texture_depth_2d;   // 反向 Z，0 = 天空
@group(0) @binding(5) var hdr_in: texture_2d<f32>;     // 上一个模块的输出
@group(0) @binding(6) var hdr_out: texture_storage_2d<rgba16float, write>;  // 本模块 main 必须写满每个像素
@group(0) @binding(7) var g_light: texture_2d<f32>;    // r 天空光 0..1（=级别/15，已平滑），g 方块光，b 环境光遮蔽（原版平滑光照），a 几何类别：1 方块（远景每级 −0.03），0.5 按实体打光，0.25 粒子
// 有半透明物体时，光照模块的 main 会用半透明那套 G-buffer 再跑一遍（见 glass.rs），不用为它做什么。
// 想省时间的光照模块可以自己写一个 glass_over 入口，一遍做完还原底色、算光、盖到画面上（例子见 vanilla_light.wgsl）：
// g_albedo 是叠加后的颜色（sRGB 数值，预乘透明度），g_normal、g_depth、g_light 是半透明物体的，hdr_in、hdr_out 照常。
@group(0) @binding(8) var glass_lit_w: texture_storage_2d<rgba16float, write>; // 只有 glass_over 能写：算完光的半透明物体，头在水里时（env[11].x > 0.5）叠加层要读，每个像素都要写

@group(1) @binding(0) var transmittance_lut: texture_2d<f32>;
@group(1) @binding(1) var transmittance_lut_w: texture_storage_2d<rgba16float, write>;
@group(1) @binding(2) var multiscatter_lut: texture_2d<f32>;
@group(1) @binding(3) var multiscatter_lut_w: texture_storage_2d<rgba16float, write>;
@group(1) @binding(4) var skyview_lut: texture_2d<f32>;
@group(1) @binding(5) var skyview_lut_w: texture_storage_2d<rgba16float, write>;
@group(1) @binding(6) var cloud_shape: texture_3d<f32>;
@group(1) @binding(7) var cloud_shape_w: texture_storage_3d<rgba8unorm, write>;
@group(1) @binding(8) var cloud_detail: texture_3d<f32>;
@group(1) @binding(9) var cloud_detail_w: texture_storage_3d<rgba8unorm, write>;
@group(1) @binding(10) var cloud_cur: texture_2d<f32>;
@group(1) @binding(11) var cloud_cur_w: texture_storage_2d<rgba16float, write>;
@group(1) @binding(12) var cloud_cur_dist: texture_2d<f32>;
@group(1) @binding(13) var cloud_cur_dist_w: texture_storage_2d<r32float, write>;
@group(1) @binding(14) var cloud_hist_prev: texture_2d<f32>;
@group(1) @binding(15) var cloud_hist_prev_dist: texture_2d<f32>;
@group(1) @binding(16) var cloud_hist: texture_2d<f32>;
@group(1) @binding(17) var cloud_hist_w: texture_storage_2d<rgba16float, write>;
@group(1) @binding(18) var cloud_hist_dist: texture_2d<f32>;
@group(1) @binding(19) var cloud_hist_dist_w: texture_storage_2d<r32float, write>;
@group(1) @binding(20) var cloud_shadow: texture_2d<f32>;
@group(1) @binding(21) var cloud_shadow_w: texture_storage_2d<rgba16float, write>;
// 模块之间传小数据：[0] 天空环境光（朝上） [1] 天空环境光（水平） [2] 相机处的太阳光 [3] 月光
// [8] 曝光状态  [16] 云影参数（x 覆盖范围半宽, y 云层中间高度, z 是否有云影, w 强度）
@group(1) @binding(22) var<storage, read_write> shared_data: array<vec4<f32>, 64>;
@group(1) @binding(23) var samp_clamp: sampler;
@group(1) @binding(24) var samp_repeat: sampler;
// 场景 mip 链：入口 mip0 把画面拷进第 0 级，mip1..mip7 逐级缩小（全分辨率起，8 级）。
@group(1) @binding(25) var scene_mips: texture_2d<f32>;
@group(1) @binding(26) var scene_mip_w0: texture_storage_2d<rgba16float, write>;
@group(1) @binding(27) var scene_mip_w1: texture_storage_2d<rgba16float, write>;
@group(1) @binding(28) var scene_mip_w2: texture_storage_2d<rgba16float, write>;
@group(1) @binding(29) var scene_mip_w3: texture_storage_2d<rgba16float, write>;
@group(1) @binding(30) var scene_mip_w4: texture_storage_2d<rgba16float, write>;
@group(1) @binding(31) var scene_mip_w5: texture_storage_2d<rgba16float, write>;
@group(1) @binding(32) var scene_mip_w6: texture_storage_2d<rgba16float, write>;
@group(1) @binding(33) var scene_mip_w7: texture_storage_2d<rgba16float, write>;
// 两张全分辨率草稿图，模块之间随便用（注意别的模块也可能用）。
@group(1) @binding(34) var scratch_a: texture_2d<f32>;
@group(1) @binding(35) var scratch_a_w: texture_storage_2d<rgba16float, write>;
@group(1) @binding(36) var scratch_b: texture_2d<f32>;
@group(1) @binding(37) var scratch_b_w: texture_storage_2d<rgba16float, write>;
// 模块用 //! load 从文件加载的纹理（没加载时是 1×1 黑图）。
@group(1) @binding(38) var tex3d_0: texture_3d<f32>;
@group(1) @binding(39) var tex3d_1: texture_3d<f32>;
@group(1) @binding(40) var tex2d_0: texture_2d<f32>;
@group(1) @binding(41) var tex2d_1: texture_2d<f32>;
@group(1) @binding(42) var tex2d_2: texture_2d<f32>;
@group(1) @binding(43) var tex2d_3: texture_2d<f32>;

// 阴影贴图（4 级，都以相机为中心），比较采样器。一般用下面的 shadow_lookup。
@group(1) @binding(44) var shadow_map: texture_depth_2d_array;
@group(1) @binding(45) var samp_shadow: sampler_comparison;
// 时间抗锯齿历史：上一帧的、这一帧要写的。
@group(1) @binding(46) var taa_prev: texture_2d<f32>;
@group(1) @binding(47) var taa_next_w: texture_storage_2d<rgba16float, write>;

const PI: f32 = 3.14159265359;

fn pixel_uv(p: vec2<u32>) -> vec2<f32> {
    return (vec2<f32>(p) + 0.5) * frame.resolution.zw;
}

fn ndc_of(uv: vec2<f32>) -> vec2<f32> {
    return vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
}

// 屏幕坐标对应的视线方向（世界空间，单位向量）。
// 用同一个像素上远近两个点相减：视图矩阵里有平移（走路镜头晃动）时也是对的。
// （只拿近平面上的点归一化会被平移带偏——近平面离相机才 0.05 格，晃动的平移有 0.1 格。）
fn view_dir(uv: vec2<f32>) -> vec3<f32> {
    let n = frame.inv_view_proj * vec4(ndc_of(uv), 1.0, 1.0);
    let f = frame.inv_view_proj * vec4(ndc_of(uv), 0.001, 1.0);
    return normalize(f.xyz / f.w - n.xyz / n.w);
}

// 屏幕坐标 + 深度 → 相对相机的位置（深度为 0 是天空，不要用）。
fn rel_pos(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let c = frame.inv_view_proj * vec4(ndc_of(uv), depth, 1.0);
    return c.xyz / c.w;
}

// 某个像素的几何位置（相对相机），比 rel_pos 准：
// 第一人称手的深度被压到 [0.9, 1]，远景第 L 级的深度被往后推了 L%，这里都还原回去。
fn surface_pos(p: vec2<i32>, uv: vec2<f32>, depth: f32) -> vec3<f32> {
    if depth >= 0.9 {
        return rel_pos(uv, max((depth - 0.9) * 10.0, 1e-4));
    }
    let a = textureLoad(g_light, p, 0).a;
    let level = select(0.0, round((1.0 - a) / 0.03), a > 0.75);
    return rel_pos(uv, depth) / (1.0 + 0.01 * level);
}

// 主光源：太阳在地平线上用太阳，否则用月亮。
fn main_light_dir() -> vec3<f32> {
    return select(frame.moon_dir.xyz, frame.sun_dir.xyz, frame.sun_dir.y > 0.0);
}

// 覆盖这个位置的最细一级阴影；没有返回 4。margin = 离边缘至少留多少（0..1）。
fn shadow_cascade(rel: vec3<f32>, margin: f32) -> i32 {
    for (var i = 0; i < 4; i++) {
        let c = (frame.shadow_mats[i] * vec4(rel, 1.0)).xyz;
        if max(abs(c.x), abs(c.y)) < 1.0 - margin && c.z > 0.0 && c.z < 1.0 {
            return i;
        }
    }
    return 4;
}

// 相对相机的位置 → 第 i 级阴影贴图的 (uv, 深度)。
fn shadow_coord(i: i32, rel: vec3<f32>) -> vec3<f32> {
    let c = (frame.shadow_mats[i] * vec4(rel, 1.0)).xyz;
    return vec3(c.x * 0.5 + 0.5, 0.5 - c.y * 0.5, c.z);
}

// 最简单的一次查询：1 = 照得到，0 = 被挡（体积光用）。
fn shadow_lookup(rel: vec3<f32>) -> f32 {
    if frame.shadow_info.x < 0.5 {
        return 1.0;
    }
    let i = shadow_cascade(rel, 0.01);
    if i > 3 {
        return 1.0;
    }
    let s = shadow_coord(i, rel);
    return textureSampleCompareLevel(shadow_map, samp_shadow, s.xy, i, s.z - 0.0002);
}

// 反向 Z 深度 → 到相机的视空间距离（远景 LOD 有几个百分点的偏差）。
fn linear_depth(depth: f32) -> f32 {
    return frame.misc.w / max(depth, 1e-7);
}

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3(0.2126, 0.7152, 0.0722));
}

// 交错梯度噪声（每帧换一点偏移，配合时间累积去噪）。
fn ign(p: vec2<f32>, frame_index: f32) -> f32 {
    let q = p + 5.588238 * (frame_index % 64.0);
    return fract(52.9829189 * fract(dot(q, vec2(0.06711056, 0.00583715))));
}

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn hash13(p: vec3<f32>) -> f32 {
    var p3 = fract(p * 0.1031);
    p3 += dot(p3, p3.zyx + 31.32);
    return fract((p3.x + p3.y) * p3.z);
}

fn remap(x: f32, a: f32, b: f32, c: f32, d: f32) -> f32 {
    return c + (x - a) / (b - a) * (d - c);
}
